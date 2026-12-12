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
const grantModal = ref({ show: false, userId: '', username: '', selected: [] as string[], original: [] as string[] })
const groups = ref<any[]>([])
const bots = ref<any[]>([])
const savingGrants = ref(false)
const accessRequests = ref<any[]>([])
const reviewingRequest = ref('')

async function loadUsers() {
  if (!auth.isSuperAdmin) return
  const [res, requestResult, groupResult] = await Promise.all([
    apiFetch('/api/users'),
    apiFetch('/api/users/telegram-group-requests'),
    apiFetch('/api/groups'),
  ])
  users.value = res.users || []
  accessRequests.value = requestResult.requests || []
  groups.value = groupResult.groups || []
}

onMounted(() => loadUsers().catch((e: any) => message.error(e.message || '加载用户权限失败')))

async function reviewTelegramAccess(request: any, approved: boolean) {
  const key = `${request.group_id}:${request.telegram_id}`
  reviewingRequest.value = key
  try {
    await apiFetch(`/api/users/telegram-group-requests/${encodeURIComponent(request.group_id)}/${request.telegram_id}`, {
      method: 'PUT', body: JSON.stringify({ approved }),
    })
    message.success(approved ? '已批准该群的管理访问' : '已拒绝该群的访问申请')
    await loadUsers()
  } catch (e: any) {
    message.error(e.message || '处理申请失败')
  } finally { reviewingRequest.value = '' }
}

function groupTitle(groupId: string) {
  const group = groups.value.find(item => item.id === groupId)
  return group ? `${group.title || group.tg_chat_id} (${group.tg_chat_id})` : `群组 ${groupId}`
}

function requestDate(timestamp: number) {
  return new Date(timestamp * 1000).toLocaleString()
}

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

async function openGrants(user: any) {
  try {
    const [groupResult, grantResult, botResult] = await Promise.all([apiFetch('/api/groups'), apiFetch(`/api/users/${user.id}/group-grants`), apiFetch('/api/bots')])
    groups.value = groupResult.groups || []
    bots.value = botResult.bots || []
    const existing: string[] = (grantResult.grants || []).map((g: any) => g.group_id)
    grantModal.value = { show: true, userId: user.id, username: user.username, selected: [...existing], original: [...existing] }
  } catch (e: any) { message.error(e.message || '获取群授权失败') }
}

async function saveGrants() {
  if (savingGrants.value) return
  savingGrants.value = true
  const { userId, selected, original } = grantModal.value
  try {
    for (const id of original.filter(id => !selected.includes(id))) {
      await apiFetch(`/api/users/${userId}/group-grants/${id}`, { method: 'DELETE' })
    }
    for (const id of selected.filter(id => !original.includes(id))) {
      await apiFetch(`/api/users/${userId}/group-grants/${id}`, { method: 'PUT' })
    }
    message.success('群授权已保存')
    grantModal.value.show = false
  } catch (e: any) {
    message.error(`授权保存未完全成功：${e.message || '请重试'}；请重新打开以查看已保存的结果`)
    grantModal.value.show = false
  } finally { savingGrants.value = false }
}

function selectPreviouslyOwnedGroups() {
  const ownedBotIds = new Set(bots.value.filter(bot => bot.owner_user_id === grantModal.value.userId).map(bot => bot.id))
  const legacyGroups = groups.value.filter(group => ownedBotIds.has(group.bot_id)).map(group => group.id)
  grantModal.value.selected = [...new Set([...grantModal.value.selected, ...legacyGroups])]
  message.warning(`已选中该账号原有机器人关联的 ${legacyGroups.length} 个群，请核对后保存`)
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
      <div class="mb-3 flex items-center justify-between">
        <div>
          <h2 class="text-lg font-bold">Telegram 群组访问申请</h2>
          <p class="text-xs text-slate-500">批准后只授予申请中指定的群组，不会扩展到该用户管理的其他群。</p>
        </div>
        <NButton size="small" @click="loadUsers">刷新</NButton>
      </div>
      <NAlert v-if="accessRequests.length === 0" type="success" class="mb-4">当前没有待审批申请。</NAlert>
      <NTable v-else size="small" :bordered="false" class="mb-5">
        <thead>
          <tr><th>申请人</th><th>Telegram ID</th><th>申请群组</th><th>申请时间</th><th>操作</th></tr>
        </thead>
        <tbody>
          <tr v-for="request in accessRequests" :key="`${request.group_id}:${request.telegram_id}`">
            <td class="font-medium">{{ request.display_name || 'Telegram 用户' }} <span v-if="request.telegram_username" class="text-slate-500">@{{ request.telegram_username }}</span></td>
            <td class="font-mono">{{ request.telegram_id }}</td>
            <td>{{ groupTitle(request.group_id) }}</td>
            <td>{{ requestDate(request.requested_at) }}</td>
            <td class="space-x-2">
              <NButton size="tiny" type="primary" :loading="reviewingRequest === `${request.group_id}:${request.telegram_id}`" @click="reviewTelegramAccess(request, true)">批准</NButton>
              <NButton size="tiny" type="error" quaternary :loading="reviewingRequest === `${request.group_id}:${request.telegram_id}`" @click="reviewTelegramAccess(request, false)">拒绝</NButton>
            </td>
          </tr>
        </tbody>
      </NTable>

      <h2 class="mb-3 text-lg font-bold">后台账号与群组授权</h2>
      <NTable size="small" :bordered="false">
        <thead>
          <tr>
            <th>用户名</th>
            <th>Telegram ID</th>
            <th>角色权限</th>
            <th>2FA 保护</th>
            <th>状态</th>
            <th>操作</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="u in users" :key="u.id">
            <td class="font-bold">{{ u.username }}</td>
            <td class="font-mono text-xs">{{ u.telegram_id || '-' }}</td>
            <td>
              <NTag size="small" :type="u.role === 'super_admin' ? 'warning' : 'info'">
                {{ u.role === 'super_admin' ? '超级管理员 (全局)' : '群管理员 (按群授权)' }}
              </NTag>
            </td>
            <td>{{ u.totp_enabled ? '✅ 已绑定' : '-' }}</td>
            <td><NTag size="small" :type="u.is_active ? 'success' : 'error'">{{ u.is_active ? '启用' : '禁用' }}</NTag></td>
            <td>
              <NButton v-if="u.role !== 'super_admin'" size="tiny" @click="openGrants(u)">管理群授权</NButton>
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
              { label: '群管理员 (tenant_admin — 按群授权)', value: 'tenant_admin' },
              { label: '群管理员 (group_mod — 按群授权)', value: 'group_mod' },
              { label: '超级管理员 (super_admin — 全局权限)', value: 'super_admin' },
            ]"
          />
        </NFormItem>
        <NButton type="primary" block @click="createUser">确认创建</NButton>
      </NForm>
    </NModal>
    <NModal v-model:show="grantModal.show" preset="card" :title="`管理 ${grantModal.username} 的群授权`" class="max-w-lg">
      <p class="mb-3 text-sm text-slate-600">授权后可管理所选群的设置、成员、积分与活动；机器人配置仍由超级管理员管理。授权的变更会立即生效。</p>
      <p class="mb-3 text-xs text-slate-500">旧版 Bot 创建者不会自动获得群授权。可先选中原有群，核对后保存。</p>
      <NButton class="mb-3" size="small" @click="selectPreviouslyOwnedGroups">选中账号原有机器人关联的群</NButton>
      <NSelect v-model:value="grantModal.selected" multiple filterable :options="groups.map(g => ({ label: `${g.title} (${g.tg_chat_id}) · ${bots.find(b => b.id === g.bot_id)?.name || '未知机器人'}`, value: g.id }))" placeholder="选择可管理的群组或频道" />
      <NButton class="mt-4" type="primary" block :loading="savingGrants" @click="saveGrants">保存群授权</NButton>
    </NModal>
  </div>
</template>
