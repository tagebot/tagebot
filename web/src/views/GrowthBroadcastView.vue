<script setup lang="ts">
import TelegramEditor from '../components/TelegramEditor.vue'
import { computed, ref, onMounted, watch } from 'vue'
import { NAlert, NCard, NForm, NFormItem, NSelect, NInputNumber, NInput, NButton, NTable, NTag, NEmpty, NSpace, useMessage } from 'naive-ui'
import { apiFetch } from '../api/client'
import { useGroupStore } from '../stores/group'

const groupStore = useGroupStore()
const message = useMessage()
const bots = ref<any[]>([])
const history = ref<any[]>([])
const sending = ref(false)
const testing = ref(false)
const lastResults = ref<any[]>([])
const lastSendWasTest = ref(false)
const form = ref({
  bot_id: '',
  target_group_ids: [] as string[],
  topic_id: null as number | null,
  content: '',
  parse_mode: 'HTML',
})
const currentHistory = computed(() => history.value.filter(task =>
  groupStore.currentGroupId && Array.isArray(task.target_group_ids) && task.target_group_ids.includes(groupStore.currentGroupId)))
const availableGroups = computed(() => groupStore.groups.filter(g => g.bot_id === form.value.bot_id))
watch(() => form.value.bot_id, () => {
  const allowed = new Set(availableGroups.value.map(g => g.id))
  form.value.target_group_ids = form.value.target_group_ids.filter(id => allowed.has(id))
})

async function loadData() {
  const [bRes, hRes] = await Promise.all([apiFetch('/api/bots'), apiFetch('/api/broadcasts')])
  bots.value = bRes.bots || []
  history.value = hRes.broadcasts || []
  if (!form.value.bot_id) {
    const current = groupStore.groups.find(g => g.id === groupStore.currentGroupId)
    if (current && bots.value.some(bot => bot.id === current.bot_id)) {
      form.value.bot_id = current.bot_id
      form.value.target_group_ids = [current.id]
    }
  }
}

onMounted(loadData)

async function sendBroadcast() {
  if (!form.value.bot_id || form.value.target_group_ids.length === 0 || !form.value.content.trim()) {
    message.warning('请选择发送机器人、目标群组并填写广播内容')
    return
  }
  sending.value = true
  lastSendWasTest.value = false
  try {
    const res = await apiFetch('/api/broadcasts', {
      method: 'POST',
      body: JSON.stringify(form.value),
    })
    lastResults.value = res.results || []
    if (res.broadcast.failed_count === 0) {
      message.success(`广播发送完成：成功 ${res.broadcast.sent_count} 个群`)
      form.value.content = ''
    } else if (res.broadcast.sent_count > 0) {
      message.warning(`广播部分失败：成功 ${res.broadcast.sent_count} 个，失败 ${res.broadcast.failed_count} 个；请查看下方错误`)
    } else {
      message.error(`广播未发送成功：${res.broadcast.failed_count} 个目标失败；请查看下方错误`)
    }
    await loadData()
  } catch (e: any) {
    message.error(e.message)
  } finally {
    sending.value = false
  }
}

async function testSend() {
  const groupId = form.value.target_group_ids[0]
  const target = availableGroups.value.find(group => group.id === groupId)
  if (!groupId || !target || !form.value.content.trim()) {
    message.warning('请先选择机器人、至少一个目标群组并填写广播内容')
    return
  }
  testing.value = true
  lastSendWasTest.value = true
  lastResults.value = []
  try {
    const res = await apiFetch('/api/broadcasts', {
      method: 'POST',
      body: JSON.stringify({ ...form.value, target_group_ids: [groupId], test_only: true }),
    })
    lastResults.value = [{ title: target.title, success: true, warning: res.warning }]
    message.success(`测试消息已发送至「${target.title}」，正文未清空`)
  } catch (e: any) {
    lastResults.value = [{ title: target.title, success: false, error: e.message || '发送失败' }]
    message.error(e.message || '测试发送失败')
  } finally {
    testing.value = false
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
          <NFormItem label="Forum 话题 Topic ID（可选，留空发主群）">
            <NInputNumber v-model:value="form.topic_id" clearable :show-button="false" :min="1" :precision="0" class="w-full" />
          </NFormItem>
          <NFormItem label="广播正文（支持 HTML 富文本标签）">
            <TelegramEditor v-model:value="form.content" :rows="5" placeholder="<b>重要通知</b>：..." />
          </NFormItem>
          <p class="mb-3 text-xs text-slate-500">测试发送会向所选列表中的第一个群组发送一条实际消息，不写入广播记录。Topic ID 仅用于 Forum 群；普通群和频道会发送到主聊天。</p>
          <NSpace vertical class="w-full">
            <NButton block :loading="testing" :disabled="sending" @click="testSend">测试发送到首个所选群组</NButton>
            <NButton type="primary" block :loading="sending" :disabled="testing" @click="sendBroadcast">立即推送至选中群组</NButton>
          </NSpace>
        </NForm>
      </NCard>

      <NAlert v-if="lastResults.length" :type="lastResults.every(r => r.success) ? 'success' : (lastResults.some(r => r.success) ? 'warning' : 'error')" :title="lastSendWasTest ? '测试发送结果' : '逐群发送结果'" class="rounded-xl">
        <div v-for="(result, index) in lastResults" :key="`${result.group_id || result.title}-${index}`" class="mb-1 break-words">
          <b>{{ result.title }}</b>：{{ result.success ? '发送成功' : (result.error || '发送失败') }}
          <span v-if="result.warning">（{{ result.warning }}）</span>
        </div>
      </NAlert>

      <NCard title="📜 最近 50 条广播中的当前群记录" class="rounded-xl shadow-sm">
        <NEmpty v-if="currentHistory.length === 0" :description="groupStore.currentGroupId ? '最近 50 条广播中没有当前群的记录' : '请先选择管理群组'" />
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
            <tr v-for="h in currentHistory" :key="h.id">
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
