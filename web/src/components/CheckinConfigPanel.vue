<script setup lang="ts">
import TelegramEditor from './TelegramEditor.vue'
import { computed } from 'vue'
import {
  NForm, NFormItem, NSwitch, NInput, NInputNumber, NButton, NDivider, NCard, NTag, NSpace
} from 'naive-ui'
import ButtonListEditor from './ButtonListEditor.vue'
import { sanitizePreviewHtml } from '../utils/previewHtml'
import { pointsLevelProgress } from '../utils/pointsLevels'

const props = defineProps<{
  settings: any
}>()

const emit = defineEmits<{
  (e: 'save'): void
}>()

function ensureArrays() {
  const s = props.settings
  if (!s) return
  s.checkin_success_buttons ??= []
  s.checkin_duplicate_buttons ??= []
  s.checkin_rank_buttons ??= []
  s.checkin_rank_empty_buttons ??= []
  s.checkin_calendar_buttons ??= []
  s.checkin_makeup_select_buttons ??= []
  s.checkin_makeup_success_buttons ??= []
}
ensureArrays()

function withLevelPreview(template: string, points: number) {
  const progress = pointsLevelProgress(points, props.settings.points_levels)
  const text = template.replaceAll('{level}', progress.label)
    .replaceAll('{rank}', progress.label)
    .replaceAll('{next_level}', progress.next_label || '已满级')
    .replaceAll('{points_to_next}', String(progress.points_to_next))
  return `${text}\n\n当前积分：${points} · 等级：${progress.label}\n${progress.next_label ? `距「${progress.next_label}」还需 ${progress.points_to_next} 积分` : '已达到最高等级'}`
}

const previewSuccess = computed(() => {
  const s = props.settings
  return withLevelPreview((s.checkin_success_template || '')
    .replaceAll('{user}', '<b>小明</b>')
    .replaceAll('{earned}', String((s.checkin_base_points || 1) + (s.checkin_streak_bonus || 0)))
    .replaceAll('{base}', String(s.checkin_base_points || 1))
    .replaceAll('{bonus}', String(s.checkin_streak_bonus || 0))
    .replaceAll('{streak}', '7')
    .replaceAll('{total}', '23')
    .replaceAll('{points}', '188')
    .replaceAll('{date}', '2026-12-06'), 188)
})

const previewDuplicate = computed(() => {
  const s = props.settings
  return withLevelPreview((s.checkin_duplicate_template || '')
    .replaceAll('{user}', '<b>小明</b>')
    .replaceAll('{streak}', '7')
    .replaceAll('{total}', '23')
    .replaceAll('{points}', '188')
    .replaceAll('{date}', '2026-12-06'), 188)
})

const previewRank = computed(() => {
  const s = props.settings
  const header = (s.checkin_rank_header || '')
    .replaceAll('{rank}', ' Top 10')
    .replaceAll('{pageNumber}', '1')
    .replaceAll('{totalPage}', '3')
    .replaceAll('{group}', '示例交流群')
    .replaceAll('{totalUsers}', '28')
  const row1 = (s.checkin_rank_row_template || '')
    .replaceAll('{index}', '1')
    .replaceAll('{medal}', '🥇')
    .replaceAll('{user}', '小明')
    .replaceAll('{streak}', '15')
    .replaceAll('{total}', '42')
    .replaceAll('{points}', '320')
  const row2 = (s.checkin_rank_row_template || '')
    .replaceAll('{index}', '2')
    .replaceAll('{medal}', '🥈')
    .replaceAll('{user}', s.checkin_rank_unknown_user || '未知成员')
    .replaceAll('{streak}', '9')
    .replaceAll('{total}', '18')
    .replaceAll('{points}', '150')
  return `${header}\n\n${row1}\n${row2}`
})

const previewCalendar = computed(() => {
  const s = props.settings
  const sampleGrid = '✅01 ✅02 ❌03 ✅04 ❌05 📍06 ⬜07\n⬜08 ⬜09 ⬜10 ⬜11 ⬜12 ⬜13 ⬜14'
  return (s.checkin_calendar_template || '')
    .replaceAll('{user}', '<b>小明</b>')
    .replaceAll('{month}', '2026-12')
    .replaceAll('{calendar}', sampleGrid)
    .replaceAll('{signedDays}', '4')
    .replaceAll('{missedDays}', '2')
    .replaceAll('{streak}', '1')
    .replaceAll('{points}', '188')
})

const previewMakeupSelect = computed(() => {
  const s = props.settings
  return (s.checkin_makeup_select_template || '')
    .replaceAll('{user}', '<b>小明</b>')
    .replaceAll('{month}', '2026-12')
    .replaceAll('{missedDays}', '2')
})

const previewMakeupSuccess = computed(() => {
  const s = props.settings
  return (s.checkin_makeup_success_template || '')
    .replaceAll('{user}', '<b>小明</b>')
    .replaceAll('{date}', '2026-12-03')
    .replaceAll('{earned}', String(s.checkin_base_points || 1))
    .replaceAll('{points}', '189')
    .replaceAll('{streak}', '6')
})
</script>

<template>
  <div class="space-y-6 mt-2">
    <!-- 1. 基础开关与指令 -->
    <NCard title="⚙️ 基础签到设置" size="small" class="rounded-lg">
      <NForm label-placement="left" label-width="170" class="max-w-3xl">
        <div class="grid grid-cols-1 md:grid-cols-2 gap-x-6">
          <NFormItem label="开启签到">
            <NSwitch v-model:value="settings.checkin_enabled" />
          </NFormItem>
          <NFormItem label="过滤自动发送签到">
            <NSwitch v-model:value="settings.checkin_filter_auto_send" />
          </NFormItem>
          <NFormItem label="签到指令">
            <NInput v-model:value="settings.checkin_keyword" placeholder="默认：签到" />
          </NFormItem>
          <NFormItem label="指令自动删除（秒）">
            <NInputNumber v-model:value="settings.checkin_auto_delete_secs" :min="0" class="w-full" />
          </NFormItem>
          <NFormItem label="签到奖励积分">
            <NInputNumber v-model:value="settings.checkin_base_points" :min="0" class="w-full" />
          </NFormItem>
          <NFormItem label="连签每日递增奖励">
            <NInputNumber v-model:value="settings.checkin_streak_bonus" :min="0" class="w-full" />
          </NFormItem>
        </div>
      </NForm>
    </NCard>

    <!-- 2. 签到成功 & 重复签到消息 + 实时预览 -->
    <NCard title="💬 签到成功与重复签到提示（支持变量标签与自定义按钮）" size="small" class="rounded-lg">
      <div class="text-xs text-slate-500 mb-3">
        可用变量：<code>{user}</code> <code>{earned}</code> <code>{base}</code> <code>{bonus}</code> <code>{streak}</code> <code>{total}</code> <code>{points}</code> <code>{rank}</code> <code>{level}</code> <code>{next_level}</code> <code>{points_to_next}</code> <code>{date}</code>。{rank} 与 {level} 均为当前群等级标签；签到回复会附带积分与升级进度摘要。
      </div>
      <div class="grid grid-cols-1 lg:grid-cols-2 gap-6">
        <div class="space-y-3">
          <div class="font-semibold text-sm text-slate-700">签到成功提示消息</div>
          <TelegramEditor v-model:value="settings.checkin_success_template" :rows="4" />
          <ButtonListEditor v-model="settings.checkin_success_buttons" />
          <div class="bg-slate-900 text-slate-100 rounded-lg p-3 text-xs whitespace-pre-wrap">
            <div class="text-emerald-400 font-semibold mb-1">👁 签到成功预览</div>
            <div v-html="sanitizePreviewHtml(previewSuccess)" />
            <div v-if="settings.checkin_success_buttons?.length" class="flex flex-wrap gap-1.5 mt-2">
              <NTag v-for="(b, i) in settings.checkin_success_buttons" :key="i" size="small" type="info">
                {{ b.text || '按钮' }}
              </NTag>
            </div>
          </div>
        </div>

        <div class="space-y-3">
          <div class="font-semibold text-sm text-slate-700">重复签到提示消息</div>
          <TelegramEditor v-model:value="settings.checkin_duplicate_template" :rows="4" />
          <ButtonListEditor v-model="settings.checkin_duplicate_buttons" />
          <div class="bg-slate-900 text-slate-100 rounded-lg p-3 text-xs whitespace-pre-wrap">
            <div class="text-amber-400 font-semibold mb-1">👁 重复签到预览</div>
            <div v-html="sanitizePreviewHtml(previewDuplicate)" />
            <div v-if="settings.checkin_duplicate_buttons?.length" class="flex flex-wrap gap-1.5 mt-2">
              <NTag v-for="(b, i) in settings.checkin_duplicate_buttons" :key="i" size="small" type="info">
                {{ b.text || '按钮' }}
              </NTag>
            </div>
          </div>
        </div>
      </div>
    </NCard>

    <!-- 3. 连续签到排行榜配置 + 实时预览 -->
    <NCard title="🔥 连续签到排行榜配置" size="small" class="rounded-lg">
      <div class="grid grid-cols-1 lg:grid-cols-2 gap-6">
        <NForm label-placement="left" label-width="150">
          <NFormItem label="连续签到排行榜指令">
            <NInput v-model:value="settings.checkin_rank_command" placeholder="默认：签到排行" />
          </NFormItem>
          <NFormItem label="排行榜指令删除时间">
            <NInputNumber v-model:value="settings.checkin_rank_delete_secs" :min="0" class="w-full" />
          </NFormItem>
          <NFormItem label="排行榜未知成员文案">
            <NInput v-model:value="settings.checkin_rank_unknown_user" placeholder="默认：未知成员" />
          </NFormItem>
          <NFormItem label="连续签到排行榜消息">
            <TelegramEditor
              v-model:value="settings.checkin_rank_header"
              placeholder="🔥 连续签到排行榜{rank}，第 {pageNumber}/{totalPage} 页"
            />
          </NFormItem>
          <NFormItem label="排行榜行模板">
            <TelegramEditor
              v-model:value="settings.checkin_rank_row_template"
              :rows="2"
              placeholder="变量：{index} {medal} {user} {streak} {total} {points}"
            />
          </NFormItem>
          <NFormItem label="排行榜附加按钮">
            <ButtonListEditor v-model="settings.checkin_rank_buttons" />
          </NFormItem>
          <NFormItem label="排行榜空状态文案">
            <TelegramEditor v-model:value="settings.checkin_rank_empty_text" :rows="2" />
          </NFormItem>
          <NFormItem label="空状态附加按钮">
            <ButtonListEditor v-model="settings.checkin_rank_empty_buttons" />
          </NFormItem>
        </NForm>

        <div class="space-y-3">
          <div class="bg-slate-900 text-slate-100 rounded-lg p-4 text-xs whitespace-pre-wrap">
            <div class="text-sky-400 font-semibold mb-2">👁 连续签到排行榜预览（含未知成员文案效果）</div>
            <div v-html="sanitizePreviewHtml(previewRank)" />
            <div class="flex flex-wrap gap-1.5 mt-3">
              <NTag size="small">⬅️ 上一页</NTag>
              <NTag size="small">➡️ 下一页</NTag>
              <NTag v-for="(b, i) in settings.checkin_rank_buttons" :key="i" size="small" type="info">
                {{ b.text || '按钮' }}
              </NTag>
            </div>
          </div>
        </div>
      </div>
    </NCard>

    <!-- 4. 签到日历与补签配置 + 实时预览 -->
    <NCard title="📅 签到日历与补签系统配置" size="small" class="rounded-lg">
      <div class="grid grid-cols-1 md:grid-cols-2 gap-x-6 mb-4">
        <NForm label-placement="left" label-width="150">
          <NFormItem label="签到日历指令">
            <NInput v-model:value="settings.checkin_calendar_command" placeholder="默认：签到日历" />
          </NFormItem>
          <NFormItem label="日历指令删除(秒)">
            <NInputNumber v-model:value="settings.checkin_calendar_delete_secs" :min="0" class="w-full" />
          </NFormItem>
          <NFormItem label="日历无记录提示">
            <TelegramEditor v-model:value="settings.checkin_calendar_empty_text" :rows="2" />
          </NFormItem>
        </NForm>
        <NForm label-placement="left" label-width="150">
          <NFormItem label="无可补签日期提示">
            <NInput v-model:value="settings.checkin_makeup_no_dates_text" />
          </NFormItem>
          <NFormItem label="补签日期不可用提示">
            <NInput v-model:value="settings.checkin_makeup_invalid_date_text" />
          </NFormItem>
        </NForm>
      </div>

      <NDivider />

      <div class="grid grid-cols-1 lg:grid-cols-3 gap-5">
        <!-- 日历消息 -->
        <div class="space-y-2">
          <div class="font-semibold text-sm text-slate-700">签到日历消息</div>
          <TelegramEditor v-model:value="settings.checkin_calendar_template" :rows="4" />
          <ButtonListEditor v-model="settings.checkin_calendar_buttons" />
          <div class="bg-slate-900 text-slate-100 rounded-lg p-3 text-xs whitespace-pre-wrap">
            <div class="text-sky-400 font-semibold mb-1">👁 签到日历预览</div>
            <div v-html="sanitizePreviewHtml(previewCalendar)" />
            <div class="flex flex-wrap gap-1.5 mt-2">
              <NTag size="small" type="warning">📝 补签漏签日期（可补 2 天）</NTag>
              <NTag v-for="(b, i) in settings.checkin_calendar_buttons" :key="i" size="small" type="info">
                {{ b.text || '按钮' }}
              </NTag>
            </div>
          </div>
        </div>

        <!-- 补签日期选择 -->
        <div class="space-y-2">
          <div class="font-semibold text-sm text-slate-700">补签日期选择消息</div>
          <TelegramEditor v-model:value="settings.checkin_makeup_select_template" :rows="4" />
          <ButtonListEditor v-model="settings.checkin_makeup_select_buttons" />
          <div class="bg-slate-900 text-slate-100 rounded-lg p-3 text-xs whitespace-pre-wrap">
            <div class="text-indigo-400 font-semibold mb-1">👁 补签日期选择预览</div>
            <div v-html="sanitizePreviewHtml(previewMakeupSelect)" />
            <div class="flex flex-wrap gap-1.5 mt-2">
              <NTag size="small">📅 12-03</NTag>
              <NTag size="small">📅 12-05</NTag>
              <NTag v-for="(b, i) in settings.checkin_makeup_select_buttons" :key="i" size="small" type="info">
                {{ b.text || '按钮' }}
              </NTag>
            </div>
          </div>
        </div>

        <!-- 补签成功 -->
        <div class="space-y-2">
          <div class="font-semibold text-sm text-slate-700">补签成功消息</div>
          <TelegramEditor v-model:value="settings.checkin_makeup_success_template" :rows="4" />
          <ButtonListEditor v-model="settings.checkin_makeup_success_buttons" />
          <div class="bg-slate-900 text-slate-100 rounded-lg p-3 text-xs whitespace-pre-wrap">
            <div class="text-emerald-400 font-semibold mb-1">👁 补签成功预览</div>
            <div v-html="sanitizePreviewHtml(previewMakeupSuccess)" />
            <div v-if="settings.checkin_makeup_success_buttons?.length" class="flex flex-wrap gap-1.5 mt-2">
              <NTag v-for="(b, i) in settings.checkin_makeup_success_buttons" :key="i" size="small" type="info">
                {{ b.text || '按钮' }}
              </NTag>
            </div>
          </div>
        </div>
      </div>
    </NCard>

    <NSpace justify="end">
      <NButton type="primary" size="large" @click="emit('save')">💾 保存全部签到系统配置</NButton>
    </NSpace>
  </div>
</template>
