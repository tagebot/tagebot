<script setup lang="ts">
import { ref, onMounted } from 'vue'
import {
  NCard, NButton, NModal, NForm, NFormItem, NInput, NSelect, NSwitch,
  NTag, NSpace, NEmpty, NAlert, useMessage
} from 'naive-ui'
import { apiFetch } from '../api/client'
import { useGroupStore } from '../stores/group'
import { useAuthStore } from '../stores/auth'

const message = useMessage()
const groupStore = useGroupStore()
const auth = useAuthStore()
const bots = ref<any[]>([])
const showCreate = ref(false)
const saving = ref(false)
const createWarning = ref('')
const form = ref({
  name: '',
  token: '',
  mode: 'polling',
  skip_verify: false,
  public_base_url: window.location.protocol === 'https:' ? window.location.origin : '',
})
const webhookModal = ref<{ show: boolean; botId: string; url: string }>({
  show: false,
  botId: '',
  url: window.location.origin,
})
const groupSync = ref({ show: false, botId: '', chatId: '' })
const copyModal = ref({ show: false, sourceBotId: '', targetBotId: '' })
const copySourceGroups = ref<any[]>([])
const copyTargetGroups = ref<any[]>([])
const copyMappings = ref<Array<{ source_group_id: string; target_group_id: string }>>([])
const copyLoading = ref(false)
const copySaving = ref(false)
const webhookSaving = ref(false)
const webhookError = ref('')
const editing = ref(false)
const editForm = ref({ botId: '', name: '', token: '', mode: 'polling', originalName: '', originalMode: 'polling', webhookUrl: '' })
const editSaving = ref(false)
const editError = ref('')
const statusModal = ref(false)
const statusLoading = ref(false)
const statusError = ref('')
const receptionStatus = ref<any>(null)

function openWebhook(bot: any) {
  // Browser globals are available in setup, not as implicit template bindings.
  let url = window.location.protocol === 'https:' ? window.location.origin : ''
  if (bot.webhook_url) {
    url = bot.webhook_url.replace(/\/api\/webhook\/[^/]+\/?$/, '')
  }
  webhookError.value = ''
  webhookModal.value = { show: true, botId: bot.id, url }
}

function openEdit(bot: any) {
  editForm.value = { botId: bot.id, name: bot.name, token: '', mode: bot.mode,
    originalName: bot.name, originalMode: bot.mode, webhookUrl: bot.webhook_url || '' }
  editError.value = ''
  editing.value = true
}

async function saveEdit() {
  const f = editForm.value
  editError.value = ''
  if (!f.name.trim()) {
    editError.value = '请输入机器人备注名称'
    return
  }
  if (f.mode === 'webhook' && f.originalMode !== 'webhook' && !f.webhookUrl) {
    editError.value = '请先使用“设置 Webhook”注册公网 HTTPS 地址，再切换到 Webhook 模式。'
    return
  }
  const changes: Record<string, string> = {}
  if (f.name.trim() !== f.originalName) changes.name = f.name.trim()
  if (f.token.trim()) changes.token = f.token.trim()
  if (f.mode !== f.originalMode) changes.mode = f.mode
  if (Object.keys(changes).length === 0) {
    editing.value = false
    return
  }
  editSaving.value = true
  try {
    await apiFetch(`/api/bots/${f.botId}`, { method: 'PUT', body: JSON.stringify(changes) })
    message.success('机器人配置已保存')
    editing.value = false
    await loadBots()
  } catch (e: any) {
    editError.value = e.message || '保存失败'
  } finally {
    editSaving.value = false
  }
}

async function checkReception(botId: string) {
  statusModal.value = true
  statusLoading.value = true
  statusError.value = ''
  receptionStatus.value = null
  try {
    receptionStatus.value = await apiFetch(`/api/bots/${botId}/reception-status`)
  } catch (e: any) {
    statusError.value = e.message || '无法获取接收状态'
  } finally {
    statusLoading.value = false
  }
}

async function loadBots() {
  try {
    const res = await apiFetch('/api/bots')
    bots.value = res.bots || []
  } catch (e: any) {
    message.error(e.message)
  }
}

onMounted(loadBots)

async function createBot() {
  saving.value = true
  try {
    const result = await apiFetch('/api/bots', {
      method: 'POST',
      body: JSON.stringify(form.value),
    })
    if (form.value.mode === 'webhook' && result.webhook_setup !== 'registered') {
      createWarning.value = '机器人已添加，但 Webhook 自动注册未能确认。请检查接收状态，并在该机器人卡片点击“设置 Webhook”重试；确认前可能无法接收入群事件。'
      message.warning(createWarning.value)
    } else {
      createWarning.value = ''
      message.success('机器人添加成功')
    }
    showCreate.value = false
    form.value = { name: '', token: '', mode: 'polling', skip_verify: false,
      public_base_url: window.location.protocol === 'https:' ? window.location.origin : '' }
    await loadBots()
  } catch (e: any) {
    message.error(e.message)
  } finally {
    saving.value = false
  }
}

async function toggleActive(bot: any) {
  try {
    await apiFetch(`/api/bots/${bot.id}`, {
      method: 'PUT',
      body: JSON.stringify({ is_active: !bot.is_active }),
    })
    message.success(bot.is_active ? '已停用' : '已启用')
    await loadBots()
  } catch (e: any) {
    message.error(e.message)
  }
}

async function syncCommands(botId: string) {
  try {
    const result = await apiFetch(`/api/bots/${botId}/sync-commands`, { method: 'POST' })
    if (result.failures?.length) message.warning(`已同步 ${result.groups_synced || 0} 个群，${result.failures.length} 个群失败；可在群内指令设置中重试`)
    else message.success(`命令菜单已同步至 Telegram（${result.groups_synced || 0} 个群）`)
  } catch (e: any) {
    message.error(e.message)
  }
}

async function syncProfile(botId: string) {
  try {
    await apiFetch(`/api/bots/${botId}/sync-profile`, { method: 'POST' })
    message.success('机器人身份已同步')
    await loadBots()
  } catch (e: any) {
    message.error(e.message || '机器人身份同步失败')
  }
}

async function syncGroup() {
  const chatId = groupSync.value.chatId.trim()
  if (!/^-\d+$/.test(chatId)) {
    message.error('请输入负数形式的群组数字 ID')
    return
  }
  try {
    const res = await apiFetch(`/api/bots/${groupSync.value.botId}/sync-group`, {
      method: 'POST',
      body: JSON.stringify({ chat_id: chatId }),
    })
    message.success(`群组已同步：${res.group.title}`)
    groupSync.value.show = false
    try { await groupStore.loadGroups() } catch { message.warning('群组已同步，但列表刷新失败，请手动刷新') }
  } catch (e: any) {
    message.error(e.message)
  }
}

async function loadCopyGroups() {
  if (!copyModal.value.sourceBotId || !copyModal.value.targetBotId) return
  copyLoading.value = true
  try {
    const [source, target] = await Promise.all([
      apiFetch(`/api/groups?bot_id=${encodeURIComponent(copyModal.value.sourceBotId)}`),
      apiFetch(`/api/groups?bot_id=${encodeURIComponent(copyModal.value.targetBotId)}`),
    ])
    copySourceGroups.value = (source.groups || []).filter((g: any) => ['group', 'supergroup'].includes(g.chat_type))
    copyTargetGroups.value = (target.groups || []).filter((g: any) => g.is_active && ['group', 'supergroup'].includes(g.chat_type))
  } catch (e: any) {
    message.error(e.message || '加载机器人群组失败')
  } finally {
    copyLoading.value = false
  }
}

function openCopy(bot: any) {
  const sourceBot = bots.value.find(candidate => candidate.id !== bot.id) || bot
  copyModal.value = { show: true, sourceBotId: sourceBot.id, targetBotId: bot.id }
  copyMappings.value = []
  void loadCopyGroups()
}

function changeCopySourceBot(value: string) {
  copyModal.value.sourceBotId = value
  copyMappings.value = []
  void loadCopyGroups()
}

function changeCopyTargetBot(value: string) {
  copyModal.value.targetBotId = value
  copyMappings.value = []
  void loadCopyGroups()
}

function autoMatchCopyGroups() {
  const targetByChatId = new Map(copyTargetGroups.value.map(group => [String(group.tg_chat_id), group]))
  copyMappings.value = copySourceGroups.value.flatMap(source => {
    const target = targetByChatId.get(String(source.tg_chat_id))
    return target && target.id !== source.id ? [{ source_group_id: source.id, target_group_id: target.id }] : []
  })
  if (!copyMappings.value.length) message.warning('没有找到可自动匹配的目标群，请手动添加映射')
  else message.success(`已匹配 ${copyMappings.value.length} 个同一 Telegram 群组`)
}

function addCopyMapping() {
  copyMappings.value.push({ source_group_id: '', target_group_id: '' })
}

function removeCopyMapping(index: number) {
  copyMappings.value.splice(index, 1)
}

async function copyGroupSettings() {
  if (copySaving.value) return
  const mappings = copyMappings.value.filter(mapping => mapping.source_group_id && mapping.target_group_id)
  if (!mappings.length) {
    message.warning('请至少选择一组源群和目标群')
    return
  }
  copySaving.value = true
  try {
    const result = await apiFetch('/api/admin/group-settings-copy', {
      method: 'POST',
      body: JSON.stringify({
        source_bot_id: copyModal.value.sourceBotId,
        target_bot_id: copyModal.value.targetBotId,
        mappings,
      }),
    })
    const failures = result.failures || []
    const syncWarnings = (result.copied || []).filter((item: any) => item.command_sync_warning)
    if (failures.length) message.warning(`已复制 ${result.copied?.length || 0} 组，${failures.length} 组失败；请检查群组映射后重试`)
    else if (syncWarnings.length) message.warning(`已复制 ${result.copied.length} 组配置，部分 Telegram 指令菜单同步失败，请在群指令设置中重试`)
    else message.success(`已复制 ${result.copied?.length || 0} 组配置`)
    if (!failures.length) copyModal.value.show = false
  } catch (e: any) {
    message.error(e.message || '复制群组配置失败')
  } finally {
    copySaving.value = false
  }
}

async function registerWebhook() {
  webhookError.value = ''
  const base = webhookModal.value.url.trim()
  try {
    const parsed = new URL(base)
    if (parsed.protocol !== 'https:' || parsed.username || parsed.password || parsed.search || parsed.hash) throw new Error()
  } catch {
    webhookError.value = '请输入有效的公网 HTTPS 地址，且不要包含账号、密码、查询参数或片段。'
    return
  }
  webhookSaving.value = true
  try {
    const res = await apiFetch(`/api/bots/${webhookModal.value.botId}/webhook`, {
      method: 'POST',
      body: JSON.stringify({ public_base_url: base }),
    })
    message.success(`Webhook 已注册：${res.webhook_url}`)
    createWarning.value = ''
    webhookModal.value.show = false
    await loadBots()
  } catch (e: any) {
    webhookError.value = e.message || 'Webhook 注册失败'
  } finally {
    webhookSaving.value = false
  }
}

async function deleteBot(id: string) {
  try {
    const removedGroupIds = new Set(groupStore.groups.filter((g: any) => g.bot_id === id).map((g: any) => g.id))
    await apiFetch(`/api/bots/${id}`, { method: 'DELETE' })
    message.success('机器人已删除')
    await loadBots()
    try {
      await groupStore.loadGroups()
    } catch {
      // The deletion succeeded even if the subsequent reload fails. Never
      // leave the removed bot's groups selectable from stale local state.
      groupStore.groups = groupStore.groups.filter((g: any) => g.bot_id !== id)
      if (removedGroupIds.has(groupStore.currentGroupId) || groupStore.currentGroup?.bot_id === id) {
        groupStore.currentGroupId = ''
        groupStore.currentGroup = null
        localStorage.removeItem('tagebot_current_group_id')
      }
      message.warning('机器人已删除，但群组列表刷新失败，请刷新页面重试')
    }
  } catch (e: any) {
    message.error(e.message)
  }
}
</script>

<template>
  <div class="space-y-4">
    <NAlert v-if="createWarning" type="warning">{{ createWarning }}</NAlert>
    <div class="flex items-center justify-between">
      <h1 class="text-2xl font-bold text-slate-900">🤖 多机器人管理</h1>
      <NButton v-if="auth.isSuperAdmin" type="primary" @click="showCreate = true">+ 添加机器人</NButton>
    </div>

    <div v-if="bots.length === 0" class="bg-white rounded-xl p-12 shadow-sm">
      <NEmpty description="尚未添加任何 Telegram 机器人" />
    </div>

    <div v-else class="grid grid-cols-1 md:grid-cols-2 gap-4">
      <NCard v-for="bot in bots" :key="bot.id" class="rounded-xl shadow-sm">
        <div class="flex items-start justify-between mb-3">
          <div>
            <div class="text-lg font-bold text-slate-900">{{ bot.name }}</div>
            <div class="text-xs text-slate-500">
              {{ bot.username ? '@' + bot.username : '未同步用户名' }} · ID: {{ bot.tg_bot_id || '-' }}
            </div>
          </div>
          <NSpace>
            <NTag :type="bot.is_active ? 'success' : 'default'" size="small">
              {{ bot.is_active ? '已启用' : '已停用' }}
            </NTag>
            <NTag v-if="auth.isSuperAdmin" type="info" size="small">{{ bot.mode?.toUpperCase() }}</NTag>
          </NSpace>
        </div>

        <div v-if="auth.isSuperAdmin" class="text-xs text-slate-500 mb-4 break-all">
          Webhook：{{ bot.webhook_url || (bot.mode === 'webhook' ? '未设置，机器人无法通过 Webhook 接收更新' : '未设置（Polling 模式无需设置）') }}
        </div>

        <NSpace v-if="auth.isSuperAdmin">
          <NButton size="small" @click="openEdit(bot)">编辑配置</NButton>
          <NButton size="small" @click="toggleActive(bot)">
            {{ bot.is_active ? '停用' : '启用' }}
          </NButton>
          <NButton
            size="small"
            type="info"
            secondary
            @click="openWebhook(bot)"
          >
            设置 Webhook
          </NButton>
          <NButton size="small" secondary @click="syncCommands(bot.id)">
            同步命令菜单
          </NButton>
          <NButton size="small" secondary @click="openCopy(bot)">复制群组配置到此机器人</NButton>
          <NButton size="small" secondary @click="syncProfile(bot.id)">同步机器人身份</NButton>
          <NButton size="small" secondary @click="checkReception(bot.id)">检查接收状态</NButton>
          <NButton size="small" secondary @click="groupSync = { show: true, botId: bot.id, chatId: '' }">
            按群/频道 ID 同步
          </NButton>
          <NButton size="small" type="error" quaternary @click="deleteBot(bot.id)">
            删除
          </NButton>
        </NSpace>
      </NCard>
    </div>

    <NModal v-model:show="showCreate" preset="card" title="添加 Telegram 机器人" class="max-w-lg">
      <NForm>
        <NFormItem label="机器人备注名称">
          <NInput v-model:value="form.name" placeholder="例如：官方主群运营助手" />
        </NFormItem>
        <NFormItem label="Bot Token（AES-256-GCM 加密存储）">
          <NInput v-model:value="form.token" type="password" show-password-on="click" placeholder="请输入 Bot Token" />
        </NFormItem>
        <NFormItem label="接收消息模式">
          <NSelect
            v-model:value="form.mode"
            :options="[
              { label: 'Long Polling（Docker 局域网/无域名推荐）', value: 'polling' },
              { label: 'Webhook（Cloudflare / 公网 HTTPS 推荐）', value: 'webhook' },
            ]"
          />
        </NFormItem>
        <NFormItem label="跳过联网校验（离线测试用）">
          <NSwitch v-model:value="form.skip_verify" />
        </NFormItem>
        <NFormItem v-if="form.mode === 'webhook' && !form.skip_verify" label="Webhook 公网 HTTPS 基础地址">
          <NInput v-model:value="form.public_base_url" placeholder="留空使用服务器 PUBLIC_URL" />
        </NFormItem>
        <p v-if="form.mode === 'webhook' && !form.skip_verify" class="mb-3 text-sm text-slate-500">保存时会自动注册此地址；请确认 Telegram 可以从公网访问。</p>
        <NButton type="primary" block :loading="saving" @click="createBot">保存机器人</NButton>
      </NForm>
    </NModal>

    <NModal v-model:show="editing" preset="card" title="编辑机器人配置" class="max-w-lg">
      <NForm @submit.prevent="saveEdit">
        <NAlert v-if="editError" type="error" class="mb-3">{{ editError }}</NAlert>
        <NFormItem label="机器人备注名称">
          <NInput v-model:value="editForm.name" placeholder="请输入备注名称" />
        </NFormItem>
        <NFormItem label="更换 Bot Token（留空表示不更换）">
          <NInput v-model:value="editForm.token" type="password" show-password-on="click" placeholder="留空保持原 Token" />
        </NFormItem>
        <NFormItem label="接收消息模式">
          <NSelect v-model:value="editForm.mode" :options="[
            { label: 'Long Polling（Docker 局域网/无域名推荐）', value: 'polling' },
            { label: 'Webhook（公网 HTTPS 推荐）', value: 'webhook' },
          ]" />
        </NFormItem>
        <p class="mb-3 text-sm text-slate-500">切换到 Polling 会停用已有 Webhook；首次启用 Webhook 请使用“设置 Webhook”。</p>
        <NButton type="primary" block :loading="editSaving" @click="saveEdit">保存配置</NButton>
      </NForm>
    </NModal>

    <NModal v-model:show="webhookModal.show" preset="card" title="注册 Telegram Webhook" class="max-w-lg">
      <NForm>
        <NAlert v-if="webhookError" type="error" class="mb-3">{{ webhookError }}</NAlert>
        <p class="mb-3 text-sm text-slate-500">填写 Telegram 可以从公网访问的 HTTPS 基础地址。注册成功后将切换为 Webhook 模式。</p>
        <NFormItem label="公网 HTTPS 域名">
          <NInput v-model:value="webhookModal.url" placeholder="https://bot.yourdomain.com" />
        </NFormItem>
        <NButton type="primary" block :loading="webhookSaving" @click="registerWebhook">立即注册 Webhook</NButton>
      </NForm>
    </NModal>

    <NModal v-model:show="statusModal" preset="card" title="机器人接收状态" class="max-w-lg">
      <p v-if="statusLoading">正在向 Telegram 查询接收配置…</p>
      <NAlert v-else-if="statusError" type="error">{{ statusError }}</NAlert>
      <div v-else-if="receptionStatus" class="space-y-3 text-sm">
        <NAlert :type="receptionStatus.webhook_matches ? 'success' : 'warning'">
          {{ receptionStatus.webhook_matches ? 'Telegram 接收方式与后台配置一致' : 'Telegram 接收方式与后台配置不一致，请重新配置' }}
        </NAlert>
        <NAlert v-if="receptionStatus.mode === 'webhook' && receptionStatus.membership_updates_enabled === false" type="warning">
          Telegram 未启用机器人入群状态更新，请重新注册 Webhook；仅刷新群列表无法恢复遗漏的群。
        </NAlert>
        <p>当前模式：{{ receptionStatus.mode === 'polling' ? 'Polling' : 'Webhook' }}</p>
        <p>Telegram 待投递更新：{{ receptionStatus.pending_update_count }}</p>
        <p v-if="receptionStatus.last_error_message">最近错误：{{ receptionStatus.last_error_message }}</p>
        <p v-if="receptionStatus.last_error_date">错误时间：{{ new Date(receptionStatus.last_error_date * 1000).toLocaleString() }}</p>
        <p class="text-slate-500">配置一致不代表服务进程在线或机器人能够收到群消息。</p>
      </div>
    </NModal>

    <NModal v-model:show="groupSync.show" preset="card" title="同步已加入的群组" class="max-w-lg">
      <NForm @submit.prevent="syncGroup">
        <p class="mb-3 text-sm text-slate-500">用于恢复遗漏的入群记录。请填写 Telegram 群组数字 ID，并确保机器人已加入该群。</p>
        <NFormItem label="群组数字 ID">
          <NInput v-model:value="groupSync.chatId" placeholder="例如：-1001234567890" />
        </NFormItem>
        <NButton type="primary" block @click="syncGroup">同步群组或频道</NButton>
      </NForm>
    </NModal>

    <NModal v-model:show="copyModal.show" preset="card" title="复制机器人 / 群组配置" class="max-w-3xl">
      <div class="space-y-4">
        <NAlert type="warning">
          只复制所选群组的配置，不复制群成员、积分余额与流水、签到记录、商城订单、红包或抽奖活动。AI 配置和正在生效的宵禁保留目标群现有值；自定义标签定义会合并以保留目标群成员已有标签。黑名单、强制关注和通知目标等群组引用会按源配置复制，请提交前核对。
        </NAlert>
        <div class="grid grid-cols-1 md:grid-cols-2 gap-3">
          <NFormItem label="源机器人">
            <NSelect
              :value="copyModal.sourceBotId"
              :options="bots.map(b => ({ label: `${b.name}${b.username ? ' · @' + b.username : ''}`, value: b.id }))"
              @update:value="changeCopySourceBot"
            />
          </NFormItem>
          <NFormItem label="目标机器人">
            <NSelect
              :value="copyModal.targetBotId"
              :options="bots.map(b => ({ label: `${b.name}${b.username ? ' · @' + b.username : ''}`, value: b.id }))"
              @update:value="changeCopyTargetBot"
            />
          </NFormItem>
        </div>
        <div class="flex flex-wrap justify-between gap-2">
          <p class="text-xs text-slate-500">“自动匹配同一 Telegram 群”适合把配置复制到新 Bot；也可手动选择不同群，实现群组间配置复制。</p>
          <NSpace>
            <NButton size="small" secondary :loading="copyLoading" @click="autoMatchCopyGroups">自动匹配同一 Telegram 群</NButton>
            <NButton size="small" dashed :disabled="copyLoading" @click="addCopyMapping">添加群组映射</NButton>
          </NSpace>
        </div>
        <NAlert v-if="copyLoading" type="info">正在加载源群和目标群…</NAlert>
        <NEmpty v-else-if="!copyMappings.length" description="暂无映射，请自动匹配或添加群组映射" />
        <div v-for="(mapping, index) in copyMappings" :key="index" class="grid grid-cols-1 md:grid-cols-[1fr_1fr_auto] gap-2 items-center rounded-lg border border-slate-100 p-3">
          <NSelect
            v-model:value="mapping.source_group_id"
            :options="copySourceGroups.map(g => ({ label: `${g.title} (${g.tg_chat_id})`, value: g.id }))"
            placeholder="选择源群"
            filterable
          />
          <NSelect
            v-model:value="mapping.target_group_id"
            :options="copyTargetGroups.map(g => ({ label: `${g.title} (${g.tg_chat_id})`, value: g.id, disabled: g.id === mapping.source_group_id }))"
            placeholder="选择目标群"
            filterable
          />
          <NButton type="error" quaternary @click="removeCopyMapping(index)">移除</NButton>
        </div>
        <NSpace justify="end">
          <NButton @click="copyModal.show = false">取消</NButton>
          <NButton type="primary" :loading="copySaving" :disabled="copyLoading || copySaving" @click="copyGroupSettings">执行复制</NButton>
        </NSpace>
      </div>
    </NModal>
  </div>
</template>
