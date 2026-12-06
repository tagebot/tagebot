<script setup lang="ts">
import { NCard, NForm, NFormItem, NSwitch, NInput, NSelect, NButton, NAlert, useMessage } from 'naive-ui'
import { useGroupStore } from '../stores/group'
import NoGroupSelected from '../components/NoGroupSelected.vue'

const groupStore = useGroupStore()
const message = useMessage()

async function save() {
  try {
    await groupStore.saveSettings()
    message.success('入群昵称风控配置已保存')
  } catch (e: any) {
    message.error(e.message)
  }
}
</script>

<template>
  <div class="space-y-4">
    <h1 class="text-2xl font-bold text-slate-900">🚫 入群昵称风控</h1>
    <NoGroupSelected v-if="!groupStore.currentGroup" />

    <NCard v-else class="rounded-xl shadow-sm max-w-3xl">
      <NAlert type="warning" class="mb-4" :show-icon="false">
        ⚡ 新成员进群瞬间（触发入群验证前）优先执行昵称检测；一旦命中立即执行处置并中止后续验证与欢迎流程。
      </NAlert>
      <NForm label-placement="left" label-width="180">
        <NFormItem label="开启入群昵称风控">
          <NSwitch v-model:value="groupStore.currentGroup.settings.nickname_filter.enabled" />
        </NFormItem>
        <NFormItem label="禁止未设置 @username 账号">
          <NSwitch v-model:value="groupStore.currentGroup.settings.nickname_filter.block_no_username" />
        </NFormItem>
        <NFormItem label="禁止昵称包含网址链接">
          <NSwitch v-model:value="groupStore.currentGroup.settings.nickname_filter.block_links_in_name" />
        </NFormItem>
        <NFormItem label="昵称黑名单关键词">
          <NInput
            v-model:value="groupStore.currentGroup.settings.nickname_filter.block_keywords"
            placeholder="多个关键词用逗号分隔，例如：博彩,刷单,代开,官方客服"
          />
        </NFormItem>
        <NFormItem label="昵称拦截正则表达式">
          <NInput
            v-model:value="groupStore.currentGroup.settings.nickname_filter.block_regex"
            placeholder="可选，例如：(?i)(usdt|casino|vip[0-9]+)"
          />
        </NFormItem>
        <NFormItem label="命中后处置动作">
          <NSelect
            v-model:value="groupStore.currentGroup.settings.nickname_filter.action"
            :options="[
              { label: '移出群聊 (Kick，可改名后重进)', value: 'kick' },
              { label: '永久封禁 (Ban)', value: 'ban' },
              { label: '静默禁言 (Mute)', value: 'mute' },
            ]"
          />
        </NFormItem>
        <NButton type="primary" :loading="groupStore.saving" @click="save">💾 保存昵称风控配置</NButton>
      </NForm>
    </NCard>
  </div>
</template>
