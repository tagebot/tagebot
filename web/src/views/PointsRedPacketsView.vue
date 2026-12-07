<script setup lang="ts">
import { ref, onMounted, watch } from 'vue'
import { NCard, NTable, NTag, NButton, NAlert, NEmpty, useMessage } from 'naive-ui'
import { apiFetch } from '../api/client'
import { useGroupStore } from '../stores/group'
import NoGroupSelected from '../components/NoGroupSelected.vue'

const groupStore = useGroupStore()
const message = useMessage()
const packets = ref<any[]>([])
let packetsRequest = 0

async function loadPackets() {
  const request = ++packetsRequest
  const groupId = groupStore.currentGroupId
  packets.value = []
  if (!groupId) return
  try {
    const res = await apiFetch(`/api/groups/${groupId}/red-packets`)
    if (request === packetsRequest && groupStore.currentGroupId === groupId) packets.value = res.red_packets || []
  } catch (e: any) {
    if (request === packetsRequest && groupStore.currentGroupId === groupId) message.error(e.message)
  }
}

watch(() => groupStore.currentGroupId, loadPackets, { flush: 'sync' })
onMounted(loadPackets)
</script>

<template>
  <div class="space-y-4">
    <div class="flex items-center justify-between">
      <h1 class="text-2xl font-bold text-slate-900">🧧 群内积分红包管理</h1>
      <NButton size="small" secondary @click="loadPackets">刷新记录</NButton>
    </div>

    <NoGroupSelected v-if="!groupStore.currentGroup" />

    <template v-else>
      <NAlert type="success" :show-icon="false">
        💡 <b>群内发红包指令</b>：<code>/hb 100 5</code>（拼手气） · <code>/hb 100 5 equal</code>（等额红包） · <code>/hb 100 5 大吉大利</code>（口令红包）。发起即原子扣分，24 小时未领完自动退回余款。
      </NAlert>

      <NCard class="rounded-xl shadow-sm">
        <NEmpty v-if="packets.length === 0" description="当前群组暂无积分红包记录" />
        <NTable v-else size="small" :bordered="false">
          <thead>
            <tr>
              <th>发起人</th>
              <th>红包类型</th>
              <th>总积分 / 剩余积分</th>
              <th>总份数 / 剩余份数</th>
              <th>口令</th>
              <th>状态</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="p in packets" :key="p.id">
              <td>{{ p.creator_name }} ({{ p.creator_tg_id }})</td>
              <td><NTag size="small" type="info">{{ p.packet_type }}</NTag></td>
              <td class="font-bold text-indigo-600">{{ p.total_points }} / {{ p.remaining_points }}</td>
              <td>{{ p.total_count }} / {{ p.remaining_count }}</td>
              <td>{{ p.password || '-' }}</td>
              <td>
                <NTag :type="p.status === 'active' ? 'success' : p.status === 'finished' ? 'info' : 'default'" size="small">
                  {{ p.status === 'active' ? '抢夺中' : p.status === 'finished' ? '已领完' : '已过期退回' }}
                </NTag>
              </td>
            </tr>
          </tbody>
        </NTable>
      </NCard>
    </template>
  </div>
</template>
