<script setup lang="ts">
import { ref, watch } from 'vue'
import { NAlert, NButton, NCard, NEmpty, NSelect, NSpace, useMessage } from 'naive-ui'
import { apiFetch } from '../api/client'

const props = defineProps<{ groupId: string }>()
const message = useMessage()
const rows = ref<Array<{ command: string; description: string; visibility: string }>>([])
const defaults = ref<Record<string, string>>({})
const loading = ref(false)
const saving = ref(false)
const error = ref('')

const options = [
  { label: '群内所有成员可见', value: 'members' },
  { label: '仅群管理员可见', value: 'admins' },
  { label: '不显示', value: 'hidden' },
]

watch(() => props.groupId, () => { void load() }, { immediate: true })

async function load() {
  if (!props.groupId) return
  loading.value = true
  error.value = ''
  try {
    const result = await apiFetch(`/api/groups/${props.groupId}/commands`)
    rows.value = result.commands || []
    defaults.value = Object.fromEntries(rows.value.map(row => [row.command, row.visibility]))
  } catch (e: any) {
    error.value = e.message || '无法加载机器人指令设置'
  } finally {
    loading.value = false
  }
}

function setAllAdmins() {
  rows.value.forEach(row => { row.visibility = 'admins' })
}

function restoreDefaults() {
  rows.value.forEach(row => { row.visibility = defaults.value[row.command] || 'admins' })
}

async function save() {
  if (saving.value || !props.groupId) return
  saving.value = true
  try {
    const visibility = Object.fromEntries(rows.value.map(row => [row.command, row.visibility]))
    const result = await apiFetch(`/api/groups/${props.groupId}/commands`, {
      method: 'PUT', body: JSON.stringify({ visibility }),
    })
    if (result.warning) message.warning(result.warning)
    else message.success('群内指令可见范围已保存并同步')
    await load()
  } catch (e: any) {
    message.error(e.message || '保存指令可见范围失败')
  } finally {
    saving.value = false
  }
}

async function sync() {
  if (!props.groupId) return
  loading.value = true
  try {
    await apiFetch(`/api/groups/${props.groupId}/commands/sync`, { method: 'POST' })
    message.success('Telegram 群内指令菜单已重新同步')
  } catch (e: any) {
    message.error(e.message || '同步指令菜单失败')
  } finally {
    loading.value = false
  }
}
</script>

<template>
  <div class="space-y-4 mt-2">
    <NAlert type="info" :show-icon="false">
      群菜单按 Telegram 群组作用域同步：普通成员只会看到“所有成员可见”的指令；管理员菜单会额外显示“仅群管理员可见”的指令。隐藏菜单只影响提示和自动补全，服务器仍会按原有权限校验实际操作。
    </NAlert>
    <NAlert type="warning" :show-icon="false">
      首次升级后，请在“多机器人管理”对每个 Bot 点击一次“同步命令菜单”，清除旧的全局群命令并重建各群菜单。之后保存本群指令设置、Bot 新加入群组时会自动同步。
    </NAlert>
    <NCard size="small" class="rounded-lg">
      <div class="flex flex-wrap items-center justify-between gap-3 mb-4">
        <div>
          <div class="font-semibold text-slate-800">群内机器人指令</div>
          <div class="text-xs text-slate-500 mt-1">可按群单独设置，不影响同一机器人管理的其他群。</div>
        </div>
        <NSpace>
          <NButton size="small" secondary :disabled="loading" @click="restoreDefaults">恢复推荐范围</NButton>
          <NButton size="small" secondary :disabled="loading" @click="setAllAdmins">全部仅管理员可见</NButton>
          <NButton size="small" secondary :loading="loading" @click="sync">重新同步</NButton>
        </NSpace>
      </div>
      <NAlert v-if="error" type="error" class="mb-3">{{ error }}</NAlert>
      <NEmpty v-if="!loading && !rows.length" description="暂无可配置的群组指令" />
      <div v-else class="divide-y divide-slate-100">
        <div v-for="row in rows" :key="row.command" class="grid grid-cols-1 md:grid-cols-[minmax(0,1fr)_220px] items-center gap-2 py-2.5">
          <div>
            <code class="font-semibold text-indigo-700">/{{ row.command }}</code>
            <span class="ml-2 text-sm text-slate-600">{{ row.description }}</span>
          </div>
          <NSelect v-model:value="row.visibility" size="small" :options="options" :disabled="loading || saving" />
        </div>
      </div>
      <div class="flex justify-end mt-4">
        <NButton type="primary" :loading="saving" :disabled="loading || saving" @click="save">保存并同步群内指令</NButton>
      </div>
    </NCard>
  </div>
</template>
