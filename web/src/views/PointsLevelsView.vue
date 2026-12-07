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
const saving = ref(false)
const samplePoints = ref<number | null>(188)
const validationError = computed(() => validatePointsLevels(levels.value))
const preview = computed(() => pointsLevelProgress(samplePoints.value || 0, levels.value))

watch(() => groupStore.currentGroup, (group) => {
  const configured = group?.settings?.points_levels
  levels.value = (configured?.length ? configured : defaultPointsLevels()).map((level: PointsLevel) => ({ ...level }))
  customTags.value = (group?.settings?.custom_user_tags || []).map((tag: any) => ({
    ...tag,
  }))
  syncTags.value = group?.settings?.telegram_level_tags_enabled === true
}, { immediate: true })

function addLevel() {
  const previous = levels.value.at(-1)?.min_points || 0
  levels.value.push({ label: `等级${levels.value.length + 1}`, min_points: Math.min(Number.MAX_SAFE_INTEGER, previous + 100) })
}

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
  const settings = { ...group.settings, points_levels: levels.value.map(level => ({ ...level })), telegram_level_tags_enabled: syncTags.value, custom_user_tags: customTags.value.map(tag => ({ ...tag })) }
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
            <NButton :disabled="saving || index === 0" type="error" secondary @click="levels.splice(index, 1)">移除</NButton>
          </div>
        </div>
        <NSpace class="mt-4">
          <NButton :disabled="saving || levels.length >= 30" @click="addLevel">添加等级</NButton>
          <NButton :disabled="saving" @click="levels = defaultPointsLevels()">填入默认等级</NButton>
        </NSpace>
        <p class="mt-3 text-xs text-slate-500">首级从 0 分开始，门槛依次递增。最多 30 级；标签不重复、最多 16 字，不支持表情符号。</p>
        <NAlert v-if="validationError" type="warning" class="mt-3">{{ validationError }}</NAlert>
      </NCard>
      <NCard title="Telegram 群成员标签" class="rounded-xl shadow-sm">
        <label class="flex items-center gap-3"><NSwitch v-model:value="syncTags" :disabled="saving" />将等级同步为 Telegram 成员标签</label>
        <p class="mt-3 text-sm text-slate-600">机器人需要管理员的“管理成员标签”权限（can_manage_tags）。开启后会覆盖普通成员已有的标签；管理员头衔和成员权限不变。标签同步失败不影响积分和后台等级。</p>
        <p class="mt-2 text-sm text-slate-600">保存后由后台定时分批同步，Telegram 标签可能稍后更新；可在群成员档案中对单个成员立即同步并查看结果。</p>
        <p class="mt-2 text-xs text-slate-500">关闭后停止同步，已经写入 Telegram 的标签不会自动清除。</p>
      </NCard>
      <NCard title="群友自定义标签" class="rounded-xl shadow-sm">
        <p class="mb-4 text-sm text-slate-600">可按运营需要创建认证、车商认证等成员标签，并在“群成员档案库”中绑定具体成员。此处标签仅用于后台成员档案标记，不会覆盖 Telegram 原生等级标签。</p>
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
