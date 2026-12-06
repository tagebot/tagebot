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

onMounted(async () => {
  try {
    const res = await apiFetch('/api/system/settings')
    settings.value = res.settings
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
        <NFormItem label="机器人管理员最大配额">
          <NInputNumber v-model:value="settings.max_bots_per_tenant" :min="1" :max="100" />
        </NFormItem>
        <NFormItem label="允许机器人管理员多群广播">
          <NSwitch v-model:value="settings.allow_tenant_broadcast" />
        </NFormItem>
        <NFormItem label="后台全局公告">
          <NInput v-model:value="settings.global_announcement" type="textarea" :rows="2" />
        </NFormItem>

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
