<script setup lang="ts">
import TelegramEditor from '../components/TelegramEditor.vue'
import { ref, onMounted, watch } from 'vue'
import { NCard, NForm, NFormItem, NInputNumber, NInput, NSelect, NSwitch, NButton, NSpace, NTag, NEmpty, useMessage } from 'naive-ui'
import { apiFetch } from '../api/client'
import { useGroupStore } from '../stores/group'
import NoGroupSelected from '../components/NoGroupSelected.vue'

const groupStore = useGroupStore()
const message = useMessage()
const filters = ref<any[]>([])
let filtersRequest = 0
const newFilter = ref({
  name: '',
  pattern: '',
  is_regex: false,
  action: 'delete',
  mute_seconds: 3600,
  reply_text: '',
})

async function loadFilters() {
  const request = ++filtersRequest
  const groupId = groupStore.currentGroupId
  filters.value = []
  if (!groupId) return
  try {
    const res = await apiFetch(`/api/groups/${groupId}/filters`)
    if (request === filtersRequest && groupStore.currentGroupId === groupId) filters.value = res.rules || []
  } catch (e: any) {
    if (request === filtersRequest && groupStore.currentGroupId === groupId) message.error(e.message || '加载过滤规则失败')
  }
}

watch(() => groupStore.currentGroupId, () => {
  newFilter.value = { name: '', pattern: '', is_regex: false, action: 'delete', mute_seconds: 3600, reply_text: '' }
  void loadFilters()
}, { flush: 'sync' })
onMounted(loadFilters)

async function saveLadder() {
  await groupStore.saveSettings()
  message.success('警告处罚阶梯已保存')
}

async function addFilter() {
  if (!groupStore.currentGroupId || !newFilter.value.name.trim() || !newFilter.value.pattern.trim()) return
  try {
    await apiFetch(`/api/groups/${groupStore.currentGroupId}/filters`, {
      method: 'POST',
      body: JSON.stringify(newFilter.value),
    })
    message.success('敏感词过滤规则已添加')
    newFilter.value = { name: '', pattern: '', is_regex: false, action: 'delete', mute_seconds: 3600, reply_text: '' }
    await loadFilters()
  } catch (e: any) {
    message.error(e.message)
  }
}

async function removeFilter(id: string) {
  await apiFetch(`/api/groups/${groupStore.currentGroupId}/filters/${id}`, { method: 'DELETE' })
  message.success('规则已删除')
  await loadFilters()
}
</script>

<template>
  <div class="space-y-4">
    <h1 class="text-2xl font-bold text-slate-900">⚔️ 敏感词过滤与警告处罚阶梯</h1>
    <NoGroupSelected v-if="!groupStore.currentGroup" />

    <template v-else>
      <NCard title="📈 阶梯警告升级规则" class="rounded-xl shadow-sm">
        <NForm label-placement="left" label-width="180" class="max-w-2xl">
          <NFormItem label="累计多少次警告自动禁言">
            <NInputNumber v-model:value="groupStore.currentGroup.settings.warn_mute_threshold" :min="1" />
          </NFormItem>
          <NFormItem label="自动禁言时长（秒）">
            <NInputNumber v-model:value="groupStore.currentGroup.settings.warn_mute_seconds" :min="60" />
          </NFormItem>
          <NFormItem label="累计多少次警告自动封禁">
            <NInputNumber v-model:value="groupStore.currentGroup.settings.warn_ban_threshold" :min="1" />
          </NFormItem>
          <NButton type="primary" :loading="groupStore.saving" @click="saveLadder">保存处罚阶梯</NButton>
        </NForm>
      </NCard>

      <NCard title="🛡️ 关键词与正则表达式拦截规则库" class="rounded-xl shadow-sm">
        <div class="grid grid-cols-1 md:grid-cols-12 gap-2 mb-4">
          <NInput v-model:value="newFilter.name" placeholder="规则名称" class="md:col-span-2" />
          <NInput v-model:value="newFilter.pattern" placeholder="违规词或正则表达式" class="md:col-span-4" />
          <NSelect
            v-model:value="newFilter.action"
            class="md:col-span-2"
            :options="[
              { label: '仅删除', value: 'delete' },
              { label: '删除并警告', value: 'warn' },
              { label: '删除并禁言', value: 'mute' },
              { label: '删除并踢出', value: 'kick' },
              { label: '删除并封禁', value: 'ban' },
            ]"
          />
          <TelegramEditor v-model:value="newFilter.reply_text" placeholder="提示文案（可选，支持 {user}）" class="md:col-span-2" />
          <NSpace align="center" class="md:col-span-2">
            <NSwitch v-model:value="newFilter.is_regex"><template #checked>正则</template><template #unchecked>词组</template></NSwitch>
            <NButton type="primary" @click="addFilter">新增</NButton>
          </NSpace>
        </div>

        <NEmpty v-if="filters.length === 0" description="当前群组暂无自定义敏感词过滤规则" />
        <div v-else class="space-y-2">
          <div v-for="r in filters" :key="r.id" class="flex items-center justify-between p-3 bg-slate-50 rounded-lg border border-slate-100">
            <div>
              <span class="font-bold">{{ r.name }}</span>
              <NTag size="small" class="ml-2">{{ r.is_regex ? 'REGEX' : 'KEYWORD' }}</NTag>
              <NTag size="small" type="warning" class="ml-1">{{ r.action }}</NTag>
              <div class="text-xs font-mono text-slate-500 mt-1">{{ r.pattern }}</div>
            </div>
            <NButton size="small" type="error" quaternary @click="removeFilter(r.id)">删除</NButton>
          </div>
        </div>
      </NCard>
    </template>
  </div>
</template>
