<script setup lang="ts">
import { computed, ref, onMounted, watch } from 'vue'
import { NCard, NForm, NFormItem, NSelect, NInputNumber, NInput, NButton, NTable, NTag, NEmpty, useMessage } from 'naive-ui'
import { apiFetch } from '../api/client'
import { useGroupStore } from '../stores/group'

const groupStore = useGroupStore()
const message = useMessage()
const bots = ref<any[]>([])
const history = ref<any[]>([])
const sending = ref(false)
const form = ref({
  bot_id: '',
  target_group_ids: [] as string[],
  topic_id: null as number | null,
  content: '',
})
const availableGroups = computed(() => groupStore.groups.filter(g => g.bot_id === form.value.bot_id))
watch(() => form.value.bot_id, () => {
  const allowed = new Set(availableGroups.value.map(g => g.id))
  form.value.target_group_ids = form.value.target_group_ids.filter(id => allowed.has(id))
})

async function loadData() {
  const [bRes, hRes] = await Promise.all([apiFetch('/api/bots'), apiFetch('/api/broadcasts')])
  bots.value = bRes.bots || []
  history.value = hRes.broadcasts || []
  if (bots.value.length > 0 && !form.value.bot_id) {
    form.value.bot_id = bots.value[0].id
  }
}

onMounted(loadData)

async function sendBroadcast() {
  if (!form.value.bot_id || form.value.target_group_ids.length === 0 || !form.value.content.trim()) {
    message.warning('请选择发送机器人、目标群组并填写广播内容')
    return
  }
  sending.value = true
  try {
    const res = await apiFetch('/api/broadcasts', {
      method: 'POST',
      body: JSON.stringify(form.value),
    })
    message.success(`广播发送完成：成功 ${res.broadcast.sent_count} 个群，失败 ${res.broadcast.failed_count} 个群`)
    form.value.content = ''
    await loadData()
  } catch (e: any) {
    message.error(e.message)
  } finally {
    sending.value = false
  }
}
</script>

<template>
  <div class="space-y-4">
    <h1 class="text-2xl font-bold text-slate-900">📢 多群与 Forum 话题广播中心</h1>

    <div class="grid grid-cols-1 lg:grid-cols-2 gap-4">
      <NCard title="🚀 新建群发公告" class="rounded-xl shadow-sm">
        <NForm>
          <NFormItem label="执行发送机器人">
            <NSelect v-model:value="form.bot_id" :options="bots.map(b => ({ label: b.name, value: b.id }))" />
          </NFormItem>
          <NFormItem label="目标群组（可多选）">
            <NSelect
              v-model:value="form.target_group_ids"
              multiple
              :options="availableGroups.map(g => ({ label: g.title, value: g.id }))"
            />
          </NFormItem>
          <NFormItem label="指定 Forum 话题 Topic ID（可选，留空发主群）">
            <NInputNumber v-model:value="form.topic_id" clearable :show-button="false" class="w-full" />
          </NFormItem>
          <NFormItem label="广播正文（支持 HTML 富文本标签）">
            <NInput v-model:value="form.content" type="textarea" :rows="5" placeholder="<b>重要通知</b>：..." />
          </NFormItem>
          <NButton type="primary" block :loading="sending" @click="sendBroadcast">立即推送至选中群组</NButton>
        </NForm>
      </NCard>

      <NCard title="📜 最近广播发送记录" class="rounded-xl shadow-sm">
        <NEmpty v-if="history.length === 0" description="暂无广播记录" />
        <NTable v-else size="small" :bordered="false">
          <thead>
            <tr>
              <th>操作人</th>
              <th>内容摘要</th>
              <th>成功/失败</th>
              <th>状态</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="h in history" :key="h.id">
              <td>{{ h.created_by }}</td>
              <td class="text-xs text-slate-600 max-w-xs truncate">{{ h.content }}</td>
              <td>{{ h.sent_count }} / {{ h.failed_count }}</td>
              <td><NTag size="small" :type="h.status === 'sent' ? 'success' : 'warning'">{{ h.status }}</NTag></td>
            </tr>
          </tbody>
        </NTable>
      </NCard>
    </div>
  </div>
</template>
