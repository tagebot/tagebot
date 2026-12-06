<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { NCard, NButton, NModal, NForm, NFormItem, NInput, NSelect, NTag, NTable, NAlert, useMessage } from 'naive-ui'
import { apiFetch } from '../api/client'
import { useAuthStore } from '../stores/auth'

const auth = useAuthStore()
const message = useMessage()
const users = ref<any[]>([])
const showCreate = ref(false)
const newUser = ref({ username: '', password: '', role: 'tenant_admin' })

async function loadUsers() {
  if (!auth.isSuperAdmin) return
  const res = await apiFetch('/api/users')
  users.value = res.users || []
}

onMounted(loadUsers)

async function createUser() {
  try {
    await apiFetch('/api/users', { method: 'POST', body: JSON.stringify(newUser.value) })
    message.success('管理员账号已创建')
    showCreate.value = false
    newUser.value = { username: '', password: '', role: 'tenant_admin' }
    await loadUsers()
  } catch (e: any) {
    message.error(e.message)
  }
}

async function deleteUser(id: string) {
  try {
    await apiFetch(`/api/users/${id}`, { method: 'DELETE' })
    message.success('账号已删除')
    await loadUsers()
  } catch (e: any) {
    message.error(e.message)
  }
}
</script>

<template>
  <div class="space-y-4">
    <div class="flex items-center justify-between">
      <h1 class="text-2xl font-bold text-slate-900">👥 多用户 RBAC 权限管理（超级管理员）</h1>
      <NButton v-if="auth.isSuperAdmin" type="primary" @click="showCreate = true">+ 新增后台账号</NButton>
    </div>

    <NAlert v-if="!auth.isSuperAdmin" type="error">仅超级管理员可管理平台多用户权限。</NAlert>
    <NCard v-else class="rounded-xl shadow-sm">
      <NTable size="small" :bordered="false">
        <thead>
          <tr>
            <th>用户名</th>
            <th>角色权限</th>
            <th>2FA 保护</th>
            <th>状态</th>
            <th>操作</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="u in users" :key="u.id">
            <td class="font-bold">{{ u.username }}</td>
            <td>
              <NTag size="small" :type="u.role === 'super_admin' ? 'warning' : 'info'">
                {{ u.role === 'super_admin' ? '超级管理员 (全局)' : u.role === 'tenant_admin' ? '机器人管理员 (自有Bot)' : '群协管员' }}
              </NTag>
            </td>
            <td>{{ u.totp_enabled ? '✅ 已绑定' : '-' }}</td>
            <td><NTag size="small" :type="u.is_active ? 'success' : 'error'">{{ u.is_active ? '启用' : '禁用' }}</NTag></td>
            <td>
              <NButton v-if="u.id !== auth.user?.id" size="tiny" type="error" quaternary @click="deleteUser(u.id)">
                删除
              </NButton>
            </td>
          </tr>
        </tbody>
      </NTable>
    </NCard>

    <NModal v-model:show="showCreate" preset="card" title="创建后台管理账号" class="max-w-md">
      <NForm>
        <NFormItem label="登录用户名">
          <NInput v-model:value="newUser.username" placeholder="至少 3 位字符" />
        </NFormItem>
        <NFormItem label="初始密码">
          <NInput v-model:value="newUser.password" type="password" show-password-on="click" placeholder="至少 6 位字符" />
        </NFormItem>
        <NFormItem label="分配角色">
          <NSelect
            v-model:value="newUser.role"
            :options="[
              { label: '机器人管理员 (tenant_admin — 仅管理本人机器人)', value: 'tenant_admin' },
              { label: '群协管员 (group_mod)', value: 'group_mod' },
              { label: '超级管理员 (super_admin — 全局权限)', value: 'super_admin' },
            ]"
          />
        </NFormItem>
        <NButton type="primary" block @click="createUser">确认创建</NButton>
      </NForm>
    </NModal>
  </div>
</template>
