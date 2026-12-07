<script setup lang="ts">
import { ref, onMounted, watch } from 'vue'
import { NCard, NForm, NFormItem, NSwitch, NInputNumber, NButton, NTable, NTag, NEmpty, useMessage } from 'naive-ui'
import { apiFetch } from '../api/client'
import { useGroupStore } from '../stores/group'
import NoGroupSelected from '../components/NoGroupSelected.vue'

const groupStore = useGroupStore()
const message = useMessage()
const invites = ref<any[]>([])
let invitesRequest = 0

async function loadInvites() {
  const request = ++invitesRequest
  const groupId = groupStore.currentGroupId
  invites.value = []
  if (!groupId) return
  try {
    const res = await apiFetch(`/api/groups/${groupId}/invites`)
    if (request === invitesRequest && groupStore.currentGroupId === groupId) invites.value = res.invites || []
  } catch (e: any) {
    if (request === invitesRequest && groupStore.currentGroupId === groupId) message.error(e.message || '加载邀请记录失败')
  }
}

watch(() => groupStore.currentGroupId, loadInvites, { flush: 'sync' })
onMounted(loadInvites)

async function save() {
  await groupStore.saveSettings()
  message.success('邀请裂变与审批配置已保存')
}

function exportCsv() {
  const header = 'CreatorName,CreatorTGID,InviteURL,UsesCount,RequireApproval\n'
  const rows = invites.value
    .map((i) => `"${(i.creator_name || '').replace(/"/g, '""')}",${i.creator_tg_id},"${i.invite_url}",${i.uses_count},${i.creates_join_request}`)
    .join('\n')
  const blob = new Blob([header + rows], { type: 'text/csv;charset=utf-8;' })
  const url = URL.createObjectURL(blob)
  const a = document.createElement('a')
  a.href = url
  a.download = `invites_${groupStore.currentGroupId}.csv`
  a.click()
  URL.revokeObjectURL(url)
}
</script>

<template>
  <div class="space-y-4">
    <h1 class="text-2xl font-bold text-slate-900">🔗 专属邀请链接与裂变统计</h1>
    <NoGroupSelected v-if="!groupStore.currentGroup" />

    <template v-else>
      <NCard title="⚙️ 邀请奖励与入群审批设置" size="small" class="rounded-xl shadow-sm max-w-2xl">
        <NForm label-placement="left" label-width="190">
          <NFormItem label="开启邀请裂变积分奖励">
            <NSwitch v-model:value="groupStore.currentGroup.settings.referral_enabled" />
          </NFormItem>
          <NFormItem label="每邀1人通过验证奖励积分">
            <NInputNumber v-model:value="groupStore.currentGroup.settings.referral_reward_points" :min="0" />
          </NFormItem>
          <NFormItem label="邀请链接需管理员审批入群">
            <NSwitch v-model:value="groupStore.currentGroup.settings.invite_require_approval" />
          </NFormItem>
          <NButton type="primary" :loading="groupStore.saving" @click="save">保存邀请配置</NButton>
        </NForm>
      </NCard>

      <NCard class="rounded-xl shadow-sm">
        <template #header>
          <div class="flex items-center justify-between">
            <span>🏆 成员专属追踪链接排行榜（共 {{ invites.length }} 条）</span>
            <NButton size="small" secondary :disabled="invites.length === 0" @click="exportCsv">导出 CSV</NButton>
          </div>
        </template>
        <NEmpty v-if="invites.length === 0" description="暂无邀请链接。群友可私聊对应群 bot 发送「邀请」生成专属追踪链接" />
        <NTable v-else size="small" :bordered="false">
          <thead>
            <tr>
              <th>创建成员</th>
              <th>Telegram ID</th>
              <th>专属邀请链接</th>
              <th>审批模式</th>
              <th>有效邀请人数</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="inv in invites" :key="inv.id">
              <td class="font-bold">{{ inv.creator_name }}</td>
              <td class="font-mono text-xs">{{ inv.creator_tg_id }}</td>
              <td class="font-mono text-xs text-indigo-600">{{ inv.invite_url }}</td>
              <td>{{ inv.creates_join_request ? '需审批' : '免审直进' }}</td>
              <td><NTag type="success" size="small">{{ inv.uses_count }} 人</NTag></td>
            </tr>
          </tbody>
        </NTable>
      </NCard>
    </template>
  </div>
</template>
