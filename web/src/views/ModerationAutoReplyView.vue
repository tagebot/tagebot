<script setup lang="ts">
import TelegramEditor from '../components/TelegramEditor.vue'
import { ref, onMounted, watch } from 'vue'
import { NCard, NInput, NSelect, NInputNumber, NSwitch, NButton, NTag, NSpace, NEmpty, useMessage } from 'naive-ui'
import { apiFetch } from '../api/client'
import { useGroupStore } from '../stores/group'
import NoGroupSelected from '../components/NoGroupSelected.vue'

const groupStore = useGroupStore()
const message = useMessage()
const rules = ref<any[]>([])
let rulesRequest = 0
const form = ref({
  keyword: '',
  match_type: 'contains',
  reply_text: '',
  delete_trigger: false,
  delete_after_secs: 0,
  priority: 0,
})

async function loadRules() {
  const request = ++rulesRequest
  const groupId = groupStore.currentGroupId
  rules.value = []
  if (!groupId) return
  try {
    const res = await apiFetch(`/api/groups/${groupId}/auto-replies`)
    if (request === rulesRequest && groupStore.currentGroupId === groupId) rules.value = res.rules || []
  } catch (e: any) {
    if (request === rulesRequest && groupStore.currentGroupId === groupId) message.error(e.message || '加载自动回复失败')
  }
}

watch(() => groupStore.currentGroupId, () => {
  form.value = { keyword: '', match_type: 'contains', reply_text: '', delete_trigger: false, delete_after_secs: 0, priority: 0 }
  void loadRules()
}, { flush: 'sync' })
onMounted(loadRules)

async function addRule() {
  if (!groupStore.currentGroupId || !form.value.keyword.trim() || !form.value.reply_text.trim()) return
  try {
    await apiFetch(`/api/groups/${groupStore.currentGroupId}/auto-replies`, {
      method: 'POST',
      body: JSON.stringify(form.value),
    })
    message.success('自动回复规则已添加')
    form.value = { keyword: '', match_type: 'contains', reply_text: '', delete_trigger: false, delete_after_secs: 0, priority: 0 }
    await loadRules()
  } catch (e: any) {
    message.error(e.message)
  }
}

async function removeRule(id: string) {
  await apiFetch(`/api/groups/${groupStore.currentGroupId}/auto-replies/${id}`, { method: 'DELETE' })
  message.success('已删除规则')
  await loadRules()
}
</script>

<template>
  <div class="space-y-4">
    <h1 class="text-2xl font-bold text-slate-900">💬 关键词自动回复引擎</h1>
    <NoGroupSelected v-if="!groupStore.currentGroup" />

    <NCard v-else class="rounded-xl shadow-sm">
      <div class="grid grid-cols-1 md:grid-cols-12 gap-2 mb-4">
        <NInput v-model:value="form.keyword" placeholder="触发关键词或正则" class="md:col-span-3" />
        <NSelect
          v-model:value="form.match_type"
          class="md:col-span-2"
          :options="[
            { label: '包含匹配', value: 'contains' },
            { label: '精准全等', value: 'exact' },
            { label: '前缀匹配', value: 'prefix' },
            { label: '正则表达式', value: 'regex' },
          ]"
        />
        <TelegramEditor v-model:value="form.reply_text" placeholder="回复内容（支持 HTML 与 {user} / {group}）" class="md:col-span-4" />
        <NInputNumber v-model:value="form.delete_after_secs" :min="0" placeholder="自毁秒" class="md:col-span-1" />
        <NSpace align="center" class="md:col-span-2">
          <NSwitch v-model:value="form.delete_trigger"><template #checked>删原词</template><template #unchecked>留原词</template></NSwitch>
          <NButton type="primary" @click="addRule">添加</NButton>
        </NSpace>
      </div>

      <NEmpty v-if="rules.length === 0" description="暂无自动回复规则，可配置常见问答（如官网、客服、规则）" />
      <div v-else class="space-y-2">
        <div v-for="r in rules" :key="r.id" class="flex items-center justify-between p-3 bg-slate-50 rounded-lg border border-slate-100">
          <div>
            <span class="font-bold text-slate-900">{{ r.keyword }}</span>
            <NTag size="small" type="info" class="ml-2">{{ r.match_type }}</NTag>
            <NTag v-if="r.delete_trigger" size="small" type="warning" class="ml-1">静默删触发词</NTag>
            <NTag v-if="r.delete_after_secs > 0" size="small" class="ml-1">{{ r.delete_after_secs }}s 自毁</NTag>
            <div class="text-xs text-slate-600 mt-1">{{ r.reply_text }}</div>
          </div>
          <NButton size="small" type="error" quaternary @click="removeRule(r.id)">删除</NButton>
        </div>
      </div>
    </NCard>
  </div>
</template>
