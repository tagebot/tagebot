<script setup lang="ts">
import { ref, onMounted } from 'vue'
import {
  NCard, NForm, NFormItem, NInput, NInputNumber, NSwitch, NSelect,
  NButton, NDivider, NAlert, useMessage
} from 'naive-ui'
import { apiFetch } from '../api/client'
import { useAuthStore } from '../stores/auth'

const auth = useAuthStore()
const message = useMessage()
const loading = ref(false)
const settings = ref<any>(null)
const bots = ref<any[]>([])
const loginIps = ref<any[]>([])
const manualIp = ref('')
const manualIpReason = ref('')
const ipLoading = ref(false)

async function loadLoginIps() {
  try {
    const result = await apiFetch('/api/system/login-security/ips')
    loginIps.value = result.ips || []
  } catch (e: any) {
    message.error(e.message)
  }
}

async function setIpBlock(ip: string, blocked: boolean, reason = '') {
  ipLoading.value = true
  try {
    await apiFetch('/api/system/login-security/ips', {
      method: 'POST',
      body: JSON.stringify({ ip_address: ip, blocked, reason }),
    })
    manualIp.value = ''
    manualIpReason.value = ''
    await loadLoginIps()
    message.success(blocked ? 'IP 已封禁' : 'IP 已解封')
  } catch (e: any) {
    message.error(e.message)
  } finally {
    ipLoading.value = false
  }
}

function formatTime(value: number) {
  return value ? new Date(value * 1000).toLocaleString() : '—'
}

onMounted(async () => {
  try {
    const [res, botResult] = await Promise.all([apiFetch('/api/system/settings'), apiFetch('/api/bots')])
    settings.value = res.settings
    bots.value = (botResult.bots || []).filter((bot: any) => bot.is_active && bot.tg_bot_id > 0 && bot.username)
    if (auth.isSuperAdmin) await loadLoginIps()
  } catch (e: any) {
    message.error(e.message)
  }
})

async function save() {
  loading.value = true
  try {
    await apiFetch('/api/system/settings', {
      method: 'PUT',
      body: JSON.stringify(settings.value),
    })
    message.success('全局系统配置已保存')
  } catch (e: any) {
    message.error(e.message)
  } finally {
    loading.value = false
  }
}
</script>

<template>
  <div class="space-y-4">
    <h1 class="text-2xl font-bold text-slate-900">🌐 全局系统配置（超级管理员专属）</h1>

    <NAlert v-if="!auth.isSuperAdmin" type="error">
      无权访问：仅超级管理员可修改平台全局配置。
    </NAlert>

    <NCard v-else-if="settings" class="rounded-xl shadow-sm max-w-3xl">
      <NForm label-placement="left" label-width="190">
        <NDivider title-placement="left">平台基础与租户配额</NDivider>
        <NFormItem label="平台站点名称">
          <NInput v-model:value="settings.site_name" />
        </NFormItem>
        <NFormItem label="默认公网 Webhook 域名">
          <NInput v-model:value="settings.default_public_url" placeholder="https://bot.yourdomain.com" />
        </NFormItem>
        <NFormItem label="允许机器人管理员多群广播">
          <NSwitch v-model:value="settings.allow_tenant_broadcast" />
        </NFormItem>
        <NFormItem label="后台全局公告">
          <NInput v-model:value="settings.global_announcement" type="textarea" :rows="2" />
        </NFormItem>

        <NDivider title-placement="left">Telegram 网页登录与群级授权</NDivider>
        <NAlert type="info" class="mb-4">
          登录身份由 Telegram Login Widget 签名验证。启用前，请在 BotFather 对所选机器人执行 /setdomain，填写站点公网域名（不带协议和路径）。群主从对应机器人的私聊群组菜单进入网页登录。
        </NAlert>
        <NFormItem label="启用 Telegram 登录">
          <NSwitch v-model:value="settings.telegram_login_enabled" />
        </NFormItem>
        <NFormItem label="网页登录机器人">
          <NSelect
            v-model:value="settings.telegram_login_bot_id"
            :options="bots.map(bot => ({ label: `${bot.name} · @${bot.username}`, value: bot.id }))"
            placeholder="选择用于 Telegram 身份验证的机器人"
            clearable
          />
        </NFormItem>
        <NFormItem label="群主申请需超级管理员审批">
          <NSwitch v-model:value="settings.telegram_owner_approval_required" />
        </NFormItem>
        <p class="mb-5 text-xs leading-5 text-slate-500">
          开启审批时，新接入群的群主或群管理员需由超级管理员批准后才能管理。关闭审批后，仅 Telegram 当前身份为群主（creator）的用户可自动获得该群权限；普通群管理员仍需超级管理员单独授权。任何授权只绑定一个具体群组。
        </p>

        <NDivider title-placement="left">登录安全与 IP 防护</NDivider>
        <NAlert type="warning" class="mb-4">
          登录失败记录与封禁保存在数据库中，并在多实例间共享。自动封禁按来源 IP 生效；使用反向代理部署时，请只对可信代理开启 TRUST_PROXY_HEADERS。
        </NAlert>
        <NFormItem label="启用登录验证码">
          <NSwitch v-model:value="settings.login_security.captcha_enabled" />
        </NFormItem>
        <NFormItem label="失败几次后要求验证码">
          <NInputNumber v-model:value="settings.login_security.captcha_after_failures" :min="0" :max="20" />
          <span class="ml-2 text-xs text-slate-500">0 表示每次密码登录都需要验证码。</span>
        </NFormItem>
        <NFormItem label="封禁前允许失败次数">
          <NInputNumber v-model:value="settings.login_security.max_failed_attempts" :min="1" :max="20" />
        </NFormItem>
        <NFormItem label="失败统计窗口（分钟）">
          <NInputNumber v-model:value="settings.login_security.failure_window_minutes" :min="1" :max="1440" />
        </NFormItem>
        <NFormItem label="自动封禁时长（分钟）">
          <NInputNumber v-model:value="settings.login_security.ban_duration_minutes" :min="1" :max="10080" />
        </NFormItem>
        <NFormItem label="私聊登录链接有效期（分钟）">
          <NInputNumber v-model:value="settings.login_security.telegram_link_ttl_minutes" :min="5" :max="1440" />
          <span class="ml-2 text-xs text-slate-500">默认 120 分钟；每条链接仅使用一次，点击后会绑定到该群的 Telegram 管理身份。</span>
        </NFormItem>

        <NDivider title-placement="left">手动 IP 封禁</NDivider>
        <div class="mb-4 grid grid-cols-1 gap-2 md:grid-cols-[1fr_2fr_auto]">
          <NInput v-model:value="manualIp" placeholder="IPv4 或 IPv6 地址" />
          <NInput v-model:value="manualIpReason" placeholder="封禁原因（可选）" />
          <NButton type="error" :loading="ipLoading" :disabled="!manualIp.trim()" @click="setIpBlock(manualIp, true, manualIpReason)">封禁 IP</NButton>
        </div>
        <div class="overflow-x-auto">
          <table class="w-full text-sm">
            <thead><tr class="border-b text-left text-slate-500"><th class="py-2 pr-3">IP 地址</th><th class="py-2 pr-3">失败次数</th><th class="py-2 pr-3">状态</th><th class="py-2 pr-3">封禁到期</th><th class="py-2 pr-3">原因</th><th class="py-2">操作</th></tr></thead>
            <tbody>
              <tr v-for="entry in loginIps" :key="entry.ip_address" class="border-b last:border-0">
                <td class="py-2 pr-3 font-mono">{{ entry.ip_address }}</td>
                <td class="py-2 pr-3">{{ entry.failure_count }}</td>
                <td class="py-2 pr-3">{{ entry.manual_block ? '管理员封禁' : (entry.blocked_until * 1000 > Date.now() ? '自动封禁' : '未封禁') }}</td>
                <td class="py-2 pr-3">{{ entry.manual_block ? '手动解除' : formatTime(entry.blocked_until) }}</td>
                <td class="py-2 pr-3">{{ entry.reason || '—' }}</td>
                <td class="py-2"><NButton v-if="entry.manual_block || entry.blocked_until * 1000 > Date.now()" size="tiny" type="warning" :loading="ipLoading" @click="setIpBlock(entry.ip_address, false)">解除封禁</NButton><NButton v-else size="tiny" type="error" quaternary :loading="ipLoading" @click="setIpBlock(entry.ip_address, true, '后台手动封禁')">封禁</NButton></td>
              </tr>
              <tr v-if="loginIps.length === 0"><td colspan="6" class="py-4 text-center text-slate-400">暂无登录 IP 记录</td></tr>
            </tbody>
          </table>
        </div>

        <NDivider title-placement="left">新接入群组默认模板（签到/积分/验证）</NDivider>
        <NFormItem label="默认开启入群验证">
          <NSwitch v-model:value="settings.default_group_settings.verify_enabled" />
        </NFormItem>
        <NFormItem label="默认验证方式">
          <NSelect
            v-model:value="settings.default_group_settings.verify_mode"
            :options="[
              { label: '数学算术题', value: 'math' },
              { label: 'Emoji 图标识别', value: 'emoji' },
              { label: '一键按钮', value: 'button' },
            ]"
          />
        </NFormItem>
        <NFormItem label="默认每日签到基础积分">
          <NInputNumber v-model:value="settings.default_group_settings.checkin_base_points" :min="0" />
        </NFormItem>
        <NFormItem label="默认连签每日递增奖励">
          <NInputNumber v-model:value="settings.default_group_settings.checkin_streak_bonus" :min="0" />
        </NFormItem>
        <NFormItem label="默认邀请裂变奖励积分">
          <NInputNumber v-model:value="settings.default_group_settings.referral_reward_points" :min="0" />
        </NFormItem>

        <NButton type="primary" :loading="loading" @click="save">保存全局配置</NButton>
      </NForm>
    </NCard>
  </div>
</template>
