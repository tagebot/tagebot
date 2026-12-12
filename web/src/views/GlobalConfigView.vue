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

onMounted(async () => {
  try {
    const [res, botResult] = await Promise.all([apiFetch('/api/system/settings'), apiFetch('/api/bots')])
    settings.value = res.settings
    bots.value = (botResult.bots || []).filter((bot: any) => bot.is_active && bot.tg_bot_id > 0 && bot.username)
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
