<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { NAlert, NButton, NCard, NInput, NInputNumber, NSpace, NSwitch, useMessage } from 'naive-ui'
import { apiFetch } from '../api/client'
import { useGroupStore } from '../stores/group'
import NoGroupSelected from '../components/NoGroupSelected.vue'
import { defaultPointsLevels, pointsLevelProgress, validatePointsLevels, type PointsLevel } from '../utils/pointsLevels'

const groupStore = useGroupStore()
const message = useMessage()
const levels = ref<PointsLevel[]>([])
const customTags = ref<Array<{ id: string; label: string }>>([])
const newCustomTagLabel = ref('')
const syncTags = ref(false)
type ContentRule = { text: boolean; stickers: boolean; photos: boolean; videos: boolean; links: boolean; documents: boolean; audio: boolean; voice: boolean; polls: boolean }
const defaultRule = (): ContentRule => ({ text: true, stickers: true, photos: true, videos: true, links: true, documents:true, audio:true, voice:true, polls:true })
const contentKinds = [{key:'text',label:'文字'}, {key:'stickers',label:'表情/表情包'}, {key:'photos',label:'图片'}, {key:'videos',label:'视频'}, {key:'links',label:'链接'}, {key:'documents',label:'文件'}, {key:'audio',label:'音频'}, {key:'voice',label:'语音'}, {key:'polls',label:'投票'}] as const
const contentEnabled = ref(false)
const contentNotice = ref('')
const contentNotices = ref<Record<string, string>>({})
const whitelistConfig = ref({ add: '加入白名单', remove: '移出白名单', added: '已将 {user} 加入等级权限白名单。', removed: '已将 {user} 移出等级权限白名单。' })
const contentRules = ref<ContentRule[]>([])
const saving = ref(false)
const samplePoints = ref<number | null>(188)
const validationError = computed(() => validatePointsLevels(levels.value))
const preview = computed(() => pointsLevelProgress(samplePoints.value || 0, levels.value))

watch(() => groupStore.currentGroup, (group) => {
  const configured = group?.settings?.points_levels
  levels.value = (configured?.length ? configured : defaultPointsLevels()).map((level: PointsLevel) => ({ ...level }))
  const cfg = group?.settings?.level_content_permissions
  contentEnabled.value = cfg?.enabled === true
  contentNotice.value = cfg?.notice ?? '{user}，当前等级为「{level}」，需要达到「{required_level}」才可以发送{type}。请继续提升等级！'
  contentNotices.value = { ...(cfg?.notices || {}) }
  whitelistConfig.value = { add: cfg?.whitelist_add_command ?? '加入白名单', remove: cfg?.whitelist_remove_command ?? '移出白名单', added: cfg?.whitelist_added_notice ?? '已将 {user} 加入等级权限白名单。', removed: cfg?.whitelist_removed_notice ?? '已将 {user} 移出等级权限白名单。' }
  contentRules.value = levels.value.map(level => ({ ...defaultRule(), ...(cfg?.rules || []).find((r: any) => r.min_points === level.min_points) }))
  customTags.value = (group?.settings?.custom_user_tags || []).map((tag: any) => ({
    ...tag,
  }))
  syncTags.value = group?.settings?.telegram_level_tags_enabled === true
}, { immediate: true })

function addLevel() {
  const previous = levels.value.at(-1)?.min_points || 0
  levels.value.push({ label: `等级${levels.value.length + 1}`, min_points: Math.min(Number.MAX_SAFE_INTEGER, previous + 100) })
  contentRules.value.push(defaultRule())
}

function removeLevel(index: number) { levels.value.splice(index, 1); contentRules.value.splice(index, 1) }
function resetLevels() { levels.value = defaultPointsLevels(); contentRules.value = levels.value.map(() => defaultRule()) }

const customTagError = computed(() => {
  if (customTags.value.length > 30) return '自定义标签最多 30 个'
  const labels = new Set<string>()
  const ids = new Set<string>()
  for (const tag of customTags.value) {
    const label = tag.label.trim()
    if (!tag.id || ids.has(tag.id)) return '标签标识重复，请刷新后重试'
    ids.add(tag.id)
    if (!label || label !== tag.label || [...label].length > 24 || labels.has(label.toLocaleLowerCase())) return '标签名称为 1 至 24 个字符且不能重复或有首尾空格'
    labels.add(label.toLocaleLowerCase())
  }
  return ''
})

function addCustomTag() {
  const label = newCustomTagLabel.value.trim()
  if (!label) { message.warning('请先输入标签名称'); return }
  if (customTags.value.some(tag => tag.label.toLocaleLowerCase() === label.toLocaleLowerCase())) { message.warning('该标签名称已存在'); return }
  if (customTags.value.length >= 30) { message.warning('自定义标签最多 30 个'); return }
  const id = `tag-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`
  customTags.value.push({ id, label })
  newCustomTagLabel.value = ''
}

async function save() {
  const group = groupStore.currentGroup
  if (!group || saving.value) return
  if (validationError.value || customTagError.value) { message.error(validationError.value || customTagError.value); return }
  if ([contentNotice.value, ...Object.values(contentNotices.value)].some(text => [...text].length > 500)) { message.error('等级权限提示词最多 500 字'); return }
  const settings = { ...group.settings, points_levels: levels.value.map(level => ({ ...level })), telegram_level_tags_enabled: syncTags.value, custom_user_tags: customTags.value.map(tag => ({ ...tag })), level_content_permissions: { enabled: contentEnabled.value, notice: contentNotice.value, notices: { ...contentNotices.value }, whitelist_add_command: whitelistConfig.value.add, whitelist_remove_command: whitelistConfig.value.remove, whitelist_added_notice: whitelistConfig.value.added, whitelist_removed_notice: whitelistConfig.value.removed, rules: levels.value.map((level, index) => ({ ...(contentRules.value[index] || defaultRule()), min_points: level.min_points })) } }
  saving.value = true
  try {
    const result = await apiFetch(`/api/groups/${group.id}/settings`, { method: 'PUT', body: JSON.stringify(settings) })
    if (groupStore.currentGroup?.id === group.id) groupStore.currentGroup.settings = settings
    if (result.warning) message.warning(result.warning)
    else message.success('群友等级规则已保存')
  } catch (error: any) {
    message.error(error.message || '保存失败，请重试')
  } finally { saving.value = false }
}
</script>

<template>
  <div class="space-y-4">
    <h1 class="text-2xl font-bold text-slate-900">🏷️ 群友标签级别管理</h1>
    <NoGroupSelected v-if="!groupStore.currentGroup" />
    <template v-else>
      <NCard title="等级标签与积分门槛" class="rounded-xl shadow-sm">
        <p class="mb-4 text-sm text-slate-600">每个群独立设置，按成员当前积分余额计算等级；积分增加可以升级，扣分或消费后也可能降级。规则保存后，签到和成员档案使用新等级。</p>
        <p class="mb-4 text-sm text-slate-600">群管理员可回复群友消息发送“加积分 50”或“扣积分 20”。多机器人群建议使用 /addpoints@机器人用户名 50、/removepoints@机器人用户名 20。</p>
        <div class="space-y-3">
          <div v-for="(level, index) in levels" :key="index" class="flex flex-wrap items-end gap-3 rounded-lg bg-slate-50 p-3">
            <span class="pb-2 text-sm text-slate-500">第 {{ index + 1 }} 级</span>
            <label class="min-w-40 flex-1 text-sm">等级标签
              <NInput v-model:value="level.label" :disabled="saving" placeholder="例如：青铜成员" :maxlength="16" />
            </label>
            <label class="min-w-40 flex-1 text-sm">最低积分
              <NInputNumber v-model:value="level.min_points" :disabled="saving || index === 0" :min="0" :max="Number.MAX_SAFE_INTEGER" :precision="0" />
            </label>
            <NButton :disabled="saving || index === 0" type="error" secondary @click="removeLevel(index)">移除</NButton>
            <div v-if="contentEnabled" class="flex w-full flex-wrap gap-4 text-sm">
              <label v-for="item in contentKinds" :key="item.key" class="flex items-center gap-2"><NSwitch v-model:value="contentRules[index][item.key]" :disabled="saving" />允许{{ item.label }}</label>
            </div>
          </div>
        </div>
        <NSpace class="mt-4">
          <NButton :disabled="saving || levels.length >= 30" @click="addLevel">添加等级</NButton>
          <NButton :disabled="saving" @click="resetLevels()">填入默认等级</NButton>
        </NSpace>
        <p class="mt-3 text-xs text-slate-500">首级从 0 分开始，门槛依次递增。最多 30 级；标签不重复、最多 16 字，不支持表情符号。</p>
        <NAlert v-if="validationError" type="warning" class="mt-3">{{ validationError }}</NAlert>
      </NCard>
      <NCard title="等级发言内容权限" class="rounded-xl shadow-sm">
        <label class="flex items-center gap-3"><NSwitch v-model:value="contentEnabled" :disabled="saving" />启用等级发言内容权限</label>
        <p class="mt-3 text-sm text-slate-600">启用后可在上方每个等级设置允许的内容；机器人发现违规消息后会删除并发送提示。管理员豁免，机器人需要删除消息权限。此规则不会覆盖 Telegram 原有个人禁言。</p>
        <p class="mt-2 text-sm text-slate-600">图片说明、视频说明和编辑后的消息也会检查；表情/表情包包括常见表情、贴纸和动画。提示词支持 {user}、{level}、{required_level}、{type}，留空不提示。</p>
        <NInput v-model:value="contentNotice" type="textarea" :maxlength="500" :disabled="saving" placeholder="请输入等级权限提示词" />
        <div v-if="contentEnabled" class="mt-4 grid grid-cols-1 gap-3 md:grid-cols-2">
          <label v-for="item in contentKinds" :key="item.key" class="text-sm">{{ item.label }}专用提示（留空使用通用提示）<NInput v-model:value="contentNotices[item.key]" type="textarea" :maxlength="500" :disabled="saving" :placeholder="`${item.label}提示词`" /></label>
        </div>
        <div v-if="contentEnabled" class="mt-5 space-y-3 border-t pt-4">
          <p class="text-sm text-slate-600">管理员回复群友消息发送以下指令，可添加或移除等级权限白名单。该名单只豁免等级内容限制，不影响其他风控；回复词支持 {user}，留空不回复。</p>
          <div class="grid grid-cols-1 gap-3 md:grid-cols-2">
            <label class="text-sm">添加指令<NInput v-model:value="whitelistConfig.add" :maxlength="32" :disabled="saving" /></label>
            <label class="text-sm">移除指令<NInput v-model:value="whitelistConfig.remove" :maxlength="32" :disabled="saving" /></label>
            <label class="text-sm">添加成功回复<NInput v-model:value="whitelistConfig.added" type="textarea" :maxlength="500" :disabled="saving" /></label>
            <label class="text-sm">移除成功回复<NInput v-model:value="whitelistConfig.removed" type="textarea" :maxlength="500" :disabled="saving" /></label>
          </div>
        </div>
      </NCard>
      <NCard title="Telegram 群成员标签" class="rounded-xl shadow-sm">
        <label class="flex items-center gap-3"><NSwitch v-model:value="syncTags" :disabled="saving" />将等级同步为 Telegram 成员标签</label>
        <p class="mt-3 text-sm text-slate-600">机器人需要管理员的“管理成员标签”权限（can_manage_tags）。成员有自定义标签时优先显示自定义标签，否则显示积分等级标签；多个自定义标签按下方配置顺序取第一个。管理员头衔和成员权限不变。</p>
        <p class="mt-2 text-sm text-slate-600">保存后由后台定时分批同步，Telegram 标签可能稍后更新；可在群成员档案中对单个成员立即同步并查看结果。</p>
        <p class="mt-2 text-xs text-slate-500">关闭后停止同步，已经写入 Telegram 的标签不会自动清除。</p>
      </NCard>
      <NCard title="群友自定义标签" class="rounded-xl shadow-sm">
        <p class="mb-4 text-sm text-slate-600">可按运营需要创建认证、车商认证等成员标签，并在“群成员档案库”中绑定具体成员。启用 Telegram 标签同步后，已绑定的自定义标签优先于积分等级；Telegram 标签最多 16 字且不支持表情。</p>
        <div class="mb-4 flex flex-wrap items-end gap-3">
          <label class="min-w-64 flex-1 text-sm">新标签名称
            <NInput v-model:value="newCustomTagLabel" :disabled="saving" placeholder="例如：认证用户、车商认证" :maxlength="24" @keyup.enter="addCustomTag" />
          </label>
          <NButton :disabled="saving || customTags.length >= 30" @click="addCustomTag">添加自定义标签</NButton>
        </div>
        <div v-if="customTags.length" class="space-y-2">
          <div v-for="tag in customTags" :key="tag.id" class="flex flex-wrap items-center gap-3 rounded-lg bg-slate-50 p-3">
            <NInput v-model:value="tag.label" :disabled="saving" :maxlength="24" class="min-w-52 flex-1" />
            <NButton type="error" secondary :disabled="saving" @click="customTags = customTags.filter(item => item.id !== tag.id)">删除标签</NButton>
          </div>
        </div>
        <p v-else class="text-sm text-slate-500">尚未创建自定义标签。</p>
        <NAlert v-if="customTagError" type="warning" class="mt-3">{{ customTagError }}</NAlert>
      </NCard>
      <NCard title="等级预览" class="rounded-xl shadow-sm">
        <label class="block max-w-xs text-sm">示例积分余额<NInputNumber v-model:value="samplePoints" :min="0" :max="Number.MAX_SAFE_INTEGER" :precision="0" /></label>
        <p v-if="!validationError" class="mt-3 font-medium">当前等级：{{ preview.label }} · {{ preview.next_label ? `距「${preview.next_label}」还需 ${preview.points_to_next} 分` : '已达到最高等级' }}</p>
        <p class="mt-2 text-xs text-slate-500">签到回复将展示当前积分、等级和升级所需积分。模板可使用 {rank}、{level}、{next_level}、{points_to_next}。</p>
      </NCard>
      <NButton type="primary" :loading="saving" :disabled="!!validationError || !!customTagError" @click="save">保存等级与标签设置</NButton>
    </template>
  </div>
</template>
