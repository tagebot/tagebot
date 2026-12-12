<script setup lang="ts">
import TelegramEditor from './TelegramEditor.vue'
import { ref, onMounted, watch, nextTick } from 'vue'
import {
  NCard, NForm, NFormItem, NSwitch, NInput, NInputNumber, NSelect,
  NButton, NSpace, NTag, NEmpty, useMessage
} from 'naive-ui'
import { apiFetch } from '../api/client'
import ForceSubTargets from './ForceSubTargets.vue'

const props = defineProps<{
  groupId: string
  settings: any
}>()

const emit = defineEmits<{
  (e: 'save'): void
}>()

const message = useMessage()
const autoReplies = ref<any[]>([])
const editingAutoReplyId = ref<string | null>(null)
const autoReplyForm = ref<HTMLElement | null>(null)
let autoRepliesRequest = 0
const emptyReply = () => ({
  keyword: '',
  match_type: 'contains',
  reply_text: '',
  delete_trigger: false,
  delete_after_secs: 0,
  priority: 0,
})
const newReply = ref(emptyReply())

function ensureObjects() {
  const s = props.settings
  if (!s) return
  s.nickname_filter ??= { enabled: false, block_keywords: '', block_regex: '', block_no_username: false, block_links_in_name: false, action: 'kick' }
  s.valid_message ??= { min_chars: 2, exclude_commands: true, exclude_forwards: true, exclude_pure_emoji: true }
  s.force_sub ??= { enabled: false, required_chats: [], prompt_delete_secs: 30 }
  s.lang_whitelist ??= { enabled: false, allowed_scripts: ['zh', 'en', 'digit'], action: 'delete' }
  s.anti_flood ??= { enabled: false, window_secs: 10, max_messages: 6, max_text_length: 1500, action: 'mute', mute_seconds: 600 }
  s.report ??= { enabled: true, auto_delete_threshold: 3, admin_log_chat_id: null }
}
ensureObjects()

async function loadAutoReplies() {
  const request = ++autoRepliesRequest
  const groupId = props.groupId
  autoReplies.value = []
  if (!groupId) return
  try {
    const res = await apiFetch(`/api/groups/${groupId}/auto-replies`)
    if (request === autoRepliesRequest && props.groupId === groupId) autoReplies.value = res.rules || []
  } catch (e: any) {
    if (request === autoRepliesRequest && props.groupId === groupId) message.error(e.message || '加载自动回复失败')
  }
}

watch(() => props.groupId, () => {
  ensureObjects()
  resetAutoReplyForm()
  void loadAutoReplies()
}, { flush: 'sync' })
onMounted(loadAutoReplies)

function resetAutoReplyForm() {
  editingAutoReplyId.value = null
  newReply.value = emptyReply()
}

function editAutoReply(rule: any) {
  editingAutoReplyId.value = rule.id
  newReply.value = {
    keyword: rule.keyword,
    match_type: rule.match_type,
    reply_text: rule.reply_text,
    delete_trigger: Boolean(rule.delete_trigger),
    delete_after_secs: rule.delete_after_secs ?? 0,
    priority: rule.priority ?? 0,
  }
  void nextTick(() => autoReplyForm.value?.scrollIntoView({ behavior: 'smooth', block: 'start' }))
}

async function saveAutoReply() {
  const groupId = props.groupId
  if (!groupId || !newReply.value.keyword.trim() || !newReply.value.reply_text.trim()) return
  const ruleId = editingAutoReplyId.value
  try {
    await apiFetch(`/api/groups/${groupId}/auto-replies${ruleId ? `/${ruleId}` : ''}`, {
      method: ruleId ? 'PUT' : 'POST',
      body: JSON.stringify(newReply.value),
    })
    message.success(ruleId ? '自动回复规则已更新' : '自动回复规则已添加')
    if (props.groupId === groupId) {
      resetAutoReplyForm()
      await loadAutoReplies()
    }
  } catch (e: any) {
    message.error(e.message || '保存自动回复规则失败')
  }
}

async function deleteAutoReply(id: string) {
  try {
    await apiFetch(`/api/groups/${props.groupId}/auto-replies/${id}`, { method: 'DELETE' })
    message.success('已删除自动回复')
    if (editingAutoReplyId.value === id) resetAutoReplyForm()
    await loadAutoReplies()
  } catch (e: any) {
    message.error(e.message)
  }
}
</script>

<template>
  <div class="space-y-5 mt-2">
    <div class="grid grid-cols-1 lg:grid-cols-2 gap-4">
      <!-- M1-02 昵称过滤 & Anti-Raid -->
      <NCard title="🚫 入群昵称过滤 & Anti-Raid" size="small">
        <NForm label-placement="left" label-width="150">
          <NFormItem label="欢迎消息自动删除(秒)">
            <NInputNumber v-model:value="settings.welcome_delete_secs" :min="0" class="w-full" />
          </NFormItem>
          <NFormItem label="Anti-Raid 10秒阈值">
            <NInputNumber v-model:value="settings.anti_raid_threshold" :min="0" class="w-full" />
          </NFormItem>
          <NFormItem label="开启昵称过滤">
            <NSwitch v-model:value="settings.nickname_filter.enabled" />
          </NFormItem>
          <NFormItem label="禁止无用户名成员">
            <NSwitch v-model:value="settings.nickname_filter.block_no_username" />
          </NFormItem>
          <NFormItem label="禁止昵称含链接">
            <NSwitch v-model:value="settings.nickname_filter.block_links_in_name" />
          </NFormItem>
          <NFormItem label="昵称黑名单关键词">
            <NInput v-model:value="settings.nickname_filter.block_keywords" placeholder="逗号分隔，如：博彩,刷单" />
          </NFormItem>
          <NFormItem label="命中处置动作">
            <NSelect
              v-model:value="settings.nickname_filter.action"
              :options="[
                { label: '踢出 (Kick)', value: 'kick' },
                { label: '封禁 (Ban)', value: 'ban' },
                { label: '静默禁言 (Mute)', value: 'mute' },
              ]"
            />
          </NFormItem>
        </NForm>
      </NCard>

      <!-- M2-12 刷屏处理 & M2-06 语言白名单 -->
      <NCard title="⚡ 防刷屏 & 语言白名单" size="small">
        <NForm label-placement="left" label-width="150">
          <NFormItem label="开启高频防刷屏">
            <NSwitch v-model:value="settings.anti_flood.enabled" />
          </NFormItem>
          <NFormItem label="时间窗口(秒) / 上限条">
            <NSpace>
              <NInputNumber v-model:value="settings.anti_flood.window_secs" :min="2" class="w-24" />
              <NInputNumber v-model:value="settings.anti_flood.max_messages" :min="2" class="w-24" />
            </NSpace>
          </NFormItem>
          <NFormItem label="单条最大字数(0不限)">
            <NInputNumber v-model:value="settings.anti_flood.max_text_length" :min="0" class="w-full" />
          </NFormItem>
          <NFormItem label="刷屏处置 / 禁言秒数">
            <NSpace>
              <NSelect
                v-model:value="settings.anti_flood.action"
                class="w-28"
                :options="[
                  { label: '禁言', value: 'mute' },
                  { label: '警告', value: 'warn' },
                  { label: '仅删除', value: 'delete' },
                  { label: '封禁', value: 'ban' },
                ]"
              />
              <NInputNumber v-model:value="settings.anti_flood.mute_seconds" :min="60" class="w-28" />
            </NSpace>
          </NFormItem>
          <NFormItem label="开启语言白名单">
            <NSwitch v-model:value="settings.lang_whitelist.enabled" />
          </NFormItem>
          <NFormItem label="允许语种">
            <NSelect
              v-model:value="settings.lang_whitelist.allowed_scripts"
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
        </NForm>
      </NCard>

      <!-- M2-01 有效发言 & M2-02 群聊举报 -->
      <NCard title="✅ 有效发言判定 & 群聊举报" size="small">
        <NForm label-placement="left" label-width="150">
          <NFormItem label="有效发言最少字数">
            <NInputNumber v-model:value="settings.valid_message.min_chars" :min="1" class="w-full" />
          </NFormItem>
          <NFormItem label="排除命令 / 转发 / 纯表情">
            <NSpace>
              <NSwitch v-model:value="settings.valid_message.exclude_commands"><template #checked>排命令</template><template #unchecked>含命令</template></NSwitch>
              <NSwitch v-model:value="settings.valid_message.exclude_forwards"><template #checked>排转发</template><template #unchecked>含转发</template></NSwitch>
              <NSwitch v-model:value="settings.valid_message.exclude_pure_emoji"><template #checked>排表情</template><template #unchecked>含表情</template></NSwitch>
            </NSpace>
          </NFormItem>
          <NFormItem label="开启 /report 举报">
            <NSwitch v-model:value="settings.report.enabled" />
          </NFormItem>
          <NFormItem label="累计 N 人举报自动删">
            <NInputNumber v-model:value="settings.report.auto_delete_threshold" :min="0" class="w-full" />
          </NFormItem>
          <NFormItem label="管理日志群 Chat ID">
            <NInputNumber v-model:value="settings.report.admin_log_chat_id" clearable :show-button="false" class="w-full" />
          </NFormItem>
        </NForm>
      </NCard>

      <!-- M2-05 强制关注 -->
      <NCard title="🔒 发言强制关注频道/群组" size="small">
        <NForm label-placement="left" label-width="150">
          <NFormItem label="开启发言强制关注">
            <NSwitch v-model:value="settings.force_sub.enabled" />
          </NFormItem>
          <NFormItem label="提示消息自毁(秒)">
            <NInputNumber v-model:value="settings.force_sub.prompt_delete_secs" :min="0" class="w-full" />
          </NFormItem>
        </NForm>
        <ForceSubTargets :group-id="groupId" :chats="settings.force_sub.required_chats" class="mt-2" />
      </NCard>
    </div>

    <NSpace justify="end">
      <NButton type="primary" @click="emit('save')">💾 保存全部流水线风控配置</NButton>
    </NSpace>

    <!-- M3-03 关键词自动回复 -->
    <NCard title="💬 关键词自动回复规则" size="small">
      <div ref="autoReplyForm" class="grid grid-cols-1 md:grid-cols-12 gap-2 mb-3">
        <NInput v-model:value="newReply.keyword" placeholder="触发关键词/正则" class="md:col-span-3" size="small" />
        <NSelect
          v-model:value="newReply.match_type"
          class="md:col-span-2"
          size="small"
          :options="[
            { label: '包含', value: 'contains' },
            { label: '精准', value: 'exact' },
            { label: '前缀', value: 'prefix' },
            { label: '正则', value: 'regex' },
          ]"
        />
        <TelegramEditor v-model:value="newReply.reply_text" placeholder="回复内容（支持 HTML 与 {user}/{group}）" class="md:col-span-5" />
        <NInputNumber v-model:value="newReply.delete_after_secs" placeholder="回复自毁秒" :min="0" class="md:col-span-2" size="small" />
        <NInputNumber v-model:value="newReply.priority" placeholder="优先级" class="md:col-span-2" size="small" />
        <NSpace class="md:col-span-5">
          <NSwitch v-model:value="newReply.delete_trigger" size="small"><template #checked>删原词</template><template #unchecked>留原词</template></NSwitch>
          <NButton type="primary" size="small" @click="saveAutoReply">{{ editingAutoReplyId ? '保存修改' : '添加' }}</NButton>
          <NButton v-if="editingAutoReplyId" size="small" @click="resetAutoReplyForm">取消</NButton>
        </NSpace>
      </div>
      <NEmpty v-if="autoReplies.length === 0" description="暂无自动回复规则" />
      <div v-else class="space-y-2">
        <div
          v-for="r in autoReplies"
          :key="r.id"
          class="flex items-center justify-between p-2.5 bg-slate-50 rounded-lg border border-slate-100 text-xs"
        >
          <div>
            <span class="font-bold">{{ r.keyword }}</span>
            <NTag size="tiny" class="ml-2">{{ r.match_type }}</NTag>
            <NTag v-if="r.delete_after_secs > 0" size="tiny" type="warning" class="ml-1">{{ r.delete_after_secs }}s 自毁</NTag>
            <div class="text-slate-600 mt-1">{{ r.reply_text }}</div>
          </div>
          <NSpace>
            <NButton size="tiny" quaternary @click="editAutoReply(r)">编辑</NButton>
            <NButton size="tiny" type="error" quaternary @click="deleteAutoReply(r.id)">删除</NButton>
          </NSpace>
        </div>
      </div>
    </NCard>
  </div>
</template>
