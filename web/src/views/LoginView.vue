<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { useRouter, useRoute } from 'vue-router'
import { NCard, NForm, NFormItem, NInput, NButton, NAlert, NDivider, useMessage } from 'naive-ui'
import { apiFetch } from '../api/client'
import { useAuthStore } from '../stores/auth'
import TelegramLoginWidget from '../components/TelegramLoginWidget.vue'

const router = useRouter()
const route = useRoute()
const initialLoginTicket = typeof route.query.ticket === 'string' ? route.query.ticket : ''
if (initialLoginTicket) {
  const groupId = typeof route.query.group_id === 'string' ? `?group_id=${encodeURIComponent(route.query.group_id)}` : ''
  window.history.replaceState(window.history.state, '', `${window.location.pathname}${groupId}`)
}
const auth = useAuthStore()
const message = useMessage()

const initialized = ref(true)
const loading = ref(false)
const require2fa = ref(false)
const requireTelegram2fa = ref(false)
const ticketLoginMode = ref(false)
const loginTicket = ref('')
const loginSecurity = ref<{ captcha_required: boolean; captcha?: { id: string; question: string } | null; blocked?: boolean; retry_after_seconds?: number | null }>({ captcha_required: false, captcha: null })
const captchaAnswer = ref('')
const telegramConfig = ref<{ enabled: boolean; bot_username?: string; owner_approval_required?: boolean }>({ enabled: false })
const telegramAuthData = ref<Record<string, unknown> | null>(null)
const telegramStatus = ref('')
const form = ref({
  username: '',
  password: '',
  totp_code: '',
})

async function refreshLoginSecurity() {
  try {
    loginSecurity.value = await apiFetch('/api/auth/security')
    captchaAnswer.value = ''
  } catch (e: any) {
    message.error(e.message)
  }
}

async function submitTicketLogin() {
  if (!loginTicket.value) return
  loading.value = true
  try {
    const res = await apiFetch('/api/auth/telegram/ticket-login', {
      method: 'POST',
      body: JSON.stringify({ ticket: loginTicket.value, totp_code: form.value.totp_code || undefined }),
    })
    if (res.require_2fa) {
      ticketLoginMode.value = true
      message.info('请输入当前后台账号的两步验证码')
      return
    }
    if (res.token && res.user) {
      auth.setSession(res.token, res.user)
      message.success('已通过私聊登录链接进入后台')
      router.push('/')
      return
    }
    telegramStatus.value = res.message || '登录请求已处理。'
    loginTicket.value = ''
  } catch (e: any) {
    message.error(e.message)
    loginTicket.value = ''
  } finally {
    loading.value = false
  }
}

onMounted(async () => {
  try {
    const [setup, telegram, security] = await Promise.all([
      apiFetch('/api/auth/setup-status'),
      apiFetch('/api/auth/telegram/config').catch(() => ({ enabled: false })),
      apiFetch('/api/auth/security'),
    ])
    initialized.value = setup.initialized
    telegramConfig.value = telegram
    loginSecurity.value = security
    if (initialLoginTicket) {
      loginTicket.value = initialLoginTicket
      await submitTicketLogin()
    }
  } catch (e: any) {
    message.error(e.message)
  }
})

async function handleSubmit() {
  loading.value = true
  try {
    if (!initialized.value) {
      const res = await apiFetch('/api/auth/setup', {
        method: 'POST',
        body: JSON.stringify({
          username: form.value.username,
          password: form.value.password,
          captcha_id: loginSecurity.value.captcha?.id,
          captcha_answer: captchaAnswer.value || undefined,
        }),
      })
      auth.setSession(res.token, res.user)
      message.success('超级管理员初始化成功！')
      router.push('/')
    } else {
      const res = await apiFetch('/api/auth/login', {
        method: 'POST',
        body: JSON.stringify({
          username: form.value.username,
          password: form.value.password,
          totp_code: form.value.totp_code || undefined,
          captcha_id: loginSecurity.value.captcha?.id,
          captcha_answer: captchaAnswer.value || undefined,
        }),
      })
      if (res.require_2fa) {
        require2fa.value = true
        await refreshLoginSecurity()
        message.info('请输入 6 位 TOTP 两步验证码')
        return
      }
      auth.setSession(res.token, res.user)
      message.success('登录成功')
      router.push('/')
    }
  } catch (e: any) {
    message.error(e.message)
    await refreshLoginSecurity()
  } finally {
    loading.value = false
  }
}

async function beginTelegramLogin(authData: Record<string, unknown>) {
  telegramAuthData.value = authData
  telegramStatus.value = ''
  form.value.totp_code = ''
  requireTelegram2fa.value = false
  await submitTelegramLogin()
}

async function submitTelegramLogin() {
  if (!telegramAuthData.value) return
  loading.value = true
  try {
    const res = await apiFetch('/api/auth/telegram', {
      method: 'POST',
      body: JSON.stringify({
        auth_data: telegramAuthData.value,
        group_id: typeof route.query.group_id === 'string' ? route.query.group_id : undefined,
        totp_code: form.value.totp_code || undefined,
      }),
    })
    if (res.require_2fa) {
      requireTelegram2fa.value = true
      telegramStatus.value = '请输入当前后台账号的两步验证码。'
      return
    }
    if (res.token && res.user) {
      auth.setSession(res.token, res.user)
      message.success('Telegram 登录成功')
      router.push('/')
      return
    }
    telegramStatus.value = res.message || '登录请求已处理。'
    if (res.needs_group) message.info('请从机器人私聊中的具体群组入口打开网页登录。')
    else if (res.pending_group_approval) message.success('访问申请已提交，等待超级管理员审批。')
    telegramAuthData.value = null
    requireTelegram2fa.value = false
  } catch (e: any) {
    message.error(e.message)
    telegramAuthData.value = null
    requireTelegram2fa.value = false
  } finally {
    loading.value = false
  }
}
</script>

<template>
  <div class="min-h-screen flex items-center justify-center bg-gradient-to-br from-slate-900 via-slate-800 to-indigo-950 p-4">
    <NCard class="w-full max-w-md shadow-2xl rounded-xl" :bordered="false">
      <div class="text-center mb-6">
        <div class="text-3xl font-extrabold text-slate-900">⚡ TegetBot</div>
        <div class="text-sm text-slate-500 mt-1">
          {{ initialized ? 'Telegram 社群运营管理后台' : '首次启动 — 初始化超级管理员' }}
        </div>
      </div>

      <NAlert v-if="auth.isLoggedIn && route.query.group_id" type="warning" class="mb-4">
        当前浏览器已登录其他后台账号。请退出当前会话后，再使用本群对应的 Telegram 账号登录。
        <NButton text type="primary" class="ml-2" @click="auth.logout">退出并切换账号</NButton>
      </NAlert>

      <NAlert v-if="!initialized" type="info" class="mb-4">
        当前系统尚未创建管理员账号，请设置首个 <b>super_admin</b> 账号。
      </NAlert>

      <NAlert v-if="loginSecurity.blocked" type="error" class="mb-4">
        当前来源 IP 已被暂时限制登录，请稍后再试；如为管理员手动封禁，请联系超级管理员。
      </NAlert>
      <NAlert v-if="ticketLoginMode" type="info" class="mb-4">
        正在验证私聊登录链接，请输入账号已启用的两步验证码。
      </NAlert>
      <NForm v-if="ticketLoginMode" @submit.prevent="submitTicketLogin">
        <NFormItem label="两步验证码 (TOTP 2FA)">
          <NInput v-model:value="form.totp_code" placeholder="输入 6 位动态验证码" maxlength="6" />
        </NFormItem>
        <NButton type="primary" block :loading="loading" attr-type="submit">验证并登录</NButton>
      </NForm>

      <NForm v-else-if="!loginTicket" @submit.prevent="handleSubmit">
        <NFormItem label="用户名">
          <NInput v-model:value="form.username" placeholder="请输入用户名（至少3位）" />
        </NFormItem>
        <NFormItem label="密码">
          <NInput
            v-model:value="form.password"
            type="password"
            show-password-on="click"
            placeholder="请输入密码（至少6位）"
          />
        </NFormItem>
        <NFormItem v-if="require2fa" label="两步验证码 (TOTP 2FA)">
          <NInput v-model:value="form.totp_code" placeholder="输入 6 位动态验证码" maxlength="6" />
        </NFormItem>
        <NFormItem v-if="loginSecurity.captcha_required && loginSecurity.captcha" label="安全验证">
          <div class="flex w-full items-center gap-2">
            <span class="shrink-0 text-sm font-semibold">{{ loginSecurity.captcha.question }}</span>
            <NInput v-model:value="captchaAnswer" inputmode="numeric" autocomplete="off" placeholder="请输入答案" />
          </div>
        </NFormItem>
        <NButton
          type="primary"
          block
          size="large"
          :loading="loading"
          attr-type="submit"
        >
          {{ initialized ? '登录后台' : '创建超级管理员并登录' }}
        </NButton>
      </NForm>

      <template v-if="initialized && !ticketLoginMode && telegramConfig.enabled && telegramConfig.bot_username">
        <NDivider>或使用 Telegram 登录</NDivider>
        <div class="space-y-3">
          <TelegramLoginWidget :bot-username="telegramConfig.bot_username" @authenticated="beginTelegramLogin" />
          <NForm v-if="requireTelegram2fa" @submit.prevent="submitTelegramLogin">
            <NFormItem label="两步验证码 (TOTP 2FA)">
              <NInput v-model:value="form.totp_code" placeholder="输入 6 位动态验证码" maxlength="6" />
            </NFormItem>
            <NButton type="primary" block :loading="loading" attr-type="submit">验证并登录</NButton>
          </NForm>
          <NAlert v-if="telegramStatus" type="info">{{ telegramStatus }}</NAlert>
          <p class="text-xs leading-5 text-slate-500 text-center">
            {{ route.query.group_id ? '登录后仅可管理已授权的群组。' : '请从机器人私聊中的群组菜单打开此页面，以验证管理身份。' }}
          </p>
        </div>
      </template>
    </NCard>
  </div>
</template>
