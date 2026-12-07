<script setup lang="ts">
import { ref, watch } from 'vue'
import { NAlert, NButton, NInput, NInputNumber } from 'naive-ui'
import { apiFetch } from '../api/client'

const props = defineProps<{ groupId: string; chats: any[] }>()
const results = ref<Record<number, { id: number; group: string; status: string; message: string }>>({})
const checking = ref<number | null>(null)
watch(() => props.groupId, () => { results.value = {}; checking.value = null })

function add() { props.chats.push({ chat_id: null, title: '', invite_link: '' }); results.value = {} }
function remove(index: number) { props.chats.splice(index, 1); results.value = {} }
async function check(index: number) {
  const id = props.chats[index]?.chat_id
  const group = props.groupId
  if (!Number.isSafeInteger(id) || id >= 0) {
    results.value[index] = { id, group, status: 'invalid', message: '请输入完整的负数频道或群组 ID。' }
    return
  }
  checking.value = index
  try {
    const data = await apiFetch(`/api/groups/${group}/force-sub/check`, { method: 'POST', body: JSON.stringify({ chat_id: id }) })
    if (props.groupId === group && props.chats[index]?.chat_id === id) results.value[index] = { id, group, status: data.status, message: data.message }
  } catch (error: any) {
    if (props.groupId === group && props.chats[index]?.chat_id === id) results.value[index] = { id, group, status: 'unavailable', message: error.message || '检查失败，请稍后重试。' }
  } finally { checking.value = null }
}
</script>

<template>
  <div class="space-y-3">
    <p class="text-sm text-slate-600">请将当前机器人添加到每个目标频道或群组并设为管理员，再填写完整负数 ID。加入链接仅用于跳转，不代替 ID。保存前可检查机器人权限。</p>
    <div v-for="(chat, index) in chats" :key="index" class="space-y-2 rounded-lg bg-slate-50 p-3">
      <div class="grid grid-cols-1 gap-2 md:grid-cols-3">
        <NInputNumber v-model:value="chat.chat_id" :precision="0" :show-button="false" placeholder="频道/群 ID，例如 -1001234567890" />
        <NInput v-model:value="chat.title" placeholder="显示名称" />
        <NInput v-model:value="chat.invite_link" placeholder="加入链接 https://t.me/..." />
      </div>
      <div class="flex gap-2">
        <NButton size="small" :loading="checking === index" :disabled="checking !== null" @click="check(index)">检查机器人权限</NButton>
        <NButton size="small" type="error" quaternary :disabled="checking !== null" @click="remove(index)">删除</NButton>
      </div>
      <NAlert v-if="results[index] && results[index].id === chat.chat_id && results[index].group === groupId" :type="results[index].status === 'ready' ? 'success' : 'warning'" :show-icon="false">{{ results[index].message }}</NAlert>
    </div>
    <NButton size="small" dashed block :disabled="checking !== null" @click="add">+ 添加强制关注频道/群组</NButton>
  </div>
</template>
