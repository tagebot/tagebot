<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { NCard, NForm, NFormItem, NInput, NButton, NTag, NAlert, useMessage } from 'naive-ui'
import { apiFetch } from '../api/client'
import { useAuthStore } from '../stores/auth'
import TelegramLoginWidget from '../components/TelegramLoginWidget.vue'

const auth = useAuthStore()
const message = useMessage()
const totpSetup = ref<{ secret: string; otpauth_uri: string } | null>(null)
const totpCode = ref('')
const setupPassword = ref('')
const disableForm = ref({ password: '', code: '' })
const pwForm = ref({ old_password: '', new_password: '', totp_code: '' })
const telegramConfig = ref<{ enabled: boolean; bot_username?: string }>({ enabled: false })
const telegramLinkPassword = ref('')
const telegramLinkTotp = ref('')

onMounted(async () => {
  try {
    telegramConfig.value = await apiFetch('/api/auth/telegram/config')
  } catch {
    telegramConfig.value = { enabled: false }
  }
})

async function linkTelegram(authData: Record<string, unknown>) {
  try {
    const res = await apiFetch('/api/auth/telegram/link', {
      method: 'POST',
      body: JSON.stringify({ auth_data: authData, password: telegramLinkPassword.value, totp_code: telegramLinkTotp.value || undefined }),
    })
    auth.setSession(res.token, res.user)
    telegramLinkPassword.value = ''
    telegramLinkTotp.value = ''
    message.success('Telegram 账号已安全绑定，可用于网页登录')
    await auth.fetchMe()
  } catch (e: any) {
    message.error(e.message || 'Telegram 绑定失败')
  }
}

async function init2fa() {
  try {
    const res = await apiFetch('/api/auth/2fa/setup', {
      method: 'POST', body: JSON.stringify({ password: setupPassword.value }),
    })
    auth.setSession(res.token, res.user)
    setupPassword.value = ''
    totpSetup.value = { secret: res.secret, otpauth_uri: res.otpauth_uri }
  } catch (e: any) {
    message.error(e.message)
  }
}

async function confirm2fa() {
  try {
    const res = await apiFetch('/api/auth/2fa/enable', {
      method: 'POST',
      body: JSON.stringify({ code: totpCode.value }),
    })
    auth.setSession(res.token, res.user)
    message.success('TOTP 两步验证已开启')
    totpSetup.value = null
    totpCode.value = ''
    await auth.fetchMe()
  } catch (e: any) {
    message.error(e.message)
  }
}

async function disable2fa() {
  try {
    const res = await apiFetch('/api/auth/2fa/disable', {
      method: 'POST', body: JSON.stringify(disableForm.value),
    })
    auth.setSession(res.token, res.user)
    disableForm.value = { password: '', code: '' }
    message.success('两步验证已关闭')
    await auth.fetchMe()
  } catch (e: any) {
    message.error(e.message)
  }
}

async function changePassword() {
  try {
    await apiFetch('/api/auth/change-password', {
      method: 'POST',
      body: JSON.stringify(pwForm.value),
    })
    pwForm.value = { old_password: '', new_password: '', totp_code: '' }
    auth.logout()
    window.location.assign('/login')
  } catch (e: any) {
    message.error(e.message)
  }
}
</script>

<template>
  <div class="space-y-4">
    <h1 class="text-2xl font-bold text-slate-900">🔐 账号安全与 TOTP 两步验证</h1>

    <div class="grid grid-cols-1 md:grid-cols-2 gap-5 max-w-4xl">
      <NCard title="🛡️ TOTP 动态口令 (2FA)" class="rounded-xl shadow-sm">
        <div class="mb-4 text-sm text-slate-600">
          当前状态：
          <NTag :type="auth.user?.totp_enabled ? 'success' : 'default'" size="small">
            {{ auth.user?.totp_enabled ? '已启用保护' : '未启用' }}
          </NTag>
        </div>
        <div v-if="!auth.user?.totp_enabled && !totpSetup" class="space-y-3">
          <NInput v-model:value="setupPassword" type="password" show-password-on="click" placeholder="输入当前密码以绑定" />
          <NButton type="primary" @click="init2fa">生成 2FA 密钥并绑定</NButton>
        </div>
        <div v-if="auth.user?.totp_enabled" class="space-y-3">
          <NInput v-model:value="disableForm.password" type="password" show-password-on="click" placeholder="输入当前密码" />
          <NInput v-model:value="disableForm.code" placeholder="输入 6 位动态验证码" maxlength="6" />
          <NButton type="error" secondary @click="disable2fa">解除 2FA 绑定</NButton>
        </div>

        <div v-if="totpSetup" class="mt-4 space-y-3">
          <NAlert type="info">
            请将下方 Base32 密钥填入 Google Authenticator / 1Password：
            <div class="font-mono font-bold mt-1 select-all">{{ totpSetup.secret }}</div>
          </NAlert>
          <NInput v-model:value="totpCode" placeholder="输入 6 位动态验证码" maxlength="6" />
          <NButton type="primary" block @click="confirm2fa">验证并开启</NButton>
        </div>
      </NCard>

      <NCard title="🔑 修改登录密码" class="rounded-xl shadow-sm">
        <NForm>
          <NFormItem label="当前密码">
            <NInput v-model:value="pwForm.old_password" type="password" show-password-on="click" />
          </NFormItem>
          <NFormItem label="新密码（至少 6 位）">
            <NInput v-model:value="pwForm.new_password" type="password" show-password-on="click" />
          </NFormItem>
          <NFormItem v-if="auth.user?.totp_enabled" label="动态验证码">
            <NInput v-model:value="pwForm.totp_code" maxlength="6" placeholder="输入 6 位动态验证码" />
          </NFormItem>
          <p class="text-sm text-slate-500 mb-3">修改后所有会话将退出，请使用新密码重新登录。</p>
          <NButton type="primary" @click="changePassword">更新登录密码</NButton>
        </NForm>
      </NCard>
    </div>

    <NCard v-if="telegramConfig.enabled && telegramConfig.bot_username" title="📱 Telegram 网页登录" class="rounded-xl shadow-sm max-w-4xl">
      <div class="mb-3 text-sm text-slate-600">
        当前绑定：<span class="font-mono">{{ auth.user?.telegram_id || '尚未绑定' }}</span>
      </div>
      <NAlert type="info" class="mb-4">
        绑定时需要当前账号密码；如已启用 TOTP，也必须输入有效的两步验证码。Telegram 身份绑定后，超级管理员可按群组单独授予后台管理权限。
      </NAlert>
      <div v-if="!auth.user?.telegram_id" class="grid grid-cols-1 gap-3 md:grid-cols-2">
        <NInput v-model:value="telegramLinkPassword" type="password" show-password-on="click" placeholder="当前后台密码" />
        <NInput v-if="auth.user?.totp_enabled" v-model:value="telegramLinkTotp" maxlength="6" placeholder="6 位 TOTP 验证码" />
      </div>
      <TelegramLoginWidget v-if="!auth.user?.telegram_id" class="mt-4" :bot-username="telegramConfig.bot_username" @authenticated="linkTelegram" />
      <NAlert v-else type="success">该账号已绑定 Telegram。修改或解除绑定请联系超级管理员。</NAlert>
    </NCard>
  </div>
</template>
