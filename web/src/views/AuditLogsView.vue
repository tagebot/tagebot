<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { NCard, NTable, NTag, NButton, NEmpty, NAlert, useMessage } from 'naive-ui'
import { apiFetch } from '../api/client'
import { useAuthStore } from '../stores/auth'

const auth = useAuthStore()
const message = useMessage()
const logs = ref<any[]>([])

async function loadLogs() {
  if (!auth.isSuperAdmin) return
  try {
    const res = await apiFetch('/api/audit-logs')
    logs.value = res.logs || []
  } catch (e: any) {
    message.error(e.message)
  }
}

onMounted(loadLogs)
</script>

<template>
  <div class="space-y-4">
    <div class="flex items-center justify-between">
      <h1 class="text-2xl font-bold text-slate-900">📋 平台操作审计日志（超级管理员）</h1>
      <NButton size="small" secondary @click="loadLogs">刷新日志</NButton>
    </div>

    <NAlert v-if="!auth.isSuperAdmin" type="error">仅超级管理员可查看全站审计日志。</NAlert>
    <NCard v-else class="rounded-xl shadow-sm">
      <NEmpty v-if="logs.length === 0" description="暂无审计日志" />
      <NTable v-else size="small" :bordered="false">
        <thead>
          <tr>
            <th>操作账号</th>
            <th>操作类型</th>
            <th>目标对象</th>
            <th>详细说明</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="l in logs" :key="l.id">
            <td class="font-semibold">{{ l.username }}</td>
            <td><NTag size="small" type="info">{{ l.action }}</NTag></td>
            <td class="font-mono text-xs">{{ l.target_type }}:{{ l.target_id }}</td>
            <td class="text-xs text-slate-600">{{ l.detail }}</td>
          </tr>
        </tbody>
      </NTable>
    </NCard>
  </div>
</template>
