<script setup lang="ts">
import { NCard, NForm, NFormItem, NSwitch, NInputNumber, NSelect, NInput, NButton, NSpace, useMessage } from 'naive-ui'
import { useGroupStore } from '../stores/group'
import NoGroupSelected from '../components/NoGroupSelected.vue'

const groupStore = useGroupStore()
const message = useMessage()

function addForceSubChat() {
  groupStore.currentGroup.settings.force_sub.required_chats.push({ chat_id: null, title: '', invite_link: '' })
}
function removeForceSubChat(idx: number) {
  groupStore.currentGroup.settings.force_sub.required_chats.splice(idx, 1)
}

async function save() {
  try {
    await groupStore.saveSettings()
    message.success('防刷屏·强关注·语种风控配置已保存')
  } catch (e: any) {
    message.error(e.message)
  }
}
</script>

<template>
  <div class="space-y-4">
    <h1 class="text-2xl font-bold text-slate-900">⚡ 防刷屏·强制关注·语种管控</h1>
    <NoGroupSelected v-if="!groupStore.currentGroup" />

    <template v-else>
      <div class="grid grid-cols-1 lg:grid-cols-2 gap-4">
        <NCard title="⚡ 高频防刷屏与外链/转发锁" class="rounded-xl shadow-sm">
          <NForm label-placement="left" label-width="160">
            <NFormItem label="禁止群内发送外部链接">
              <NSwitch v-model:value="groupStore.currentGroup.settings.block_links" />
            </NFormItem>
            <NFormItem label="禁止转发外部频道/消息">
              <NSwitch v-model:value="groupStore.currentGroup.settings.block_forwards" />
            </NFormItem>
            <NFormItem label="开启滑动窗口防刷屏">
              <NSwitch v-model:value="groupStore.currentGroup.settings.anti_flood.enabled" />
            </NFormItem>
            <NFormItem label="检测窗口(秒) / 最大条数">
              <NSpace>
                <NInputNumber v-model:value="groupStore.currentGroup.settings.anti_flood.window_secs" :min="2" class="w-28" />
                <NInputNumber v-model:value="groupStore.currentGroup.settings.anti_flood.max_messages" :min="2" class="w-28" />
              </NSpace>
            </NFormItem>
            <NFormItem label="单条消息最大字符限制">
              <NInputNumber v-model:value="groupStore.currentGroup.settings.anti_flood.max_text_length" :min="0" class="w-full" />
            </NFormItem>
            <NFormItem label="触发动作 / 禁言秒数">
              <NSpace>
                <NSelect
                  v-model:value="groupStore.currentGroup.settings.anti_flood.action"
                  class="w-32"
                  :options="[
                    { label: '禁言', value: 'mute' },
                    { label: '警告', value: 'warn' },
                    { label: '仅删消息', value: 'delete' },
                    { label: '封禁', value: 'ban' },
                  ]"
                />
                <NInputNumber v-model:value="groupStore.currentGroup.settings.anti_flood.mute_seconds" :min="60" class="w-32" />
              </NSpace>
            </NFormItem>
          </NForm>
        </NCard>

        <NCard title="🌍 语言白名单" class="rounded-xl shadow-sm">
          <NForm label-placement="left" label-width="160">
            <NFormItem label="开启语种白名单">
              <NSwitch v-model:value="groupStore.currentGroup.settings.lang_whitelist.enabled" />
            </NFormItem>
            <NFormItem label="允许发言的语种">
              <NSelect
                v-model:value="groupStore.currentGroup.settings.lang_whitelist.allowed_scripts"
                multiple
                :options="[
                  { label: '中文 (zh)', value: 'zh' },
                  { label: '英文 (en)', value: 'en' },
                  { label: '数字 (digit)', value: 'digit' },
                  { label: '日文 (ja)', value: 'ja' },
                  { label: '韩文 (ko)', value: 'ko' },
                ]"
              />
            </NFormItem>
            <NFormItem label="违规处置动作">
              <NSelect
                v-model:value="groupStore.currentGroup.settings.lang_whitelist.action"
                :options="[
                  { label: '删除消息', value: 'delete' },
                  { label: '删除并警告', value: 'warn' },
                  { label: '删除并禁言10分钟', value: 'mute' },
                ]"
              />
            </NFormItem>
          </NForm>
        </NCard>
      </div>

      <NCard title="🔒 发言强制关注指定频道/群组" class="rounded-xl shadow-sm">
        <NForm label-placement="left" label-width="180" class="max-w-xl">
          <NFormItem label="开启发言前强制关注校验">
            <NSwitch v-model:value="groupStore.currentGroup.settings.force_sub.enabled" />
          </NFormItem>
          <NFormItem label="拦截提示消息自毁(秒)">
            <NInputNumber v-model:value="groupStore.currentGroup.settings.force_sub.prompt_delete_secs" :min="0" />
          </NFormItem>
        </NForm>
        <div class="space-y-2 max-w-3xl">
          <div v-for="(c, idx) in groupStore.currentGroup.settings.force_sub.required_chats" :key="idx" class="grid grid-cols-12 gap-2">
            <NInputNumber v-model:value="c.chat_id" placeholder="频道/群 ID (-100...)" class="col-span-4" :show-button="false" />
            <NInput v-model:value="c.title" placeholder="显示名称" class="col-span-3" />
            <NInput v-model:value="c.invite_link" placeholder="关注链接 https://t.me/..." class="col-span-4" />
            <NButton size="small" type="error" quaternary class="col-span-1" @click="removeForceSubChat(idx)">删</NButton>
          </div>
          <NButton size="small" dashed block @click="addForceSubChat">+ 添加强制关注频道/群组</NButton>
        </div>
      </NCard>

      <NSpace justify="end">
        <NButton type="primary" size="large" :loading="groupStore.saving" @click="save">💾 保存全部风控配置</NButton>
      </NSpace>
    </template>
  </div>
</template>
