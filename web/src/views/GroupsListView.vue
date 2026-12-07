<script setup lang="ts">
import { onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { NCard, NTable, NTag, NButton, NSpace, NEmpty, NModal, NInput, NFormItem, NPopconfirm, useMessage } from 'naive-ui'
import { apiFetch } from '../api/client'
import { useGroupStore } from '../stores/group'

const groupStore = useGroupStore()
const router = useRouter()
const message = useMessage()
const channel = ref({ show: false, id: '', title: '', description: '', role: '', canEdit: false, loading: false })
let channelRequest = 0
watch(() => groupStore.currentGroupId, () => { channelRequest++; channel.value.show = false }, { flush: 'sync' })

onMounted(() => {
  groupStore.loadGroups()
})

async function switchAndGo(gid: string, path: string) {
  await groupStore.selectGroup(gid)
  message.success('已切换当前管理群组')
  router.push(path)
}

async function openChannel(g: any) {
  const request = ++channelRequest
  channel.value = { show: true, id: g.id, title: g.title, description: '', role: '', canEdit: false, loading: true }
  try {
    const data = await apiFetch(`/api/groups/${g.id}/channel`)
    if (request !== channelRequest) return
    channel.value.title = data.channel?.title || g.title
    channel.value.description = data.channel?.description || ''
    channel.value.role = data.bot_role
    channel.value.canEdit = data.can_edit
  } catch (e: any) { if (request === channelRequest) message.error(`读取频道失败：${e.message}`) }
  finally { if (request === channelRequest) channel.value.loading = false }
}

async function saveChannelField(field: 'title' | 'description') {
  if (channel.value.loading) return
  const request = channelRequest
  const id = channel.value.id
  channel.value.loading = true
  try {
    await apiFetch(`/api/groups/${id}/channel/${field}`, {
      method: 'PUT', body: JSON.stringify({ text: channel.value[field] }),
    })
    if (request !== channelRequest) return
    message.success(field === 'title' ? '频道名称已更新' : '频道简介已更新')
    await groupStore.loadGroups()
  } catch (e: any) { if (request === channelRequest) message.error(e.message) }
  finally { if (request === channelRequest) channel.value.loading = false }
}

async function removeGroup(g: any) {
  try {
    await apiFetch(`/api/groups/${g.id}`, { method: 'DELETE' })
    await groupStore.loadGroups()
    message.success('记录已从后台移除，历史数据已保留')
  } catch (e: any) { message.error(e.message) }
}
</script>

<template>
  <div class="space-y-4">
    <div class="flex items-center justify-between">
      <h1 class="text-2xl font-bold text-slate-900">🏘️ 纳管群组与频道</h1>
      <NButton size="small" type="primary" secondary @click="groupStore.loadGroups()">刷新群组</NButton>
    </div>

    <NCard class="rounded-xl shadow-sm">
      <p class="mb-3 text-xs text-slate-500">同一 Telegram 群可由多个 Bot 分别管理；每个 Bot 的设置、积分和活动独立，多个 Bot 可能分别回复和处理相同消息。</p>
      <NEmpty v-if="groupStore.groups.length === 0" description="暂无已纳管群组，请将机器人拉入 Telegram 群组并发送一条消息" />
      <NTable v-else size="small" :bordered="false">
        <thead>
          <tr>
            <th>名称</th>
            <th>Telegram Chat ID</th>
            <th>所属机器人</th>
            <th>群类型</th>
            <th>机器人状态</th>
            <th>入群验证</th>
            <th>每日签到</th>
            <th>当前选中</th>
            <th>快捷配置入口</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="g in groupStore.groups" :key="g.id">
            <td class="font-bold text-slate-800">{{ g.title }}</td>
            <td class="font-mono text-xs">{{ g.tg_chat_id }}</td>
            <td>{{ g.bot_username ? '@' + g.bot_username : (g.bot_name || '未知 Bot') }}</td>
            <td>
              <NTag size="small" type="info">{{ g.chat_type }}</NTag>
              <NTag v-if="g.is_forum" size="small" type="warning" class="ml-1">话题群</NTag>
            </td>
            <td><NTag :type="g.is_active ? 'success' : 'warning'" size="small">{{ g.is_active ? '已加入' : '已退出或待同步' }}</NTag></td>
            <td>
              <NTag v-if="g.chat_type !== 'channel'" :type="g.settings?.verify_enabled ? 'success' : 'default'" size="small">
                {{ g.settings?.verify_enabled ? '已开启' : '关闭' }}
              </NTag>
              <span v-else>—</span>
            </td>
            <td>
              <NTag v-if="g.chat_type !== 'channel'" :type="g.settings?.checkin_enabled ? 'success' : 'default'" size="small">
                {{ g.settings?.checkin_enabled ? '已开启' : '关闭' }}
              </NTag>
              <span v-else>—</span>
            </td>
            <td>
              <span v-if="g.chat_type === 'channel'">—</span>
              <NTag v-else-if="groupStore.currentGroupId === g.id" type="success" size="small">✅ 当前管理中</NTag>
              <NButton v-else size="tiny" @click="groupStore.selectGroup(g.id)">切换至此群</NButton>
            </td>
            <td>
              <NSpace v-if="g.chat_type !== 'channel'" size="small">
                <NButton size="tiny" type="primary" secondary @click="switchAndGo(g.id, '/onboarding/verify')">入群风控</NButton>
                <NButton size="tiny" type="info" secondary @click="switchAndGo(g.id, '/engagement/checkin')">签到配置</NButton>
                <NButton size="tiny" secondary @click="switchAndGo(g.id, '/members/list')">群成员</NButton>
                <NPopconfirm v-if="!g.is_active" @positive-click="removeGroup(g)">
                  <template #trigger><NButton size="tiny" type="error" quaternary>移除失效记录</NButton></template>
                  从后台移除此已退出群组的记录？历史数据会保留；机器人重新加入后，可按 ID 重新同步。
                </NPopconfirm>
              </NSpace>
              <NSpace v-else size="small">
                <NButton size="tiny" type="primary" secondary @click="openChannel(g)">管理频道</NButton>
                <NPopconfirm @positive-click="removeGroup(g)">
                  <template #trigger><NButton size="tiny" type="error" quaternary>移除</NButton></template>
                  从后台移除该频道？历史数据会保留，Telegram 频道不会被删除；可在机器人管理中按 ID 重新同步。
                </NPopconfirm>
              </NSpace>
            </td>
          </tr>
        </tbody>
      </NTable>
    </NCard>
    <NModal v-model:show="channel.show" preset="card" title="管理频道" class="max-w-lg">
      <p class="mb-4 text-sm text-slate-500">机器人当前角色：{{ channel.role || '未获取' }}。修改名称或简介需要频道管理员的修改信息权限。</p>
      <NFormItem label="频道名称"><NInput v-model:value="channel.title" :disabled="!channel.canEdit || channel.loading" maxlength="128" /></NFormItem>
      <NButton class="mb-4" :loading="channel.loading" :disabled="!channel.canEdit" @click="saveChannelField('title')">保存名称</NButton>
      <NFormItem label="频道简介"><NInput v-model:value="channel.description" type="textarea" :disabled="!channel.canEdit || channel.loading" maxlength="255" show-count /></NFormItem>
      <NButton :loading="channel.loading" :disabled="!channel.canEdit" @click="saveChannelField('description')">保存简介</NButton>
    </NModal>
  </div>
</template>
