<script setup lang="ts">
import { NCard, NForm, NFormItem, NSwitch, NInputNumber, NButton, NAlert, useMessage } from 'naive-ui'
import { useGroupStore } from '../stores/group'
import NoGroupSelected from '../components/NoGroupSelected.vue'

const groupStore = useGroupStore()
const message = useMessage()

async function save() {
  await groupStore.saveSettings()
  message.success('群聊举报配置已保存')
}
</script>

<template>
  <div class="space-y-4">
    <h1 class="text-2xl font-bold text-slate-900">🚨 群聊举报配置</h1>
    <NoGroupSelected v-if="!groupStore.currentGroup" />

    <NCard v-else class="rounded-xl shadow-sm max-w-2xl">
      <NAlert type="info" class="mb-4" :show-icon="false">
        群友在群内回复违规消息并发送 <code>/report [理由]</code> 或 <code>@admin</code> 即可触发举报；同一条消息每个用户仅计 1 次有效举报。
      </NAlert>
      <NForm label-placement="left" label-width="190">
        <NFormItem label="允许群成员发起举报">
          <NSwitch v-model:value="groupStore.currentGroup.settings.report.enabled" />
        </NFormItem>
        <NFormItem label="累计多少人举报自动删消息">
          <NInputNumber v-model:value="groupStore.currentGroup.settings.report.auto_delete_threshold" :min="0" class="w-full" />
        </NFormItem>
        <NFormItem label="举报推送至管理日志群 ID">
          <NInputNumber
            v-model:value="groupStore.currentGroup.settings.report.admin_log_chat_id"
            clearable
            :show-button="false"
            placeholder="例如 -1001234567890（留空仅群内反馈）"
            class="w-full"
          />
        </NFormItem>
        <NButton type="primary" :loading="groupStore.saving" @click="save">💾 保存举报配置</NButton>
      </NForm>
    </NCard>
  </div>
</template>
