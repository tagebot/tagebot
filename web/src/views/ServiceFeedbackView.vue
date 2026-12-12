<script setup lang="ts">
import { onMounted, ref, watch } from 'vue'
import { NAlert,NButton,NCard,NInput,NInputNumber,NSelect,NSpace,NSwitch,NTag,useMessage } from 'naive-ui'
import { apiFetch } from '../api/client'
import { useGroupStore } from '../stores/group'
import NoGroupSelected from '../components/NoGroupSelected.vue'

const groups=useGroupStore(),message=useMessage()
const loading=ref(false),saving=ref(false),reportsLoading=ref(false)
const config=ref<any>({enabled:false,due_days:3,penalty_action:'none',penalty_points:50,mute_seconds:3600,service_label:'老师服务体验',satisfaction_prompt:'请评价本次体验的整体满意度：',service_quality_prompt:'请评价本次服务质量：',staff_quality_prompt:'请评价老师/服务人员的专业度、沟通与服务态度：',report_prompt:'请补充文字体验报告（最多 2000 字），请勿填写身份证、住址、联系方式等敏感个人信息。',overdue_notice_template:'⚠️ {user} 尚未在规定时间内提交「{service}」体验报告，请私聊本群机器人发送“体验报告”补充反馈。',private_prompt:'请在本群机器人这里完成「{service}」体验报告。'})
const reports=ref<any[]>([])
const penalties=[{label:'不自动处罚',value:'none'},{label:'扣除积分',value:'deduct_points'},{label:'禁言',value:'mute'},{label:'封禁',value:'ban'}]
let requestSeq=0
async function load(groupId:string){
  const seq=++requestSeq;loading.value=true;reportsLoading.value=true
  try {
    const [settingsRes,reportsRes]=await Promise.all([apiFetch(`/api/groups/${groupId}/service-feedback`),apiFetch(`/api/groups/${groupId}/service-feedback/reports`)]);
    if(seq!==requestSeq||groups.currentGroupId!==groupId)return
    config.value={...config.value,...(settingsRes.settings||{})};reports.value=reportsRes.reports||[]
  }catch(e:any){if(seq===requestSeq)message.error(e.message||'加载服务反馈设置失败')}
  finally{if(seq===requestSeq){loading.value=false;reportsLoading.value=false}}
}
watch(()=>groups.currentGroupId,id=>{reports.value=[];if(id)void load(id)},{immediate:true})
onMounted(()=>{if(groups.currentGroupId&&!reports.value.length)void load(groups.currentGroupId)})
async function save(){
  const id=groups.currentGroupId;if(!id||saving.value)return
  saving.value=true
  try{const res=await apiFetch(`/api/groups/${id}/service-feedback`,{method:'PUT',body:JSON.stringify(config.value)});if(groups.currentGroupId===id){config.value={...config.value,...res.settings};message.success('服务体验报告设置已保存')}}catch(e:any){message.error(e.message||'保存失败')}finally{saving.value=false}
}
async function refreshReports(){const id=groups.currentGroupId;if(!id)return;reportsLoading.value=true;try{const r=await apiFetch(`/api/groups/${id}/service-feedback/reports`);if(groups.currentGroupId===id)reports.value=r.reports||[]}catch(e:any){message.error(e.message)}finally{reportsLoading.value=false}}
function date(v:number){return v?new Date(v*1000).toLocaleString():'—'}
function statusLabel(s:string){return ({pending:'待提交',processing:'处理中',submitted:'已提交',submitted_late:'逾期后补交',overdue:'已逾期'} as Record<string,string>)[s]||s}
</script>

<template>
  <div class="space-y-4">
    <h1 class="text-2xl font-bold text-slate-900">📝 服务体验报告</h1>
    <NoGroupSelected v-if="!groups.currentGroup" />
    <template v-else>
      <NAlert type="info">这是可复用的服务反馈模块。抽奖活动可单独勾选“兑奖后要求反馈”；只有勾选且此处启用后，兑奖才会创建报告任务。用户需先私聊机器人启动对话。</NAlert>
      <NCard title="群组反馈策略" :loading="loading" class="rounded-xl shadow-sm">
        <div class="space-y-4">
          <NSpace align="center"><NSwitch v-model:value="config.enabled"/><span>启用本群服务体验报告</span></NSpace>
          <div class="grid gap-4 md:grid-cols-2">
            <label class="text-sm">服务标签<NInput v-model:value="config.service_label" maxlength="80" placeholder="例如：老师服务体验"/></label>
            <label class="text-sm">提交期限（兑奖后天数）<NInputNumber v-model:value="config.due_days" :min="1" :max="365" class="w-full"/></label>
            <label class="text-sm">逾期处理方式<NSelect v-model:value="config.penalty_action" :options="penalties"/></label>
            <label v-if="config.penalty_action==='deduct_points'" class="text-sm">扣除积分<NInputNumber v-model:value="config.penalty_points" :min="1" :max="1000000" class="w-full"/></label>
            <label v-if="config.penalty_action==='mute'" class="text-sm">禁言时长（秒）<NInputNumber v-model:value="config.mute_seconds" :min="60" :max="2592000" class="w-full"/></label>
          </div>
          <NAlert v-if="config.penalty_action==='ban'" type="warning">逾期后会封禁该群成员；请确认机器人拥有封禁权限。此动作需要管理员明确启用。</NAlert>
          <div class="grid gap-3 md:grid-cols-2">
            <label class="text-sm">整体满意度问题<NInput v-model:value="config.satisfaction_prompt" maxlength="500"/></label>
            <label class="text-sm">服务质量问题<NInput v-model:value="config.service_quality_prompt" maxlength="500"/></label>
            <label class="text-sm">服务人员表现问题<NInput v-model:value="config.staff_quality_prompt" maxlength="500"/></label>
            <label class="text-sm">文字报告提示<NInput v-model:value="config.report_prompt" type="textarea" maxlength="1000"/></label>
            <label class="text-sm">私聊任务说明<NInput v-model:value="config.private_prompt" type="textarea" maxlength="1000"/></label>
            <label class="text-sm">逾期群公告模板<NInput v-model:value="config.overdue_notice_template" type="textarea" maxlength="2000"/></label>
          </div>
          <p class="text-xs text-slate-500">公告支持 {user}、{service}、{penalty}。报告正文只对有该群访问权限的管理员可见，不会发送到群内；请提醒用户不要填写身份证、住址、联系方式等敏感信息。</p>
          <NButton type="primary" :loading="saving" :disabled="saving" @click="save">保存本群反馈设置</NButton>
        </div>
      </NCard>
      <NCard title="本群报告记录" class="rounded-xl shadow-sm">
        <template #header-extra><NButton size="small" :loading="reportsLoading" @click="refreshReports">刷新</NButton></template>
        <div v-if="reportsLoading&&!reports.length" class="text-sm text-slate-500">正在加载…</div>
        <div v-else-if="!reports.length" class="text-sm text-slate-500">暂无已提交的报告。待办和逾期任务可在抽奖记录中查看其中奖记录；私聊机器人发送“体验报告”可提交。</div>
        <div v-else class="space-y-3">
          <article v-for="item in reports" :key="item.report.id" class="rounded-lg border border-slate-200 p-4">
            <div class="flex flex-wrap items-center gap-2"><strong>{{ item.case?.service_name || '服务体验' }}</strong><NTag size="small">{{ item.case?.display_name || `用户 ${item.report.tg_user_id}` }}</NTag><NTag size="small" type="success">{{ statusLabel(item.case?.status||'submitted') }}</NTag><span class="ml-auto text-xs text-slate-500">{{ date(item.report.created_at) }}</span></div>
            <div class="mt-2 text-sm">满意度 {{ item.report.satisfaction_rating }}/5 · 服务质量 {{ item.report.service_quality_rating }}/5 · 服务人员表现 {{ item.report.staff_quality_rating }}/5</div>
            <p class="mt-2 whitespace-pre-wrap break-words rounded bg-slate-50 p-3 text-sm">{{ item.report.report_text }}</p>
            <p v-if="item.case?.service_provider" class="mt-2 text-xs text-slate-500">服务提供方：{{ item.case.service_provider }}</p>
          </article>
        </div>
      </NCard>
    </template>
  </div>
</template>
