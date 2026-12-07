<script setup lang="ts">
import { ref, onMounted, watch } from 'vue'
import { NCard, NInput, NButton, NTable, NTag, NEmpty, useMessage } from 'naive-ui'
import { apiFetch } from '../api/client'
import { useGroupStore } from '../stores/group'
import NoGroupSelected from '../components/NoGroupSelected.vue'

const groupStore = useGroupStore()
const message = useMessage()
const verifyCode = ref('')
const redemptions = ref<any[]>([])
let redemptionsRequest = 0

async function loadRedemptions() {
  const request = ++redemptionsRequest
  const groupId = groupStore.currentGroupId
  redemptions.value = []
  if (!groupId) return
  try {
    const res = await apiFetch(`/api/groups/${groupId}/mall/redemptions`)
    if (request === redemptionsRequest && groupStore.currentGroupId === groupId) redemptions.value = res.redemptions || []
  } catch (e: any) {
    if (request === redemptionsRequest && groupStore.currentGroupId === groupId) message.error(e.message || '加载兑换记录失败')
  }
}

watch(() => groupStore.currentGroupId, () => { verifyCode.value = ''; void loadRedemptions() }, { flush: 'sync' })
onMounted(loadRedemptions)

async function redeemByCode(code?: string) {
  const c = (code || verifyCode.value).trim()
  const groupId = groupStore.currentGroupId
  if (!c || !groupId) return
  try {
    await apiFetch('/api/mall/redeem-code', {
      method: 'POST',
      body: JSON.stringify({ code: c, group_id: groupId }),
    })
    if (groupStore.currentGroupId !== groupId) return
    message.success(`核销码 ${c} 核销成功！`)
    verifyCode.value = ''
    await loadRedemptions()
  } catch (e: any) {
    if (groupStore.currentGroupId === groupId) message.error(e.message)
  }
}
</script>

<template>
  <div class="space-y-4">
    <h1 class="text-2xl font-bold text-slate-900">🔑 兑换订单与核销中心</h1>
    <NoGroupSelected v-if="!groupStore.currentGroup" />

    <template v-else>
      <NCard title="⚡ 快捷核销台" size="small" class="rounded-xl shadow-sm max-w-xl">
        <div class="flex gap-2">
          <NInput v-model:value="verifyCode" placeholder="输入群友提供的核销码（如 EW-8F3K9A2B）" @keyup.enter="redeemByCode()" />
          <NButton type="primary" @click="redeemByCode()">立即核销</NButton>
        </div>
      </NCard>

      <NCard title="📋 群内商城兑换订单明细" class="rounded-xl shadow-sm">
        <NEmpty v-if="redemptions.length === 0" description="暂无兑换订单记录" />
        <NTable v-else size="small" :bordered="false">
          <thead>
            <tr>
              <th>核销码 / 卡密</th>
              <th>兑换商品</th>
              <th>兑换成员</th>
              <th>消耗积分</th>
              <th>状态</th>
              <th>核销人</th>
              <th>操作</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="r in redemptions" :key="r.id">
              <td class="font-mono font-bold">{{ r.redeem_code }}</td>
              <td>{{ r.item_title }}</td>
              <td>{{ r.display_name }} ({{ r.tg_user_id }})</td>
              <td>{{ r.cost_points }}</td>
              <td>
                <NTag :type="r.status === 'used' ? 'success' : 'warning'" size="small">
                  {{ r.status === 'used' ? '已完成/已核销' : '待核销' }}
                </NTag>
              </td>
              <td>{{ r.used_by || '-' }}</td>
              <td>
                <NButton v-if="r.status === 'pending'" size="tiny" type="primary" @click="redeemByCode(r.redeem_code)">
                  一键核销
                </NButton>
              </td>
            </tr>
          </tbody>
        </NTable>
      </NCard>
    </template>
  </div>
</template>
