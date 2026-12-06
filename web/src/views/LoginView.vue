<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { useRouter } from 'vue-router'
import { NCard, NForm, NFormItem, NInput, NButton, NAlert, useMessage } from 'naive-ui'
import { apiFetch } from '../api/client'
import { useAuthStore } from '../stores/auth'

const router = useRouter()
const auth = useAuthStore()
const message = useMessage()

const initialized = ref(true)
const loading = ref(false)
const require2fa = ref(false)
const form = ref({
  username: '',
  password: '',
  totp_code: '',
})

onMounted(async () => {
  try {
    const res = await apiFetch('/api/auth/setup-status')
    initialized.value = res.initialized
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
        }),
      })
      if (res.require_2fa) {
        require2fa.value = true
        message.info('请输入 6 位 TOTP 两步验证码')
        return
      }
      auth.setSession(res.token, res.user)
      message.success('登录成功')
      router.push('/')
    }
  } catch (e: any) {
    message.error(e.message)
  } finally {
    loading.value = false
  }
}
</script>

<template>
  <div class="min-h-screen flex items-center justify-center bg-gradient-to-br from-slate-900 via-slate-800 to-indigo-950 p-4">
    <NCard class="w-full max-w-md shadow-2xl rounded-xl" :bordered="false">
      <div class="text-center mb-6">
        <div class="text-3xl font-extrabold text-slate-900">⚡ TeleOps</div>
        <div class="text-sm text-slate-500 mt-1">
          {{ initialized ? 'Telegram 社群运营管理后台' : '首次启动 — 初始化超级管理员' }}
        </div>
      </div>

      <NAlert v-if="!initialized" type="info" class="mb-4">
        当前系统尚未创建管理员账号，请设置首个 <b>super_admin</b> 账号。
      </NAlert>

      <NForm @submit.prevent="handleSubmit">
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
    </NCard>
  </div>
</template>
