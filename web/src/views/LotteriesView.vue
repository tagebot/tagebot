<script setup lang="ts">
import TelegramEditor from '../components/TelegramEditor.vue'
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import {
  NCard, NButton, NModal, NForm, NFormItem, NInput, NInputNumber, NSelect,
  NTag, NSpace, NEmpty, NTable, NDivider, NSwitch, NPopconfirm, NAlert, useMessage
} from 'naive-ui'
import { useRoute, useRouter } from 'vue-router'
import { apiFetch } from '../api/client'
import { useGroupStore } from '../stores/group'
import { useAuthStore } from '../stores/auth'
import { lotteryCommandError, normalizeLotteryCommand } from '../utils/lotteryCommand'

const message = useMessage()
const groupStore = useGroupStore()
const auth = useAuthStore()
const route = useRoute()
const router = useRouter()
const isCreateRoute = computed(() => route.name === 'lotteries-create')
const groups = ref<any[]>([])
const lotteries = ref<any[]>([])
const loadingLotteries = ref(false)
let lotteryRequest = 0
let entriesRequest = 0
const creating = ref(false)
const republishing = ref<string | null>(null)
const previewing = ref(false)
const showEntries = ref(false)
const entries = ref<any[]>([])
const entriesTitle = ref('')
const commandModal = ref({ show: false, id: '', title: '', command: '', cost_points: 0 })
const savingCommand = ref(false)
const quickTemplateKey = ref('basic_lottery_template')
const defaultDrawTemplate='🎉 <b>开奖结果：{title}</b>\n\n👥 参与人数：<b>{total}</b> 人 · 🏆 中奖人数：<b>{winnerCount}</b> 人\n\n{winnersList}\n{sponsorLine}\n\n📩 中奖者请私聊本群机器人发送「中奖码」获取 15 分钟有效核销码；过期后可重新获取。\n🤝 赞助商或群管理员请在本群回复机器人消息发送「核销 1234」，或使用 <code>/hx 1234</code>。'

// Post-creation prize management modal
const prizeModal = ref<{ show: boolean; lottery: any; name: string; quantity: number }>({
  show: false,
  lottery: null,
  name: '',
  quantity: 1,
})

const form = ref({
  group_id: '',
  title: '',
  description: '',
  prizes: [{ name: '', quantity: 1 }],
  cost_points: 0,
  min_points: 0,
  draw_type: 'count',
  max_participants: 20,
  draw_minutes: 60,
  conditions: {
    join_command: '',
    announcement_template: '',
    draw_announcement_template: '',
    require_service_feedback: false,
    use_group_silent_blacklist: true,
    silent_blacklist_user_ids: '',
    lottery_mode: 'basic',
    min_join_days: 0,
    min_messages: 0,
    min_continuous_speech: 0,
    min_checkins: 0,
    min_invites: 0,
    require_username: false,
    forbid_admins: false,
    recheck_on_draw: true,
    min_participants_to_draw: 0,
    sponsor: '',
    required_chats: [] as Array<{ chat_id: number | null; title: string; invite_link: string }>,
  },
})
const selectedTarget = computed(() => groups.value.find(g => g.id === form.value.group_id && g.is_active))
watch(
  () => [selectedTarget.value?.id, selectedTarget.value?.settings?.lottery?.silent_blacklist_enabled],
  ([groupId, enabled]) => {
    if (groupId) form.value.conditions.use_group_silent_blacklist = Boolean(enabled)
  },
)
const quickTemplateOptions = [
  { label: '基础抽奖模板', value: 'basic_lottery_template' },
  { label: '任务抽奖模板', value: 'task_lottery_template' },
  { label: '积分抽奖模板', value: 'points_lottery_template' },
  { label: '乐透抽奖模板', value: 'lotto_lottery_template' },
  { label: '发言抽奖模板', value: 'speech_lottery_template' },
]

function applyGroupLotteryDefaults() {
  const cfg = selectedTarget.value?.settings?.lottery || {}
  form.value.conditions.sponsor = cfg.default_sponsor || ''
  form.value.min_points = Number(cfg.default_min_points || 0)
  form.value.conditions.min_continuous_speech = Number(cfg.default_continuous_speech || 0)
  form.value.conditions.use_group_silent_blacklist = Boolean(cfg.silent_blacklist_enabled)
  message.success('已套用本群默认赞助商、积分门槛和黑名单开关，可继续调整')
}

function applyActivityTemplate() {
  const cfg = selectedTarget.value?.settings?.lottery || {}
  const template = String(cfg[quickTemplateKey.value] || '')
  if (!template.trim()) { message.warning('本群尚未配置此模板'); return }
  form.value.conditions.announcement_template = template
  message.success('已套用群组模板，可在下方继续编辑')
}

function applyDrawTemplate() {
  const template = String(selectedTarget.value?.settings?.lottery?.draw_result_template || '').trim()
  form.value.conditions.draw_announcement_template = template || defaultDrawTemplate
  message.success('已套用开奖公告模板，可在下方继续编辑')
}

function importGroupBlacklist() {
  const ids = String(selectedTarget.value?.settings?.lottery?.silent_blacklist_user_ids || '')
  if (!ids.trim()) { message.warning('本群尚未配置黑名单用户 ID'); return }
  form.value.conditions.silent_blacklist_user_ids = ids
  message.success('已复制群级名单到本场，可编辑本场名单')
}

watch(() => form.value.conditions.lottery_mode, (mode) => {
  const templateByMode: Record<string, string> = {
    basic: 'basic_lottery_template', task: 'task_lottery_template', points: 'points_lottery_template',
    lotto: 'lotto_lottery_template', speech: 'speech_lottery_template', speech_rank: 'speech_lottery_template',
    invite_rank: 'basic_lottery_template',
  }
  quickTemplateKey.value = templateByMode[mode] || 'basic_lottery_template'
})

function openCreate() {
  const selectedGroupId = groups.value.some(g => g.id === groupStore.currentGroupId && g.is_active)
    ? groupStore.currentGroupId : ''
  form.value = {
    group_id: selectedGroupId,
    title: '',
    description: '',
    prizes: [{ name: '', quantity: 1 }],
    cost_points: 0,
    min_points: 0,
    draw_type: 'count',
    max_participants: 20,
    draw_minutes: 60,
    conditions: {
      join_command: '', announcement_template: '', draw_announcement_template: '', lottery_mode: 'basic', require_service_feedback: false,
      use_group_silent_blacklist: true, silent_blacklist_user_ids: '',
      min_join_days: 0, min_messages: 0, min_continuous_speech: 0, min_checkins: 0, min_invites: 0,
      require_username: false, forbid_admins: false, recheck_on_draw: true, min_participants_to_draw: 0,
      sponsor: '', required_chats: [],
    },
  }
  void router.push('/lotteries/create')
}

function validTarget() {
  if (!selectedTarget.value) {
    message.error('请选择有效的目标群组后再继续')
    return false
  }
  return true
}

async function loadAll() {
  const request = ++lotteryRequest
  const groupId = groupStore.currentGroupId
  if (!groupId) {
    lotteries.value = []
    loadingLotteries.value = true
    try {
      const gRes = await apiFetch('/api/groups')
      if (request === lotteryRequest && !groupStore.currentGroupId) {
        groups.value = (gRes.groups || []).filter((g: any) => g.chat_type !== 'channel')
      }
    } catch (e: any) {
      if (request === lotteryRequest && !groupStore.currentGroupId) message.error(e.message)
    } finally {
      if (request === lotteryRequest) loadingLotteries.value = false
    }
    return
  }
  loadingLotteries.value = true
  try {
    const [gRes, lRes] = await Promise.all([apiFetch('/api/groups'), apiFetch(`/api/lotteries?group_id=${encodeURIComponent(groupId)}`)])
    if (request !== lotteryRequest || groupStore.currentGroupId !== groupId) return
    groups.value = (gRes.groups || []).filter((g: any) => g.chat_type !== 'channel')
    const group = groups.value.find((g: any) => g.id === groupId)
    lotteries.value = (lRes.lotteries || []).filter((l: any) => l.group_id === groupId && group && l.bot_id === group.bot_id)
    if (prizeModal.value.show && prizeModal.value.lottery) {
      const updated = lotteries.value.find((l) => l.id === prizeModal.value.lottery.id)
      if (updated) prizeModal.value.lottery = updated
    }
  } catch (e: any) {
    if (request === lotteryRequest && groupStore.currentGroupId === groupId) message.error(e.message)
  } finally {
    if (request === lotteryRequest) loadingLotteries.value = false
  }
}

watch(() => groupStore.currentGroupId, () => {
  entriesRequest++
  lotteries.value = []
  entries.value = []
  showEntries.value = false
  commandModal.value.show = false
  prizeModal.value.show = false
  if (isCreateRoute.value && !form.value.group_id && groupStore.currentGroupId) {
    form.value.group_id = groupStore.currentGroupId
  }
  void loadAll()
}, { immediate: true, flush: 'sync' })
watch(isCreateRoute, (creatingRoute) => {
  if (creatingRoute && !form.value.group_id && groupStore.currentGroupId) {
    form.value.group_id = groupStore.currentGroupId
  }
})
onBeforeUnmount(() => { lotteryRequest++; entriesRequest++ })

function addInitialPrize() {
  form.value.prizes.push({ name: '', quantity: 1 })
}

function removeInitialPrize(idx: number) {
  if (form.value.prizes.length > 1) form.value.prizes.splice(idx, 1)
}

function addRequiredChat() {
  form.value.conditions.required_chats.push({ chat_id: null, title: '', invite_link: '' })
}

function removeRequiredChat(idx: number) {
  form.value.conditions.required_chats.splice(idx, 1)
}

function lotteryPayload() {
    const validPrizes = form.value.prizes.filter((p) => p.name.trim())
    const validChats = form.value.conditions.required_chats
      .filter((c) => c.chat_id !== null && c.chat_id !== 0)
      .map((c) => ({
        chat_id: Number(c.chat_id),
        title: c.title.trim(),
        invite_link: c.invite_link.trim(),
      }))

    const payload: any = {
      group_id: form.value.group_id,
      title: form.value.title,
      description: form.value.description,
      prizes: validPrizes,
      prize: validPrizes[0]?.name || '神秘大奖',
      winner_count: validPrizes.reduce((acc, p) => acc + p.quantity, 0) || 1,
      cost_points: form.value.cost_points,
      min_points: form.value.min_points,
      draw_type: form.value.draw_type,
      conditions: {
        join_command: normalizeLotteryCommand(form.value.conditions.join_command),
        announcement_template: form.value.conditions.announcement_template,
        draw_announcement_template: form.value.conditions.draw_announcement_template,
        require_service_feedback: form.value.conditions.require_service_feedback,
        use_group_silent_blacklist: form.value.conditions.use_group_silent_blacklist,
        silent_blacklist_user_ids: form.value.conditions.silent_blacklist_user_ids,
        lottery_mode: form.value.conditions.lottery_mode,
        min_join_days: form.value.conditions.min_join_days,
        min_messages: form.value.conditions.min_messages,
        min_continuous_speech: form.value.conditions.min_continuous_speech,
        min_checkins: form.value.conditions.min_checkins,
        min_invites: form.value.conditions.min_invites,
        require_username: form.value.conditions.require_username,
        forbid_admins: form.value.conditions.forbid_admins,
        recheck_on_draw: form.value.conditions.recheck_on_draw,
        min_participants_to_draw: form.value.conditions.min_participants_to_draw,
        sponsor: form.value.conditions.sponsor.trim(),
        required_chats: validChats,
      },
    }
    if (form.value.draw_type === 'count') {
      payload.max_participants = form.value.max_participants
    } else if (form.value.draw_type === 'time') {
      payload.draw_at = Math.floor(Date.now() / 1000) + form.value.draw_minutes * 60
    }
    return payload
}

async function previewLottery() {
  if (previewing.value) return
  if (!validTarget()) return
  const commandError = lotteryCommandError(form.value.conditions.join_command)
  if (commandError) { message.error(commandError); return }
  previewing.value = true
  try {
    const result = await apiFetch('/api/lotteries/preview', {
      method: 'POST', body: JSON.stringify(lotteryPayload()),
    })
    const recipient = result.recipient?.name || (result.recipient?.username ? `@${result.recipient.username}` : '当前群主')
    message.success(`活动卡片和开奖公告预览已私发给群主 ${recipient}`)
  } catch (e: any) { message.error(e.message || '发送预览失败') }
  finally { previewing.value = false }
}

async function createLottery() {
  if (creating.value) return
  if (!validTarget()) return
  const commandError = lotteryCommandError(form.value.conditions.join_command)
  if (commandError) { message.error(commandError); return }
  creating.value = true
  try {
    const result = await apiFetch('/api/lotteries', {
      method: 'POST',
      body: JSON.stringify(lotteryPayload()),
    })
    if (result.warning) {
      if ((result.lottery?.tg_message_id || 0) <= 0) {
        message.warning(`活动已保存，但群内卡片未发布：${result.warning}`)
      } else {
        message.warning(`活动卡片已发布，但后续处理出现问题：${result.warning}`)
      }
    } else {
      message.success(result.lottery?.group_id && result.lottery.group_id !== groupStore.currentGroupId
        ? '抽奖活动已发布到所选目标群，请切换到该群查看。' : '抽奖活动已创建并发布，可继续管理奖品。')
    }
    await router.replace('/lotteries/list')
    await loadAll()
  } catch (e: any) {
    message.error(e.message)
  } finally {
    creating.value = false
  }
}

async function republishLottery(id: string) {
  if (republishing.value) return
  republishing.value = id
  try {
    const result = await apiFetch(`/api/lotteries/${id}/publish`, { method: 'POST' })
    if (result.warning) message.warning(result.warning)
    else message.success('活动信息已发布并尝试置顶，群内消息会保留')
    await loadAll()
  } catch (e: any) {
    message.error(e.message || '发布活动信息失败')
  } finally {
    republishing.value = null
  }
}

async function deleteLottery(id: string) {
  try {
    await apiFetch(`/api/lotteries/${id}`, { method: 'DELETE' })
    message.success('抽奖记录已删除；积分余额和积分流水未改动')
    await loadAll()
  } catch (e: any) {
    message.error(e.message || '删除抽奖记录失败')
  }
}

function openCommandEditor(lottery: any) {
  commandModal.value = { show: true, id: lottery.id, title: lottery.title, command: lottery.conditions?.join_command || '', cost_points: lottery.cost_points || 0 }
}

async function saveJoinCommand() {
  if (savingCommand.value || !commandModal.value.id) return
  const commandError = lotteryCommandError(commandModal.value.command)
  if (commandError) { message.error(commandError); return }
  const id = commandModal.value.id
  savingCommand.value = true
  try {
    const result = await apiFetch(`/api/lotteries/${id}/join-command`, {
      method: 'PUT', body: JSON.stringify({ join_command: normalizeLotteryCommand(commandModal.value.command) }),
    })
    message.success('抽奖参与指令已保存')
    if (result.warning) message.warning(result.warning)
    commandModal.value.show = false
    await loadAll()
  } catch (error: any) { message.error(error.message || '保存参与指令失败') }
  finally { savingCommand.value = false }
}

function openPrizeManager(lottery: any) {
  prizeModal.value = { show: true, lottery, name: '', quantity: 1 }
}

async function addPrizeToLottery() {
  if (!prizeModal.value.lottery || !prizeModal.value.name.trim()) return
  try {
    await apiFetch(`/api/lotteries/${prizeModal.value.lottery.id}/prizes`, {
      method: 'POST',
      body: JSON.stringify({ name: prizeModal.value.name, quantity: prizeModal.value.quantity }),
    })
    message.success('奖品已追加并同步更新群内抽奖卡片！')
    prizeModal.value.name = ''
    prizeModal.value.quantity = 1
    await loadAll()
  } catch (e: any) {
    message.error(e.message)
  }
}

async function deletePrizeFromLottery(prizeId: string) {
  if (!prizeModal.value.lottery) return
  try {
    await apiFetch(`/api/lotteries/${prizeModal.value.lottery.id}/prizes/${prizeId}`, {
      method: 'DELETE',
    })
    message.success('奖品已移除')
    await loadAll()
  } catch (e: any) {
    message.error(e.message)
  }
}

async function drawNow(id: string) {
  try {
    const res = await apiFetch(`/api/lotteries/${id}/draw`, { method: 'POST' })
    message.success(`开奖完成！共产生 ${(res.winners || []).length} 位中奖者`)
    await loadAll()
  } catch (e: any) {
    message.error(e.message)
  }
}

async function cancelLottery(id: string) {
  try {
    await apiFetch(`/api/lotteries/${id}/cancel`, { method: 'POST' })
    message.success('抽奖已取消，消耗积分已自动退还')
    await loadAll()
  } catch (e: any) {
    message.error(e.message)
  }
}

async function viewEntries(id: string) {
  const groupId = groupStore.currentGroupId
  const request = lotteryRequest
  const entriesVersion = ++entriesRequest
  try {
    const res = await apiFetch(`/api/lotteries/${id}/entries`)
    const lottery = lotteries.value.find(l => l.id === id)
    if (entriesVersion !== entriesRequest || request !== lotteryRequest || groupStore.currentGroupId !== groupId || !lottery) return
    entries.value = res.entries || []
    entriesTitle.value = lottery.title
    showEntries.value = true
  } catch (e: any) {
    if (entriesVersion === entriesRequest && request === lotteryRequest && groupStore.currentGroupId === groupId) message.error(e.message)
  }
}
</script>

<template>
  <div class="space-y-4">
    <div v-if="!isCreateRoute" class="flex items-center justify-between">
      <h1 class="text-2xl font-bold text-slate-900">🎁 抽奖活动中心（多奖品 &amp; 条件风控）</h1>
      <NButton type="primary" :disabled="loadingLotteries" @click="openCreate">+ 新建抽奖活动</NButton>
    </div>

    <div v-if="!isCreateRoute && (!groupStore.currentGroupId || loadingLotteries || lotteries.length === 0)" class="bg-white rounded-xl p-12 shadow-sm">
      <NEmpty :description="!groupStore.currentGroupId ? '请先选择管理群组' : loadingLotteries ? '正在加载当前群抽奖活动' : '当前群组暂无抽奖活动'" />
    </div>

    <div v-else-if="!isCreateRoute" class="grid grid-cols-1 md:grid-cols-2 gap-4">
      <NCard v-for="l in lotteries" :key="l.id" class="rounded-xl shadow-sm">
        <div class="flex items-start justify-between mb-2">
          <div>
            <div class="text-lg font-bold text-slate-900">{{ l.title }}</div>
            <div class="text-xs text-slate-500">目标群组：{{ groups.find(g => g.id === l.group_id)?.title || '群组不可用' }} · 群号：{{ l.tg_chat_id }} · Bot：{{ groups.find(g => g.id === l.group_id)?.bot_username || groups.find(g => g.id === l.group_id)?.bot_name || '未知' }}</div>
            <div class="text-xs text-slate-500 mt-0.5">
              总名额：{{ l.winner_count }} 人 · 已参与：{{ l.participant_count }} 人
              <span v-if="l.draw_type === 'count'"> / 满 {{ l.max_participants }} 人开奖</span>
            </div>
          </div>
          <NTag
            :type="l.status === 'active' ? 'success' : l.status === 'drawn' ? 'info' : 'default'"
            size="small"
          >
            {{ l.status === 'active' ? '进行中' : l.status === 'drawn' ? '已开奖' : '已取消' }}
          </NTag>
          <NTag v-if="l.status === 'active' && (l.tg_message_id || 0) <= 0" size="small" type="error" class="ml-1">群内卡片未发布</NTag>
        </div>

        <!-- Prizes List -->
        <div class="bg-slate-50 rounded-lg p-2.5 mb-3 space-y-1 text-xs">
          <div class="font-semibold text-slate-700">🏆 奖品清单：</div>
          <template v-if="l.prizes && l.prizes.length > 0">
            <div v-for="(p, idx) in l.prizes" :key="p.id" class="text-indigo-700">
              {{ idx + 1 }}. {{ p.name }} × {{ p.quantity }} 名
            </div>
          </template>
          <div v-else class="text-indigo-700">1. {{ l.prize }} × {{ l.winner_count }} 名</div>
        </div>

        <!-- Participation Conditions -->
        <p class="mb-3 text-sm text-slate-600">群内参与指令：<code v-if="l.conditions?.join_command" class="font-semibold text-indigo-700">{{ l.conditions.join_command }}</code><span v-else>未设置（仍可点击抽奖按钮参与）</span></p>
        <div class="flex flex-wrap gap-1.5 mb-4">
          <NTag size="tiny" type="info">消耗 {{ l.cost_points }} 分</NTag>
          <NTag v-if="l.min_points > 0" size="tiny" type="warning">最低积分 ≥ {{ l.min_points }}</NTag>
          <NTag v-if="l.conditions?.min_join_days > 0" size="tiny" type="warning">
            入群 ≥ {{ l.conditions.min_join_days }} 天
          </NTag>
          <NTag v-if="l.conditions?.min_messages > 0" size="tiny" type="warning">
            发言 ≥ {{ l.conditions.min_messages }} 条
          </NTag>
          <NTag v-if="l.conditions?.min_checkins > 0" size="tiny" type="warning">
            签到 ≥ {{ l.conditions.min_checkins }} 次
          </NTag>
          <NTag v-if="l.conditions?.required_chats?.length > 0" size="tiny" type="error">
            需关注 {{ l.conditions.required_chats.length }} 个频道/群组
          </NTag>
        </div>

        <NSpace>
          <NButton v-if="l.status === 'active' && (l.tg_message_id || 0) <= 0" size="small" type="warning" :loading="republishing === l.id" @click="republishLottery(l.id)">重试发布活动信息</NButton>
          <NButton v-if="l.status === 'active'" size="small" secondary @click="openCommandEditor(l)">设置参与指令</NButton>
          <NButton v-if="l.status === 'active'" size="small" type="info" secondary @click="openPrizeManager(l)">
            🏆 追加/管理奖品
          </NButton>
          <NButton size="small" secondary @click="viewEntries(l.id)">参与名单</NButton>
          <NButton v-if="l.status === 'active'" size="small" type="primary" @click="drawNow(l.id)">
            立即开奖
          </NButton>
          <NButton v-if="l.status === 'active'" size="small" type="error" quaternary @click="cancelLottery(l.id)">
            取消并退分
          </NButton>
          <NPopconfirm v-if="auth.isSuperAdmin && l.status !== 'active'" @positive-click="deleteLottery(l.id)">
            <template #trigger>
              <NButton size="small" type="error" quaternary>删除记录</NButton>
            </template>
            删除该活动、奖品和报名记录？群内消息会保留，积分余额与积分流水不会改动。
          </NPopconfirm>
        </NSpace>
      </NCard>
    </div>

    <div v-else class="space-y-4">
      <div class="flex items-center justify-between">
        <h1 class="text-2xl font-bold text-slate-900">新建群抽奖活动</h1>
        <NButton secondary @click="router.push('/lotteries/list')">返回活动列表</NButton>
      </div>
      <NCard class="rounded-xl shadow-sm">
      <NForm>
        <div class="mb-4 rounded-lg bg-sky-50 p-3 text-sm text-sky-900">
          活动卡片发布后会保留在群内并自动尝试置顶。活动卡片和开奖公告预览会实时发送给当前群主；群主更换后，下次预览自动使用新群主。群主需先私聊机器人发送 /start。
        </div>
        <div class="grid grid-cols-1 md:grid-cols-2 gap-3">
          <NFormItem label="目标群组">
            <NSelect
              v-model:value="form.group_id"
              :options="groups.filter(g => g.is_active).map(g => ({ label: `${g.title} (${g.tg_chat_id}) · ${g.bot_username ? '@' + g.bot_username : (g.bot_name || '未知 Bot')}`, value: g.id }))"
              placeholder="请选择目标群组"
            />
          </NFormItem>
          <NFormItem label="活动标题">
            <NInput v-model:value="form.title" placeholder="例如：周年庆多轮大抽奖" />
          </NFormItem>
        </div>
        <p class="mb-4 text-sm text-slate-600">发布目标：{{ selectedTarget ? `${selectedTarget.title}（${selectedTarget.tg_chat_id}）` : '请选择目标群组' }}</p>
        <p v-if="selectedTarget" class="mb-4 text-sm text-slate-600">执行机器人：{{ selectedTarget.bot_username ? '@' + selectedTarget.bot_username : (selectedTarget.bot_name || '未知 Bot') }}</p>

        <NCard v-if="selectedTarget" title="⚡ 快速套用本群全局配置" size="small" class="mb-4 rounded-lg border border-sky-100">
          <div class="space-y-3">
            <div class="flex flex-wrap items-center gap-2">
              <NButton size="small" secondary @click="applyGroupLotteryDefaults">套用默认赞助商、积分门槛和黑名单开关</NButton>
              <NButton size="small" secondary @click="applyDrawTemplate">套用开奖公告模板</NButton>
            </div>
            <div class="grid grid-cols-1 md:grid-cols-[minmax(0,1fr)_auto] gap-2">
              <NSelect v-model:value="quickTemplateKey" :options="quickTemplateOptions" />
              <NButton secondary @click="applyActivityTemplate">套用活动消息模板</NButton>
            </div>
            <p class="text-xs text-slate-500">模板和默认值套用后会写入本场表单，支持继续编辑；留空的活动/开奖模板将继承目标群的全局模板。</p>
          </div>
        </NCard>

        <NFormItem label="活动说明（可选）">
          <NInput v-model:value="form.description" type="textarea" :rows="2" />
        </NFormItem>

        <NFormItem label="群内参与指令（可选）">
          <NInput v-model:value="form.conditions.join_command" placeholder="例如：参加周年庆 或 /join_event" />
        </NFormItem>
        <p class="mb-4 text-xs text-slate-500">群友发送完整指令即可参加本活动，首次报名消耗 {{ form.cost_points || 0 }} 积分，仍需满足参与条件；重复发送不会重复报名或扣费。留空仅保留按钮参与，同群进行中活动的指令不得重复，也不能占用签到、举报等现有命令。</p>

        <NDivider title-placement="left">🏆 初始奖品配置（创建后仍可继续追加）</NDivider>
        <div class="space-y-2 mb-4">
          <div v-for="(p, idx) in form.prizes" :key="idx" class="flex gap-2 items-center">
            <NInput v-model:value="p.name" placeholder="奖品名称（如：一等奖 Telegram Premium）" />
            <NInputNumber v-model:value="p.quantity" :min="1" class="w-32" />
            <NButton size="small" type="error" quaternary @click="removeInitialPrize(idx)">删</NButton>
          </div>
          <NButton size="small" dashed block @click="addInitialPrize">+ 添加一项奖品</NButton>
        </div>

        <NDivider title-placement="left">🎯 活动类型、开奖条件与赞助商</NDivider>
        <div class="grid grid-cols-1 md:grid-cols-2 gap-3">
          <NFormItem label="抽奖类型模板">
            <NSelect
              v-model:value="form.conditions.lottery_mode"
              :options="[
                { label: '1. 基础抽奖', value: 'basic' },
                { label: '2. 积分抽奖', value: 'points' },
                { label: '3. 乐透抽奖', value: 'lotto' },
                { label: '4. 发言次数抽奖', value: 'speech' },
                { label: '5. 任务抽奖', value: 'task' },
                { label: '6. 发言排行榜抽奖', value: 'speech_rank' },
                { label: '7. 邀请排行榜抽奖', value: 'invite_rank' },
              ]"
            />
          </NFormItem>
          <NFormItem label="开奖赞助商（用户名或 TG ID，可在开奖群核销）">
            <NInput v-model:value="form.conditions.sponsor" placeholder="例如：@SponsorName 或 123456789；核销需在本场开奖群操作" />
          </NFormItem>
        </div>
        <div class="grid grid-cols-1 md:grid-cols-3 gap-3">
          <NFormItem label="开奖模式">
            <NSelect
              v-model:value="form.draw_type"
              :options="[
                { label: '达到指定人数自动开奖', value: 'count' },
                { label: '定时自动开奖', value: 'time' },
                { label: '管理员手动开奖', value: 'manual' },
              ]"
            />
          </NFormItem>
          <NFormItem v-if="form.draw_type === 'count'" label="满多少人自动开奖">
            <NInputNumber v-model:value="form.max_participants" :min="1" class="w-full" />
          </NFormItem>
          <NFormItem v-if="form.draw_type === 'time'" label="多少分钟后开奖">
            <NInputNumber v-model:value="form.draw_minutes" :min="1" class="w-full" />
          </NFormItem>
          <NFormItem label="最低开奖人数要求（0=不限）">
            <NInputNumber v-model:value="form.conditions.min_participants_to_draw" :min="0" class="w-full" />
          </NFormItem>
        </div>

        <NDivider title-placement="left">🔒 群友参与基本条件（8 重门槛与防作弊）</NDivider>
        <div class="grid grid-cols-2 md:grid-cols-3 gap-2">
          <NFormItem label="消耗积分">
            <NInputNumber v-model:value="form.cost_points" :min="0" />
          </NFormItem>
          <NFormItem label="最低持有积分">
            <NInputNumber v-model:value="form.min_points" :min="0" />
          </NFormItem>
          <NFormItem label="最低入群天数">
            <NInputNumber v-model:value="form.conditions.min_join_days" :min="0" />
          </NFormItem>
          <NFormItem label="最低发言数">
            <NInputNumber v-model:value="form.conditions.min_messages" :min="0" />
          </NFormItem>
          <NFormItem label="连续发言天数（需启用发言火花）">
            <NInputNumber v-model:value="form.conditions.min_continuous_speech" :min="0" />
          </NFormItem>
          <NFormItem label="最低签到次数">
            <NInputNumber v-model:value="form.conditions.min_checkins" :min="0" />
          </NFormItem>
          <NFormItem label="最低邀请人数">
            <NInputNumber v-model:value="form.conditions.min_invites" :min="0" />
          </NFormItem>
        </div>
        <div class="flex flex-wrap gap-4 mb-4 text-xs">
          <NSpace align="center">
            <NSwitch v-model:value="form.conditions.require_username" />
            <span>必须设置用户名</span>
          </NSpace>
          <NSpace align="center">
            <NSwitch v-model:value="form.conditions.forbid_admins" />
            <span>禁止群管理员参与</span>
          </NSpace>
          <NSpace align="center">
            <NSwitch v-model:value="form.conditions.recheck_on_draw" />
            <span>开奖二次复检（退群/取关自动递补）</span>
          </NSpace>
          <NSpace align="center">
            <NSwitch v-model:value="form.conditions.require_service_feedback" :disabled="!selectedTarget?.settings?.service_feedback?.enabled" />
            <span>兑奖后要求中奖者提交服务体验报告</span>
          </NSpace>
        </div>
        <NAlert v-if="form.conditions.require_service_feedback && selectedTarget?.settings?.service_feedback?.enabled" class="mb-4" type="info">兑奖后将创建独立反馈任务；截止时间和逾期处理按“老师服务体验报告”后台设置执行。</NAlert>
        <NAlert v-else-if="!selectedTarget?.settings?.service_feedback?.enabled" class="mb-4" type="warning">如需此活动要求中奖者兑奖后反馈，请先在左侧“老师服务体验报告”中启用并配置该群策略。</NAlert>

        <NDivider title-placement="left">🛡 本场静默黑名单</NDivider>
        <div class="flex flex-wrap items-center justify-between gap-3 mb-2">
          <NSpace align="center">
            <NSwitch v-model:value="form.conditions.use_group_silent_blacklist" />
            <span class="text-sm">同时沿用本群全局静默黑名单</span>
          </NSpace>
          <NButton size="small" secondary :disabled="!selectedTarget" @click="importGroupBlacklist">导入群级黑名单到本场</NButton>
        </div>
        <NFormItem label="本场静默黑名单用户 ID">
          <NInput v-model:value="form.conditions.silent_blacklist_user_ids" type="textarea" :rows="2" placeholder="多个 Telegram User ID，用逗号、空格或换行分隔；本场独立生效，可编辑" />
        </NFormItem>
        <p class="mb-4 text-xs text-slate-500">开奖时会跳过本场名单中的用户；开启“沿用本群全局名单”后，还会合并群配置中的名单。导入操作会复制一份本场快照，因此后续可独立修改。</p>

        <div class="space-y-2 mb-4">
          <div class="text-xs font-semibold text-slate-600">必须关注的频道或指定群组（机器人需在目标频道/群中以校验成员）：</div>
          <div v-for="(c, idx) in form.conditions.required_chats" :key="idx" class="grid grid-cols-12 gap-2">
            <NInputNumber v-model:value="c.chat_id" placeholder="Chat ID (如 -100...)" class="col-span-4" :show-button="false" />
            <NInput v-model:value="c.title" placeholder="频道/群名称" class="col-span-3" />
            <NInput v-model:value="c.invite_link" placeholder="链接 https://t.me/..." class="col-span-4" />
            <NButton size="small" type="error" quaternary class="col-span-1" @click="removeRequiredChat(idx)">删</NButton>
          </div>
          <NButton size="small" dashed block @click="addRequiredChat">+ 添加必须关注的频道/群组</NButton>
        </div>

        <NDivider title-placement="left">📝 活动消息与私聊预览</NDivider>
        <NFormItem label="本活动消息模板（可选）">
          <TelegramEditor v-model:value="form.conditions.announcement_template" :rows="5" :maxlength="3000" placeholder="留空使用群组默认模板；支持 Telegram HTML 格式" />
        </NFormItem>
        <p class="mb-4 text-xs text-slate-500">可用变量：{title}、{desc}、{prizeList}、{conditions}、{drawRule}、{participants}、{sponsor}。报名指令说明会自动附加。</p>
        <NFormItem label="开奖后群内公告模板（可选）">
          <TelegramEditor v-model:value="form.conditions.draw_announcement_template" :rows="5" :maxlength="3000" placeholder="留空继承群组抽奖配置中的开奖消息模板；支持 Telegram HTML 格式" />
        </NFormItem>
        <p class="mb-3 text-xs text-slate-500">可用变量：{title}、{total}（参与人数）、{winnerCount}、{winnersList}、{sponsor}、{sponsorLine}。预览会发送活动卡片和一条含示例中奖者的开奖公告，不会创建活动或扣分。</p>
        <NButton block class="mb-3" :loading="previewing" :disabled="previewing || creating || !selectedTarget" @click="previewLottery">向当前群主发送活动卡片和开奖公告预览</NButton>
        <NButton type="primary" block size="large" :loading="creating" :disabled="creating || previewing" @click="createLottery">创建并发送到群组</NButton>
      </NForm>
      </NCard>
    </div>

    <NModal v-model:show="commandModal.show" preset="card" :title="`参与指令：${commandModal.title}`" class="max-w-md">
      <NForm>
        <NFormItem label="群内参与指令">
          <NInput v-model:value="commandModal.command" :disabled="savingCommand" placeholder="留空关闭文字指令参与" />
        </NFormItem>
        <p class="mb-4 text-sm text-slate-600">发送完整指令即参与此活动，首次报名消耗 {{ commandModal.cost_points }} 积分，重复发送不重复扣分；不会更改参与资格或已报名名单。留空关闭此入口，抽奖按钮仍可使用。</p>
        <p class="mb-4 text-xs text-slate-500">最多 32 字，不含空格或 @。文字指令支持文字、数字、下划线；/ 指令仅支持英文字母、数字与下划线。不得与同群签到、举报、查询或其他进行中抽奖命令重复。</p>
        <NButton type="primary" block :loading="savingCommand" :disabled="savingCommand" @click="saveJoinCommand">保存参与指令</NButton>
      </NForm>
    </NModal>

    <!-- Post-Creation Prize Manager Modal -->
    <NModal v-model:show="prizeModal.show" preset="card" :title="`🏆 管理奖品：${prizeModal.lottery?.title || ''}`" class="max-w-lg">
      <div class="space-y-3">
        <div class="space-y-2">
          <div
            v-for="p in prizeModal.lottery?.prizes || []"
            :key="p.id"
            class="flex items-center justify-between p-2.5 bg-slate-50 rounded-lg border border-slate-100"
          >
            <div class="font-medium">{{ p.name }} <NTag size="small" type="info" class="ml-1">× {{ p.quantity }} 名</NTag></div>
            <NButton size="tiny" type="error" quaternary @click="deletePrizeFromLottery(p.id)">移除</NButton>
          </div>
        </div>
        <NDivider>追加新奖品</NDivider>
        <div class="flex gap-2">
          <NInput v-model:value="prizeModal.name" placeholder="新增奖品名称" />
          <NInputNumber v-model:value="prizeModal.quantity" :min="1" class="w-28" />
          <NButton type="primary" @click="addPrizeToLottery">追加</NButton>
        </div>
      </div>
    </NModal>

    <!-- Entries Modal -->
    <NModal v-model:show="showEntries" preset="card" :title="`抽奖参与与中奖名单：${entriesTitle}`" class="max-w-2xl">
      <NTable size="small" :bordered="false">
        <thead>
          <tr>
            <th>用户</th>
            <th>Telegram ID</th>
            <th>状态 / 获得奖品</th>
            <th>中奖兑换码 / 核销状态</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="e in entries" :key="e.id">
            <td>{{ e.display_name }} {{ e.username ? `(@${e.username})` : '' }}</td>
            <td class="font-mono text-xs">{{ e.tg_user_id }}</td>
            <td>
              <NTag v-if="e.is_winner" type="success" size="small">
                🏆 中奖：{{ e.prize_name || '奖品' }}
              </NTag>
              <NTag v-else size="small">已参与</NTag>
            </td>
            <td class="font-mono text-xs">
              <template v-if="e.redeem_code">
                <span>{{ e.redeem_code }}</span>
                <NTag :type="e.redeem_status === 'used' ? 'success' : 'warning'" size="tiny" class="ml-1">
                  {{ e.redeem_status === 'used' ? `已核销(${e.redeemed_by})` : '待核销' }}
                </NTag>
              </template>
              <span v-else>-</span>
            </td>
          </tr>
        </tbody>
      </NTable>
    </NModal>
  </div>
</template>
