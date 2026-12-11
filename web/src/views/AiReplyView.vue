<script setup lang="ts">
import { ref, watch } from 'vue'
import { NAlert, NButton, NCard, NInput, NInputNumber, NSwitch, useMessage } from 'naive-ui'
import { apiFetch } from '../api/client'
import { useGroupStore } from '../stores/group'
import NoGroupSelected from '../components/NoGroupSelected.vue'

const groups=useGroupStore(), message=useMessage()
const empty=()=>({enabled:false,endpoint:'',model:'',system_prompt:'',cooldown_seconds:10,has_api_key:false})
const config=ref(empty()), key=ref(''), clearKey=ref(false), saving=ref(false), testing=ref(false), loading=ref(false)
const question=ref('你好，请介绍一下你能提供的帮助。'), answer=ref(''), testWarning=ref('')
let generation=0
watch(()=>groups.currentGroupId,async id=>{
  const current=++generation; config.value=empty();key.value='';clearKey.value=false;answer.value='';testWarning.value=''
  if(!id){loading.value=false;return}
  loading.value=true
  try {const data=await apiFetch(`/api/groups/${id}/ai`);if(current===generation)config.value=data.settings}
  catch(e:any){if(current===generation)message.error(e.message)}
  finally {if(current===generation)loading.value=false}
},{immediate:true})
async function save(){
  const id=groups.currentGroupId, current=generation;if(!id||saving.value||loading.value)return
  saving.value=true
  try {
    await apiFetch(`/api/groups/${id}/ai`,{method:'PUT',body:JSON.stringify({...config.value,api_key:key.value||null,clear_api_key:clearKey.value})})
    const data=await apiFetch(`/api/groups/${id}/ai`)
    if(generation===current){config.value=data.settings;key.value='';clearKey.value=false;message.success('AI 配置已保存')}
  } catch(e:any){if(generation===current)message.error(e.message)} finally{saving.value=false}
}
async function test(){
  const id=groups.currentGroupId, current=generation;if(!id||testing.value)return;testing.value=true;answer.value='';testWarning.value=''
  try{const data=await apiFetch(`/api/groups/${id}/ai/test`,{method:'POST',body:JSON.stringify({question:question.value})});if(generation===current){answer.value=data.answer;if(data.enabled===false)testWarning.value='接口连接成功，但本群 AI 自动回复尚未启用；请打开开关并保存。'}}
  catch(e:any){if(generation===current)message.error(e.message)} finally{testing.value=false}
}
</script>
<template>
  <div class="space-y-4">
    <h1 class="text-2xl font-bold text-slate-900">🤖 群组 AI 自动回复</h1>
    <NoGroupSelected v-if="!groups.currentGroup" />
    <template v-else>
      <NAlert type="info">配置只属于顶部所选群组和机器人。启用并保存后，群友或匿名管理员可回复该机器人的消息提问，或在消息开头 @机器人并提问；群管指令优先。提问和系统设定会发送给第三方，不发送历史聊天。接口测试成功不代表群内功能已启用。机器人须能收到群消息且具有发言权限；AI 目前支持 Docker 部署。</NAlert>
      <NAlert type="warning">系统设定会作为最高优先级提示词发送，但模型可能不完全遵守；请不要依赖 AI 执行管理操作或承诺绝对准确。接口调用可能产生费用。</NAlert>
      <NCard title="接口与系统设定" class="rounded-xl shadow-sm">
        <div class="space-y-4">
          <label class="flex items-center gap-2"><NSwitch v-model:value="config.enabled" :disabled="loading" />启用本群 AI 自动回复</label>
          <label class="block">Chat Completions 接口地址<NInput v-model:value="config.endpoint" placeholder="https://example.com/v1/chat/completions" /></label>
          <label class="block">模型名称<NInput v-model:value="config.model" placeholder="填写服务商提供的模型名称" /></label>
          <label class="block">API 密钥<NInput :key="groups.currentGroupId" v-model:value="key" type="password" show-password-on="click" :placeholder="config.has_api_key ? '已保存，留空保留原密钥' : '请输入密钥'" /></label>
          <label v-if="config.has_api_key" class="flex items-center gap-2"><input v-model="clearKey" type="checkbox">清除已保存的密钥</label>
          <label class="block">系统设定<NInput v-model:value="config.system_prompt" type="textarea" :autosize="{minRows:5}" maxlength="4000" show-count placeholder="定义机器人的身份、回复范围与规则" /></label>
          <label class="block">同一用户请求间隔（秒）<NInputNumber v-model:value="config.cooldown_seconds" :min="1" :max="3600" /></label>
          <p class="text-sm text-slate-500">更换接口地址时需重新填写或清除密钥。冷却时间按服务实例计算，多实例部署需要额外的统一限流。</p>
          <NButton type="primary" :loading="saving" :disabled="loading" @click="save">保存配置</NButton>
        </div>
      </NCard>
      <NCard title="测试已保存的配置" class="rounded-xl shadow-sm">
        <NInput v-model:value="question" type="textarea" :autosize="{minRows:2}" maxlength="2000" />
        <NButton class="mt-3" :loading="testing" :disabled="loading" @click="test">测试连接与回复</NButton>
        <NAlert v-if="testWarning" type="warning" class="mt-3">{{ testWarning }}</NAlert>
        <p v-if="answer" class="mt-3 whitespace-pre-wrap rounded bg-slate-50 p-3">{{ answer }}</p>
      </NCard>
    </template>
  </div>
</template>
