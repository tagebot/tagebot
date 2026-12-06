<script setup lang="ts">
import { ref, onMounted } from 'vue'
import {
  NCard, NButton, NModal, NForm, NFormItem, NInput, NSelect, NSwitch,
  NTag, NSpace, NEmpty, useMessage
} from 'naive-ui'
import { apiFetch } from '../api/client'

const message = useMessage()
const bots = ref<any[]>([])
const showCreate = ref(false)
const saving = ref(false)
const form = ref({
  name: '',
  token: '',
  mode: 'polling',
  skip_verify: false,
})
const webhookModal = ref<{ show: boolean; botId: string; url: string }>({
  show: false,
  botId: '',
  url: window.location.origin,
})
const groupSync = ref({ show: false, botId: '', chatId: '' })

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
    await apiFetch('/api/bots', {
      method: 'POST',
      body: JSON.stringify(form.value),
    })
    message.success('机器人添加成功')
    showCreate.value = false
    form.value = { name: '', token: '', mode: 'polling', skip_verify: false }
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
    await apiFetch(`/api/bots/${botId}/sync-commands`, { method: 'POST' })
    message.success('命令菜单已同步至 Telegram')
  } catch (e: any) {
    message.error(e.message)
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
  } catch (e: any) {
    message.error(e.message)
  }
}

async function registerWebhook() {
  try {
    const res = await apiFetch(`/api/bots/${webhookModal.value.botId}/webhook`, {
      method: 'POST',
      body: JSON.stringify({ public_base_url: webhookModal.value.url }),
    })
    message.success(`Webhook 已注册：${res.webhook_url}`)
    webhookModal.value.show = false
    await loadBots()
  } catch (e: any) {
    message.error(e.message)
  }
}

async function deleteBot(id: string) {
  try {
    await apiFetch(`/api/bots/${id}`, { method: 'DELETE' })
    message.success('机器人已删除')
    await loadBots()
  } catch (e: any) {
    message.error(e.message)
  }
}
</script>

<template>
  <div class="space-y-4">
    <div class="flex items-center justify-between">
      <h1 class="text-2xl font-bold text-slate-900">🤖 多机器人管理</h1>
      <NButton type="primary" @click="showCreate = true">+ 添加机器人</NButton>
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
            <NTag type="info" size="small">{{ bot.mode.toUpperCase() }}</NTag>
          </NSpace>
        </div>

        <div class="text-xs text-slate-500 mb-4 break-all">
          Webhook：{{ bot.webhook_url || (bot.mode === 'webhook' ? '未设置，机器人无法通过 Webhook 接收更新' : '未设置（Polling 模式无需设置）') }}
        </div>

        <NSpace>
          <NButton size="small" @click="toggleActive(bot)">
            {{ bot.is_active ? '停用' : '启用' }}
          </NButton>
          <NButton
            size="small"
            type="info"
            secondary
            @click="webhookModal = { show: true, botId: bot.id, url: window.location.origin }"
          >
            设置 Webhook
          </NButton>
          <NButton size="small" secondary @click="syncCommands(bot.id)">
            同步命令菜单
          </NButton>
          <NButton size="small" secondary @click="groupSync = { show: true, botId: bot.id, chatId: '' }">
            按群 ID 同步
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
          <NInput v-model:value="form.token" placeholder="123456:ABC-DEF1234..." />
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
        <NButton type="primary" block :loading="saving" @click="createBot">保存机器人</NButton>
      </NForm>
    </NModal>

    <NModal v-model:show="webhookModal.show" preset="card" title="注册 Telegram Webhook" class="max-w-lg">
      <NForm>
        <NFormItem label="公网 HTTPS 域名">
          <NInput v-model:value="webhookModal.url" placeholder="https://bot.yourdomain.com" />
        </NFormItem>
        <NButton type="primary" block @click="registerWebhook">立即注册 Webhook</NButton>
      </NForm>
    </NModal>

    <NModal v-model:show="groupSync.show" preset="card" title="同步已加入的群组" class="max-w-lg">
      <NForm @submit.prevent="syncGroup">
        <p class="mb-3 text-sm text-slate-500">用于恢复遗漏的入群记录。请填写 Telegram 群组数字 ID，并确保机器人已加入该群。</p>
        <NFormItem label="群组数字 ID">
          <NInput v-model:value="groupSync.chatId" placeholder="例如：-1001234567890" />
        </NFormItem>
        <NButton type="primary" block @click="syncGroup">同步群组</NButton>
      </NForm>
    </NModal>
  </div>
</template>
