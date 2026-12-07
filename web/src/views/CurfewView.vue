<script setup lang="ts">
import { ref, watch } from 'vue'
import { NAlert, NButton, NCard, NInput, NSelect, NSwitch, useMessage } from 'naive-ui'
import { apiFetch } from '../api/client'
import { useGroupStore } from '../stores/group'
import NoGroupSelected from '../components/NoGroupSelected.vue'

const groupStore=useGroupStore(), message=useMessage()
const saving=ref(false), busy=ref(false), status=ref<any>({phase:'off',last_error:''})
const defaultStartNotice='🔇 当前为{start_command}状态，群内暂时禁止发言，请{end_command}后再来！'
const defaultEndNotice='🔊 当前已{end_command}，宵禁解除，群友可以正常发言。'
const config=ref({schedule_enabled:false,commands_enabled:false,start_command:'下课',end_command:'上课',command_mapping_version:1,start_notice:defaultStartNotice,end_notice:defaultEndNotice,windows:[] as Array<{weekdays:number[],start:string,end:string}>})
const days=[{label:'周一',value:1},{label:'周二',value:2},{label:'周三',value:3},{label:'周四',value:4},{label:'周五',value:5},{label:'周六',value:6},{label:'周日',value:7}]
const formatTime=(v:number)=>`${String(Math.floor(v/60)).padStart(2,'0')}:${String(v%60).padStart(2,'0')}`
function parseTime(v:string) { const match=/^(\d{2}):(\d{2})$/.exec(v); if(!match)return -1; const h=Number(match[1]),m=Number(match[2]); return h<24&&m<60?h*60+m:-1 }
async function loadStatus(id:string) { try { const r=await apiFetch(`/api/groups/${id}/curfew`); if(groupStore.currentGroupId===id)status.value=r.curfew } catch(e:any){ if(groupStore.currentGroupId===id)message.error(e.message) } }
watch(()=>groupStore.currentGroup,(g)=>{
  if(!g)return
  const c=g.settings.curfew || {}
  config.value={schedule_enabled:!!c.schedule_enabled,commands_enabled:!!c.commands_enabled,start_command:c.start_command??'下课',end_command:c.end_command??'上课',command_mapping_version:1,start_notice:c.start_notice??defaultStartNotice,end_notice:c.end_notice??defaultEndNotice,windows:(c.windows||[]).map((w:any)=>({weekdays:[...w.weekdays],start:formatTime(w.start_minute),end:formatTime(w.end_minute)}))}
  status.value={phase:'off',last_error:''};void loadStatus(g.id)
},{immediate:true})
async function save(){
  const group=groupStore.currentGroup;if(!group||saving.value)return
  const windows=config.value.windows.map(w=>({weekdays:w.weekdays,start_minute:parseTime(w.start),end_minute:parseTime(w.end)}))
  if(windows.some(w=>!w.weekdays.length||w.start_minute<0||w.end_minute<0||w.start_minute===w.end_minute)){message.error('请选择星期并填写有效的不同开始和结束时间');return}
  if([config.value.start_notice,config.value.end_notice].some(text=>!text.trim()||[...text].length>1000)){message.error('开启和解除公告均需填写，且最多 1000 字');return}
  const settings={...group.settings,curfew:{...config.value,windows}}
  saving.value=true
  try {await apiFetch(`/api/groups/${group.id}/settings`,{method:'PUT',body:JSON.stringify(settings)});if(groupStore.currentGroupId===group.id){groupStore.currentGroup.settings=settings;message.success('宵禁配置已保存');await loadStatus(group.id)}} catch(e:any){message.error(e.message)} finally {saving.value=false}
}
async function setState(enabled:boolean){
  const id=groupStore.currentGroupId;if(!id||busy.value)return;busy.value=true
  try {const result=await apiFetch(`/api/groups/${id}/curfew`,{method:'POST',body:JSON.stringify({enabled})});if(groupStore.currentGroupId===id){if(result.warning)message.warning(result.warning);else message.success(enabled?'宵禁已开启':'宵禁已解除');await loadStatus(id)}} catch(e:any){message.error(e.message)} finally {busy.value=false}
}
</script>
<template>
  <div class="space-y-4">
    <h1 class="text-2xl font-bold text-slate-900">🔇 群宵禁管理</h1>
    <NoGroupSelected v-if="!groupStore.currentGroup" />
    <template v-else>
      <NAlert type="info">宵禁修改 Telegram 的群默认发言权限，机器人需要“封禁用户”权限；群主和管理员不受群默认权限限制。多个 Bot 管理同一 Telegram 群时，宵禁只能由一个 Bot 控制。</NAlert>
      <NCard title="宵禁状态" class="rounded-xl shadow-sm">
        <p>当前状态：{{ status.phase === 'on' ? '已开启' : status.phase === 'prepared' ? '处理中' : status.phase === 'other_bot' ? '其他 Bot 控制中' : '未开启' }}</p>
        <p v-if="status.last_error" class="mt-2 text-red-600">{{ status.last_error }}</p>
        <div class="mt-3 flex gap-3"><NButton type="warning" :loading="busy" @click="setState(true)">立即开启</NButton><NButton :loading="busy" @click="setState(false)">立即解除</NButton><NButton @click="loadStatus(groupStore.currentGroupId)">刷新状态</NButton></div>
        <p class="mt-3 text-sm text-slate-500">手动操作在下一次定时状态变化前有效；未设置定时时保持到手动解除。</p>
      </NCard>
      <NCard title="定时宵禁" class="rounded-xl shadow-sm">
        <label class="flex items-center gap-2"><NSwitch v-model:value="config.schedule_enabled" />启用定时宵禁</label>
        <p class="my-3 text-sm text-slate-600">按群组时区 UTC{{ groupStore.currentGroup.settings.timezone_offset_hours >= 0 ? '+' : '' }}{{ groupStore.currentGroup.settings.timezone_offset_hours }} 执行，允许跨午夜，可添加多个时段。</p>
        <div v-for="(w,i) in config.windows" :key="i" class="mb-3 flex flex-wrap items-end gap-3 rounded-lg bg-slate-50 p-3">
          <label class="min-w-64 flex-1 text-sm">开始星期<NSelect v-model:value="w.weekdays" multiple :options="days" /></label>
          <label class="text-sm">开始（HH:mm）<NInput v-model:value="w.start" placeholder="22:00" /></label>
          <label class="text-sm">结束（HH:mm）<NInput v-model:value="w.end" placeholder="07:00" /></label>
          <NButton type="error" secondary @click="config.windows.splice(i,1)">移除</NButton>
        </div>
        <NButton @click="config.windows.push({weekdays:[1,2,3,4,5,6,7],start:'22:00',end:'07:00'})">添加时段</NButton>
      </NCard>
      <NCard title="群内管理员指令" class="rounded-xl shadow-sm">
        <label class="flex items-center gap-2"><NSwitch v-model:value="config.commands_enabled" />启用群内指令</label>
        <div class="mt-3 grid gap-3 md:grid-cols-2"><label>开启指令<NInput v-model:value="config.start_command" maxlength="32" /></label><label>解除指令<NInput v-model:value="config.end_command" maxlength="32" /></label></div>
        <p class="mt-3 text-sm text-slate-600">默认发送“下课”开启禁言，发送“上课”恢复发言；仅群管理员可执行。请启用并保存此开关，多 Bot 群可使用 @机器人用户名 加指令。</p>
      </NCard>
      <NCard title="群内状态公告" class="rounded-xl shadow-sm">
        <p class="mb-3 text-sm text-slate-600">指令、后台操作及定时切换成功后会在群内公开公告；支持 {start_command} 和 {end_command}。定时公告发送在群主聊天。</p>
        <div class="grid gap-3 md:grid-cols-2"><label>开启公告<NInput v-model:value="config.start_notice" type="textarea" maxlength="1000" /></label><label>解除公告<NInput v-model:value="config.end_notice" type="textarea" maxlength="1000" /></label></div>
      </NCard>
      <NButton type="primary" :loading="saving" @click="save">保存宵禁配置</NButton>
    </template>
  </div>
</template>
