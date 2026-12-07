<script setup lang="ts">
import TelegramEditor from '../components/TelegramEditor.vue'
import { NCard, NForm, NFormItem, NSwitch, NSelect, NInputNumber, NInput, NButton, NAlert, useMessage } from 'naive-ui'
import { useGroupStore } from '../stores/group'
import NoGroupSelected from '../components/NoGroupSelected.vue'

const groupStore = useGroupStore()
const message = useMessage()

async function save() {
  try {
    await groupStore.saveSettings()
    message.success('入群验证与欢迎词配置已保存')
  } catch (e: any) {
    message.error(e.message)
  }
}
</script>

<template>
  <div class="space-y-4">
    <h1 class="text-2xl font-bold text-slate-900">🚪 入群验证与欢迎词</h1>
    <NoGroupSelected v-if="!groupStore.currentGroup" />

    <NCard v-else class="rounded-xl shadow-sm max-w-3xl">
      <NAlert type="info" class="mb-4" :show-icon="false">
        可用欢迎词变量：<code>{user}</code> / <code>{mention}</code>、<code>{first_name}</code>、<code>{username}</code>、<code>{user_id}</code>、<code>{group}</code>
      </NAlert>
      <NForm label-placement="left" label-width="180">
        <NFormItem label="开启入群人机验证">
          <NSwitch v-model:value="groupStore.currentGroup.settings.verify_enabled" />
        </NFormItem>
        <NFormItem label="验证方式">
          <NSelect
            v-model:value="groupStore.currentGroup.settings.verify_mode"
            :options="[
              { label: '数学算术题验证（推荐）', value: 'math' },
              { label: 'Emoji 图标语义识别', value: 'emoji' },
              { label: '一键点击按钮验证', value: 'button' },
            ]"
          />
        </NFormItem>
        <NFormItem label="验证超时自动踢出（秒）">
          <NInputNumber v-model:value="groupStore.currentGroup.settings.verify_timeout_secs" :min="30" :max="600" class="w-full" />
        </NFormItem>
        <NFormItem label="允许最大答错次数">
          <NInputNumber v-model:value="groupStore.currentGroup.settings.verify_max_attempts" :min="1" :max="10" class="w-full" />
        </NFormItem>
        <NFormItem label="自动清理系统进退群提示">
          <NSwitch v-model:value="groupStore.currentGroup.settings.delete_join_service_msg" />
        </NFormItem>
        <NFormItem label="Anti-Raid 防炸群 10秒阈值">
          <NInputNumber v-model:value="groupStore.currentGroup.settings.anti_raid_threshold" :min="0" class="w-full" />
        </NFormItem>
        <NFormItem label="入群欢迎词模板 (HTML)">
          <TelegramEditor v-model:value="groupStore.currentGroup.settings.welcome_text" :rows="4" />
        </NFormItem>
        <NFormItem label="欢迎消息自动删除(秒,0不删)">
          <NInputNumber v-model:value="groupStore.currentGroup.settings.welcome_delete_secs" :min="0" class="w-full" />
        </NFormItem>
        <NButton type="primary" :loading="groupStore.saving" @click="save">💾 保存入群验证配置</NButton>
      </NForm>
    </NCard>
  </div>
</template>
