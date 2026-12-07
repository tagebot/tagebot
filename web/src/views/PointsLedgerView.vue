<script setup lang="ts">
import { ref, onMounted, watch } from 'vue'
import { NCard, NInput, NButton, NTable, NTag, NSpace, NEmpty, useMessage } from 'naive-ui'
import { apiFetch } from '../api/client'
import { useGroupStore } from '../stores/group'
import NoGroupSelected from '../components/NoGroupSelected.vue'

const groupStore = useGroupStore()
const message = useMessage()
const filterUid = ref('')
const ledger = ref<any[]>([])
let ledgerRequest = 0

async function loadLedger() {
  const request = ++ledgerRequest
  const groupId = groupStore.currentGroupId
  ledger.value = []
  if (!groupId) return
  try {
    const q = filterUid.value.trim() ? `?tg_user_id=${encodeURIComponent(filterUid.value.trim())}&limit=300` : '?limit=300'
    const res = await apiFetch(`/api/groups/${groupId}/ledger${q}`)
    if (request !== ledgerRequest || groupStore.currentGroupId !== groupId) return
    ledger.value = res.ledger || []
  } catch (e: any) {
    if (request !== ledgerRequest || groupStore.currentGroupId !== groupId) return
    message.error(e.message)
  }
}

function exportCsv() {
  const header = 'TGUserID,Username,FirstName,LastName,Delta,BalanceAfter,Source,Remark,CreatedAt\n'
  // Telegram names and remarks are untrusted; prevent spreadsheet formulas.
  const csvText = (value: unknown) => {
    let text = String(value ?? '')
    if (/^[\s\u0000-\u001f]*[=+\-@]/.test(text)) text = "'" + text
    return `"${text.replace(/"/g, '""')}"`
  }
  const rows = ledger.value
    .map((l) => [l.tg_user_id, csvText(l.username), csvText(l.first_name), csvText(l.last_name), l.delta, l.balance_after, csvText(l.source), csvText(l.remark), l.created_at].join(','))
    .join('\n')
  const blob = new Blob([header + rows], { type: 'text/csv;charset=utf-8;' })
  const url = URL.createObjectURL(blob)
  const a = document.createElement('a')
  a.href = url
  a.download = `points_ledger_${groupStore.currentGroupId}.csv`
  a.click()
  URL.revokeObjectURL(url)
}

watch(() => groupStore.currentGroupId, () => { filterUid.value = ''; void loadLedger() }, { flush: 'sync' })
onMounted(loadLedger)
</script>

<template>
  <div class="space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <h1 class="text-2xl font-bold text-slate-900">📜 积分流水账本</h1>
      <NSpace>
        <NInput v-model:value="filterUid" placeholder="按 Telegram ID 筛选" class="w-48" @keyup.enter="loadLedger" />
        <NButton type="primary" @click="loadLedger">筛选查询</NButton>
        <NButton secondary :disabled="ledger.length === 0" @click="exportCsv">导出 CSV</NButton>
      </NSpace>
    </div>

    <NoGroupSelected v-if="!groupStore.currentGroup" />

    <NCard v-else class="rounded-xl shadow-sm">
      <p class="mb-3 text-xs text-slate-500">用户名称和用户名显示当前群成员资料，无法获取时显示“—”。</p>
      <NEmpty v-if="ledger.length === 0" description="暂无积分变动记录" />
      <NTable v-else size="small" :bordered="false">
        <thead>
          <tr>
            <th>Telegram ID</th>
            <th>用户名称</th>
            <th>用户名</th>
            <th>变动值</th>
            <th>变动后余额</th>
            <th>业务来源</th>
            <th>详情备注</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="l in ledger" :key="l.id">
            <td class="font-mono text-xs">{{ l.tg_user_id }}</td>
            <td>{{ [l.first_name, l.last_name].filter(Boolean).join(' ') || '—' }}</td>
            <td>{{ l.username ? '@' + l.username : '—' }}</td>
            <td :class="l.delta >= 0 ? 'text-emerald-600 font-bold' : 'text-rose-600 font-bold'">
              {{ l.delta >= 0 ? '+' + l.delta : l.delta }}
            </td>
            <td class="font-semibold">{{ l.balance_after }}</td>
            <td><NTag size="small" type="info">{{ l.source }}</NTag></td>
            <td class="text-xs text-slate-600">{{ l.remark }}</td>
          </tr>
        </tbody>
      </NTable>
    </NCard>
  </div>
</template>
