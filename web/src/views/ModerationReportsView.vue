<script setup lang="ts">
import { computed } from 'vue'
import { NCard, NForm, NFormItem, NSwitch, NInput, NInputNumber, NButton, NAlert, useMessage } from 'naive-ui'
import { useGroupStore } from '../stores/group'
import { reportCommandError } from '../utils/reportCommand'
import NoGroupSelected from '../components/NoGroupSelected.vue'

const groupStore = useGroupStore()
const message = useMessage()
const command = computed(() => groupStore.currentGroup?.settings.report.command ?? '举报')
const commandError = computed(() => reportCommandError(command.value))
const destinationError = computed(() => {
  const id = groupStore.currentGroup?.settings.report.admin_log_chat_id
  return id != null && (!Number.isSafeInteger(id) || id === 0) ? '请输入有效的非零群 ID，或清空以在当前群通知' : ''
})

async function save() {
  if (!groupStore.currentGroup || groupStore.saving) return
  if (commandError.value || destinationError.value) {
    message.error(commandError.value || destinationError.value)
    return
  }
  try {
    await groupStore.saveSettings()
    message.success('群聊举报配置已保存')
  } catch (error: any) {
    message.error(error.message || '保存失败，请重试')
  }
}
</script>

<template>
  <div class="space-y-4">
    <h1 class="text-2xl font-bold text-slate-900">🚨 群聊举报配置</h1>
    <NoGroupSelected v-if="!groupStore.currentGroup" />

    <NCard v-else class="rounded-xl shadow-sm max-w-2xl">
      <NAlert type="info" class="mb-4" :show-icon="false">
        群友回复违规消息，发送 <code>{{ command || '举报' }}</code> 或 <code>{{ command || '举报' }} 理由</code> 即可举报。
        也可使用 <code>/report [理由]</code>、<code>/report@机器人用户名 [理由]</code> 或 <code>@admin</code>。
        多机器人群可发送 <code>@机器人用户名 {{ command || '举报' }} 理由</code>。同一条消息每人仅计 1 次有效举报。
      </NAlert>
      <NForm label-placement="left" label-width="190">
        <NFormItem label="允许群成员发起举报">
          <NSwitch v-model:value="groupStore.currentGroup.settings.report.enabled" />
        </NFormItem>
        <NFormItem label="群内举报口令" :validation-status="commandError ? 'error' : undefined" :feedback="commandError">
          <NInput v-model:value="groupStore.currentGroup.settings.report.command" placeholder="例如：举报" />
        </NFormItem>
        <p class="mb-4 text-sm text-slate-500">使用 1–32 个字，不含空白或 @，不能以 / 开头。保存后生效；内置 /report 与 @admin 始终保留。</p>
        <NFormItem label="累计多少人举报自动删消息">
          <NInputNumber v-model:value="groupStore.currentGroup.settings.report.auto_delete_threshold" :min="0" class="w-full" />
        </NFormItem>
        <NFormItem label="举报推送至管理日志群 ID" :validation-status="destinationError ? 'error' : undefined" :feedback="destinationError">
          <NInputNumber
            v-model:value="groupStore.currentGroup.settings.report.admin_log_chat_id"
            clearable
            :show-button="false"
            :precision="0"
            :min="-Number.MAX_SAFE_INTEGER"
            :max="Number.MAX_SAFE_INTEGER"
            placeholder="例如 -1001234567890（留空仅群内反馈）"
            class="w-full"
          />
        </NFormItem>
        <NAlert type="info" class="mb-4" :show-icon="false">
          <template v-if="groupStore.currentGroup.settings.report.admin_log_chat_id != null">
            举报通知将推送至管理日志群 <code>{{ groupStore.currentGroup.settings.report.admin_log_chat_id }}</code>，请确保机器人已加入该群且可以发送消息。
          </template>
          <template v-else>未设置管理日志群，举报通知将在当前群发送。</template>
          通知包含被举报消息摘要，超级群会附上原消息链接；通知发送失败时会在群内反馈。
        </NAlert>
        <NButton type="primary" :disabled="!!commandError || !!destinationError" :loading="groupStore.saving" @click="save">💾 保存举报配置</NButton>
      </NForm>
    </NCard>
  </div>
</template>
