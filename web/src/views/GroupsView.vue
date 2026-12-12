<script setup lang="ts">
import TelegramEditor from '../components/TelegramEditor.vue'
import { computed, ref, onMounted, watch } from 'vue'
import {
  NAlert, NCard, NSelect, NTabs, NTabPane, NForm, NFormItem, NSwitch, NInput,
  NInputNumber, NButton, NSpace, NTag, NEmpty, useMessage
} from 'naive-ui'
import { apiFetch } from '../api/client'
import CheckinConfigPanel from '../components/CheckinConfigPanel.vue'
import LotteryConfigPanel from '../components/LotteryConfigPanel.vue'
import PipelineConfigPanel from '../components/PipelineConfigPanel.vue'
import EngagementConfigPanel from '../components/EngagementConfigPanel.vue'
import GroupBotCommandsPanel from '../components/GroupBotCommandsPanel.vue'

const message = useMessage()
const groups = ref<any[]>([])
const bots = ref<any[]>([])
const selectedGroupId = ref<string | null>(null)
const currentGroup = ref<any>(null)
const filters = ref<any[]>([])
const invites = ref<any[]>([])
const newFilter = ref({
  name: '',
  pattern: '',
  is_regex: false,
  action: 'delete',
  mute_seconds: 3600,
  reply_text: '',
})
const broadcast = ref({
  bot_id: '',
  content: '',
  parse_mode: 'HTML',
  target_group_ids: [] as string[],
  topic_id: null as number | null,
})
const broadcastGroups = computed(() => groups.value.filter(g => g.bot_id === broadcast.value.bot_id))
const broadcastSending = ref(false)
const broadcastTesting = ref(false)
const broadcastResults = ref<any[]>([])
const broadcastResultIsTest = ref(false)

watch(() => broadcast.value.bot_id, () => {
  const allowed = new Set(broadcastGroups.value.map(g => g.id))
  broadcast.value.target_group_ids = broadcast.value.target_group_ids.filter(id => allowed.has(id))
})

async function loadInit() {
  try {
    const [gRes, bRes] = await Promise.all([apiFetch('/api/groups'), apiFetch('/api/bots')])
    groups.value = gRes.groups || []
    bots.value = bRes.bots || []
    if (groups.value.length > 0 && !selectedGroupId.value) {
      selectedGroupId.value = groups.value[0].id
    }
    if (bots.value.length > 0 && !broadcast.value.bot_id) {
      broadcast.value.bot_id = bots.value[0].id
    }
  } catch (e: any) {
    message.error(e.message)
  }
}

async function loadGroupDetail(gid: string) {
  try {
    const [gRes, fRes, iRes] = await Promise.all([
      apiFetch(`/api/groups/${gid}`),
      apiFetch(`/api/groups/${gid}/filters`),
      apiFetch(`/api/groups/${gid}/invites`),
    ])
    currentGroup.value = gRes.group
    filters.value = fRes.rules || []
    invites.value = iRes.invites || []
  } catch (e: any) {
    message.error(e.message)
  }
}

function exportInvitesCsv() {
  const header = 'CreatorName,CreatorTGID,InviteURL,UsesCount,RequireApproval\n'
  const rows = invites.value
    .map((i) => `"${(i.creator_name || '').replace(/"/g, '""')}",${i.creator_tg_id},"${i.invite_url}",${i.uses_count},${i.creates_join_request}`)
    .join('\n')
  const blob = new Blob([header + rows], { type: 'text/csv;charset=utf-8;' })
  const url = URL.createObjectURL(blob)
  const a = document.createElement('a')
  a.href = url
  a.download = `invites_${selectedGroupId.value}.csv`
  a.click()
  URL.revokeObjectURL(url)
}

watch(selectedGroupId, (val) => {
  if (val) loadGroupDetail(val)
})

onMounted(loadInit)

async function saveSettings() {
  if (!currentGroup.value) return
  try {
    await apiFetch(`/api/groups/${currentGroup.value.id}/settings`, {
      method: 'PUT',
      body: JSON.stringify(currentGroup.value.settings),
    })
    message.success('群组配置已保存')
  } catch (e: any) {
    message.error(e.message)
  }
}

async function addFilter() {
  if (!selectedGroupId.value) return
  try {
    await apiFetch(`/api/groups/${selectedGroupId.value}/filters`, {
      method: 'POST',
      body: JSON.stringify(newFilter.value),
    })
    message.success('过滤规则已添加')
    newFilter.value = { name: '', pattern: '', is_regex: false, action: 'delete', mute_seconds: 3600, reply_text: '' }
    await loadGroupDetail(selectedGroupId.value)
  } catch (e: any) {
    message.error(e.message)
  }
}

async function removeFilter(ruleId: string) {
  if (!selectedGroupId.value) return
  try {
    await apiFetch(`/api/groups/${selectedGroupId.value}/filters/${ruleId}`, { method: 'DELETE' })
    message.success('已删除规则')
    await loadGroupDetail(selectedGroupId.value)
  } catch (e: any) {
    message.error(e.message)
  }
}

async function sendBroadcast() {
  if (!broadcast.value.bot_id || broadcast.value.target_group_ids.length === 0 || !broadcast.value.content.trim()) {
    message.warning('请选择发送机器人、目标群组并填写广播内容')
    return
  }
  broadcastSending.value = true
  broadcastResultIsTest.value = false
  try {
    const res = await apiFetch('/api/broadcasts', {
      method: 'POST',
      body: JSON.stringify(broadcast.value),
    })
    broadcastResults.value = res.results || []
    if (res.broadcast.failed_count === 0) {
      message.success(`广播完成：成功 ${res.broadcast.sent_count} 个群`)
      broadcast.value.content = ''
    } else if (res.broadcast.sent_count > 0) {
      message.warning(`广播部分失败：成功 ${res.broadcast.sent_count} 个，失败 ${res.broadcast.failed_count} 个；请查看下方错误`)
    } else {
      message.error(`广播未发送成功：${res.broadcast.failed_count} 个目标失败；请查看下方错误`)
    }
  } catch (e: any) {
    message.error(e.message)
  } finally {
    broadcastSending.value = false
  }
}

async function testBroadcast() {
  const groupId = broadcast.value.target_group_ids[0]
  const target = broadcastGroups.value.find(g => g.id === groupId)
  if (!broadcast.value.bot_id || !target || !broadcast.value.content.trim()) {
    message.warning('请先选择机器人、至少一个目标群组并填写广播内容')
    return
  }
  broadcastTesting.value = true
  broadcastResultIsTest.value = true
  broadcastResults.value = []
  try {
    const res = await apiFetch('/api/broadcasts', {
      method: 'POST',
      body: JSON.stringify({ ...broadcast.value, target_group_ids: [groupId], test_only: true }),
    })
    broadcastResults.value = [{ title: target.title, success: true, warning: res.warning }]
    message.success(`测试消息已发送至「${target.title}」，正文未清空`)
  } catch (e: any) {
    broadcastResults.value = [{ title: target.title, success: false, error: e.message || '发送失败' }]
    message.error(e.message || '测试发送失败')
  } finally {
    broadcastTesting.value = false
  }
}
</script>

<template>
  <div class="space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <h1 class="text-2xl font-bold text-slate-900">🛡️ 群组与风控设置</h1>
      <NSelect
        v-model:value="selectedGroupId"
        class="w-72"
        placeholder="选择要管理的群组"
        :options="groups.map(g => ({ label: `${g.title} (${g.tg_chat_id})`, value: g.id }))"
      />
    </div>

    <div v-if="!currentGroup" class="bg-white rounded-xl p-12 shadow-sm">
      <NEmpty description="暂无已发现群组，请将机器人拉入群组并发送一条消息" />
    </div>

    <NCard v-else class="rounded-xl shadow-sm">
      <NTabs type="line" animated>
        <NTabPane name="bot_commands" tab="🤖 群内指令可见范围">
          <GroupBotCommandsPanel :group-id="currentGroup.id" />
        </NTabPane>
        <NTabPane name="verify" tab="🛡 入群验证与欢迎语">
          <NForm label-placement="left" label-width="160" class="max-w-2xl mt-2">
            <NFormItem label="开启入群人机验证">
              <NSwitch v-model:value="currentGroup.settings.verify_enabled" />
            </NFormItem>
            <NFormItem label="验证方式">
              <NSelect
                v-model:value="currentGroup.settings.verify_mode"
                :options="[
                  { label: '数学算术题（推荐）', value: 'math' },
                  { label: 'Emoji 图标识别', value: 'emoji' },
                  { label: '一键按钮验证', value: 'button' },
                ]"
              />
            </NFormItem>
            <NFormItem label="验证超时时间（秒）">
              <NInputNumber v-model:value="currentGroup.settings.verify_timeout_secs" :min="30" :max="600" />
            </NFormItem>
            <NFormItem label="最大错误次数">
              <NInputNumber v-model:value="currentGroup.settings.verify_max_attempts" :min="1" :max="10" />
            </NFormItem>
            <NFormItem label="清理入群系统提示">
              <NSwitch v-model:value="currentGroup.settings.delete_join_service_msg" />
            </NFormItem>
            <NFormItem label="欢迎语模板 (HTML)">
              <TelegramEditor
                v-model:value="currentGroup.settings.welcome_text"
                :rows="3"
                placeholder="支持变量：{user}、{group}"
              />
            </NFormItem>
            <NButton type="primary" @click="saveSettings">保存配置</NButton>
          </NForm>
        </NTabPane>

        <NTabPane name="checkin" tab="📅 签到系统高级配置">
          <CheckinConfigPanel :settings="currentGroup.settings" @save="saveSettings" />
        </NTabPane>

        <NTabPane name="lottery_cfg" tab="🎁 群组抽奖高级配置">
          <LotteryConfigPanel :settings="currentGroup.settings" @save="saveSettings" />
        </NTabPane>

        <NTabPane name="engagement" tab="🔥 互动玩法与积分生态">
          <EngagementConfigPanel :settings="currentGroup.settings" @save="saveSettings" />
        </NTabPane>

        <NTabPane name="points" tab="💎 发言积分、晒单与裂变">
          <NForm label-placement="left" label-width="180" class="max-w-2xl mt-2">
            <NFormItem label="开启群内发言积分">
              <NSwitch v-model:value="currentGroup.settings.msg_points_enabled" />
            </NFormItem>
            <NFormItem label="单次发言积分 / 冷却(秒)">
              <NSpace>
                <NInputNumber v-model:value="currentGroup.settings.msg_points_amount" :min="0" />
                <NInputNumber v-model:value="currentGroup.settings.msg_points_cooldown_secs" :min="5" />
              </NSpace>
            </NFormItem>
            <NFormItem label="每日发言积分上限">
              <NInputNumber v-model:value="currentGroup.settings.msg_points_daily_cap" :min="0" />
            </NFormItem>
            <NFormItem label="开启晒单/打卡关键词积分">
              <NSwitch v-model:value="currentGroup.settings.keyword_points_enabled" />
            </NFormItem>
            <NFormItem label="触发关键词（逗号分隔）">
              <NInput v-model:value="currentGroup.settings.keyword_points_list" placeholder="晒单,打卡,盈,损" />
            </NFormItem>
            <NFormItem label="关键词触发额外奖励积分">
              <NInputNumber v-model:value="currentGroup.settings.keyword_points_amount" :min="0" />
            </NFormItem>
            <p class="mb-3 text-sm text-slate-500">关键词奖励可单独开启，支持文字和媒体附文；与发言积分共用冷却和每日上限（上限为 0 时不发放），奖励直接到账，不自动发送群回复。</p>
            <NFormItem label="开启邀请裂变奖励">
              <NSwitch v-model:value="currentGroup.settings.referral_enabled" />
            </NFormItem>
            <NFormItem label="成功邀请奖励积分">
              <NInputNumber v-model:value="currentGroup.settings.referral_reward_points" :min="0" />
            </NFormItem>
            <NFormItem label="邀请链接需管理员审批入群">
              <NSwitch v-model:value="currentGroup.settings.invite_require_approval" />
            </NFormItem>
            <NButton type="primary" @click="saveSettings">保存配置</NButton>
          </NForm>

          <div class="border-t mt-6 pt-4 space-y-3">
            <div class="flex items-center justify-between">
              <div class="font-bold text-slate-800">🔗 专属邀请链接与裂变排行（共 {{ invites.length }} 条）</div>
              <NButton size="small" secondary :disabled="invites.length === 0" @click="exportInvitesCsv">导出 CSV</NButton>
            </div>
            <div v-if="invites.length === 0" class="text-xs text-slate-400">暂无邀请链接记录，群友可私聊群 bot 发送「邀请」生成。</div>
            <div v-else class="space-y-2">
              <div v-for="inv in invites" :key="inv.id" class="flex items-center justify-between p-2.5 bg-slate-50 rounded-lg text-xs">
                <div>
                  <span class="font-semibold">{{ inv.creator_name }}</span>
                  <span class="text-slate-400 ml-1">({{ inv.creator_tg_id }})</span>
                  <div class="font-mono text-indigo-600 mt-0.5">{{ inv.invite_url }}</div>
                </div>
                <NTag type="success" size="small">已邀 {{ inv.uses_count }} 人</NTag>
              </div>
            </div>
          </div>
        </NTabPane>

        <NTabPane name="pipeline" tab="⚡ 流水线风控与自动回复">
          <PipelineConfigPanel :group-id="currentGroup.id" :settings="currentGroup.settings" @save="saveSettings" />
        </NTabPane>

        <NTabPane name="mod" tab="⚔️ 敏感词过滤规则">
          <NForm label-placement="left" label-width="180" class="max-w-2xl mt-2 mb-6">
            <NFormItem label="禁止发送外链">
              <NSwitch v-model:value="currentGroup.settings.block_links" />
            </NFormItem>
            <NFormItem label="禁止转发外部消息">
              <NSwitch v-model:value="currentGroup.settings.block_forwards" />
            </NFormItem>
            <NFormItem label="阶梯处罚（禁言 / 封禁警告数）">
              <NSpace>
                <NInputNumber v-model:value="currentGroup.settings.warn_mute_threshold" :min="1" />
                <NInputNumber v-model:value="currentGroup.settings.warn_ban_threshold" :min="1" />
              </NSpace>
            </NFormItem>
            <NButton type="primary" @click="saveSettings">保存风控配置</NButton>
          </NForm>

          <div class="border-t pt-4 space-y-4">
            <div class="font-bold text-slate-800">自定义关键词 / 正则过滤规则</div>
            <div class="grid grid-cols-1 md:grid-cols-4 gap-2">
              <NInput v-model:value="newFilter.name" placeholder="规则名称" />
              <NInput v-model:value="newFilter.pattern" placeholder="关键词或正则表达式" />
              <NSelect
                v-model:value="newFilter.action"
                :options="[
                  { label: '仅删除', value: 'delete' },
                  { label: '删除并警告', value: 'warn' },
                  { label: '删除并禁言', value: 'mute' },
                  { label: '删除并踢出', value: 'kick' },
                  { label: '删除并封禁', value: 'ban' },
                ]"
              />
              <NSpace align="center">
                <NSwitch v-model:value="newFilter.is_regex">
                  <template #checked>正则</template>
                  <template #unchecked>词组</template>
                </NSwitch>
                <NButton type="primary" @click="addFilter">添加规则</NButton>
              </NSpace>
            </div>

            <div class="space-y-2">
              <div
                v-for="r in filters"
                :key="r.id"
                class="flex items-center justify-between p-3 bg-slate-50 rounded-lg border border-slate-100"
              >
                <div>
                  <span class="font-semibold">{{ r.name }}</span>
                  <NTag size="small" class="ml-2">{{ r.is_regex ? 'REGEX' : 'KEYWORD' }}</NTag>
                  <NTag size="small" type="warning" class="ml-1">{{ r.action }}</NTag>
                  <div class="text-xs text-slate-500 mt-1 font-mono">{{ r.pattern }}</div>
                </div>
                <NButton size="small" type="error" quaternary @click="removeFilter(r.id)">删除</NButton>
              </div>
            </div>
          </div>
        </NTabPane>

        <NTabPane name="broadcast" tab="📢 多群与话题广播">
          <NForm class="max-w-2xl mt-2">
            <NFormItem label="发送机器人">
              <NSelect
                v-model:value="broadcast.bot_id"
                :options="bots.map(b => ({ label: b.name, value: b.id }))"
              />
            </NFormItem>
            <NFormItem label="目标群组（支持多选）">
              <NSelect
                v-model:value="broadcast.target_group_ids"
                multiple
                :options="broadcastGroups.map(g => ({ label: g.title, value: g.id }))"
              />
            </NFormItem>
            <NFormItem label="Forum Topic ID（可选，留空发至主群）">
              <NInputNumber v-model:value="broadcast.topic_id" clearable :min="1" :precision="0" />
            </NFormItem>
            <NFormItem label="广播内容（支持 HTML 标签）">
              <TelegramEditor v-model:value="broadcast.content" :rows="4" placeholder="输入广播公告内容..." />
            </NFormItem>
            <p class="mb-3 text-xs text-slate-500">测试发送会向所选列表中的第一个群组发送一条实际消息，不写入广播记录。Topic ID 仅用于 Forum 群；普通群和频道会发送到主聊天。</p>
            <NSpace vertical class="w-full">
              <NButton block :loading="broadcastTesting" :disabled="broadcastSending" @click="testBroadcast">测试发送到首个所选群组</NButton>
              <NButton type="primary" block :loading="broadcastSending" :disabled="broadcastTesting" @click="sendBroadcast">立即发送多群广播</NButton>
            </NSpace>
          </NForm>
          <NAlert v-if="broadcastResults.length" :type="broadcastResults.every(r => r.success) ? 'success' : (broadcastResults.some(r => r.success) ? 'warning' : 'error')" :title="broadcastResultIsTest ? '测试发送结果' : '逐群发送结果'" class="mt-4">
            <div v-for="(result, index) in broadcastResults" :key="`${result.group_id || result.title}-${index}`" class="mb-1 break-words">
              <b>{{ result.title }}</b>：{{ result.success ? '发送成功' : (result.error || '发送失败') }}
              <span v-if="result.warning">（{{ result.warning }}）</span>
            </div>
          </NAlert>
        </NTabPane>
      </NTabs>
    </NCard>
  </div>
</template>
