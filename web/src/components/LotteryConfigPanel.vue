<script setup lang="ts">
import TelegramEditor from './TelegramEditor.vue'
import { computed } from 'vue'
import { sanitizePreviewHtml } from '../utils/previewHtml'
import {
  NForm, NFormItem, NSwitch, NInput, NInputNumber, NButton, NCard, NSpace, NCollapse, NCollapseItem
} from 'naive-ui'

const props = defineProps<{
  settings: any
}>()

const emit = defineEmits<{
  (e: 'save'): void
}>()

const cfg = computed(() => {
  if (!props.settings.lottery) {
    props.settings.lottery = {}
  }
  return props.settings.lottery
})

function previewTpl(tpl: string | undefined): string {
  const c = cfg.value
  const samplePrizeList = (c.prize_list_template || '<b>{prizeName}</b> X <b>{prizeCount}</b>')
    .replaceAll('{prizeName}', 'Telegram Premium 1个月')
    .replaceAll('{prizeCount}', '3')
  const sampleWinner = (c.draw_prize_template || '🎉 {nickNameLink} 获得 {prizeName}')
    .replaceAll('{nickNameLink}', '<b>小明</b>')
    .replaceAll('{prizeName}', 'Telegram Premium 1个月')
  const sponsor = c.default_sponsor || '@SponsorAdmin'
  return (tpl || '')
    .replaceAll('{title}', '周末社群福利大抽奖')
    .replaceAll('{desc}', '\n📝 感谢各位群友支持！\n')
    .replaceAll('{prizeList}', samplePrizeList)
    .replaceAll('{prizeName}', 'Telegram Premium 1个月')
    .replaceAll('{prizeCount}', '3')
    .replaceAll('{conditions}', '• 最低持有积分：10 分\n• 入群满 3 天')
    .replaceAll('{drawRule}', '🎯 满 20 人自动开奖')
    .replaceAll('{participants}', '12')
    .replaceAll('{total}', '20')
    .replaceAll('{winnersList}', sampleWinner)
    .replaceAll('{nickNameLink}', '<b>小明</b>')
    .replaceAll('{participateUserNickNameLink}', '<b>小明</b>')
    .replaceAll('{participateTime}', '2026-12-06 19:45')
    .replaceAll('{reason}', '积分不足或未关注指定频道')
    .replaceAll('{redeemCode}', 'WIN-8F3K9A2B')
    .replaceAll('{sponsor}', sponsor)
    .replaceAll('{sponsorLine}', `🤝 <b>本场开奖赞助商</b>：${sponsor}`)
    .replaceAll('{refundNote}', c.cancel_refund_text || '消耗积分已自动退还')
    .replaceAll('{count}', '2')
    .replaceAll('{list}', '1. <b>周末福利大抽奖</b> — 已参与 12 人\n2. <b>积分乐透奖池</b> — 已参与 8 人')
}

const templateCards: Array<{ key: string; label: string; hint: string }> = [
  { key: 'join_success_template', label: '参与成功提示消息', hint: '变量：{participants}' },
  { key: 'already_joined_template', label: '已经参与提示消息', hint: '重复点击参与按钮时提示' },
  { key: 'join_failed_template', label: '参与失败提示消息', hint: '变量：{reason}' },
  { key: 'draw_result_template', label: '开奖消息', hint: '变量：{title} {total} {winnersList} {sponsorLine}' },
  { key: 'no_winner_template', label: '本场无人中奖', hint: '变量：{title}' },
  { key: 'draw_no_participants_template', label: '开奖 - 无人参与提示', hint: '变量：{title}' },
  { key: 'congrats_dm_template', label: '恭喜中奖（私聊通知）', hint: '变量：{title} {prizeName} {redeemCode} {sponsorLine}' },
  { key: 'basic_lottery_template', label: '基础抽奖消息', hint: '变量：{title} {desc} {prizeList} {conditions} {drawRule} {participants}' },
  { key: 'task_lottery_template', label: '任务抽奖消息', hint: '变量同上' },
  { key: 'lotto_lottery_template', label: '乐透抽奖消息', hint: '变量同上' },
  { key: 'lotto_join_template', label: '乐透参与消息', hint: '变量：{participants}' },
  { key: 'points_lottery_template', label: '积分抽奖消息', hint: '变量同上' },
  { key: 'speech_lottery_template', label: '发言次数消息', hint: '变量同上' },
  { key: 'cancel_group_notice_template', label: '取消活动群内通知', hint: '变量：{title} {refundNote}' },
  { key: 'no_lottery_template', label: '无抽奖提示', hint: '发送抽奖查询指令但无活动时提示' },
  { key: 'condition_sync_confirm_template', label: '抽奖参与条件同步推送确认消息', hint: '条件校验同步通过后提示' },
  { key: 'query_summary_template', label: '群组抽奖查询汇总消息', hint: '变量：{count} {list}' },
]
</script>

<template>
  <div class="space-y-5 mt-2">
    <!-- 1. 基础开关、置顶、指令、默认赞助商与静默黑名单 -->
    <NCard title="⚙️ 群组抽奖基础与风控配置" size="small" class="rounded-lg">
      <NForm label-placement="left" label-width="180" class="max-w-4xl">
        <div class="grid grid-cols-1 md:grid-cols-2 gap-x-6">
          <NFormItem label="群组抽奖查询指令">
            <NInput v-model:value="cfg.query_command" placeholder="默认：抽奖" />
          </NFormItem>
          <NFormItem label="指令删除时间秒（0不删）">
            <NInputNumber v-model:value="cfg.query_delete_secs" :min="0" class="w-full" />
          </NFormItem>
          <NFormItem label="活动消息置顶">
            <span class="text-sm text-slate-600">发布活动后自动置顶；机器人需要群管理员身份和置顶消息权限。</span>
          </NFormItem>
          <NFormItem label="抽奖结果置顶">
            <NSwitch v-model:value="cfg.pin_result_message" />
          </NFormItem>
          <NFormItem label="默认连续群内发言门槛">
            <NInputNumber v-model:value="cfg.default_continuous_speech" :min="0" class="w-full" />
          </NFormItem>
          <NFormItem label="默认最低持有积分门槛">
            <NInputNumber v-model:value="cfg.default_min_points" :min="0" class="w-full" />
          </NFormItem>
          <NFormItem label="默认开奖赞助商(用户名/ID)">
            <NInput v-model:value="cfg.default_sponsor" placeholder="@username 或数字 User ID（可私信核销）" />
          </NFormItem>
          <NFormItem label="抽奖参与取消退分文案">
            <NInput v-model:value="cfg.cancel_refund_text" placeholder="活动取消退还积分说明文本" />
          </NFormItem>
          <NFormItem label="参与用户模板">
            <TelegramEditor v-model:value="cfg.participant_template" placeholder="{participateUserNickNameLink} {participateTime}" />
          </NFormItem>
          <NFormItem label="奖品列表模版">
            <TelegramEditor v-model:value="cfg.prize_list_template" placeholder="<b>{prizeName}</b> X <b>{prizeCount}</b>" />
          </NFormItem>
          <NFormItem label="开奖奖品模版">
            <TelegramEditor v-model:value="cfg.draw_prize_template" placeholder="🎉 {nickNameLink} 获得 {prizeName}" />
          </NFormItem>
        </div>

        <div class="border-t pt-4 mt-2 grid grid-cols-1 md:grid-cols-2 gap-x-6">
          <NFormItem label="静默黑名单开关">
            <NSwitch v-model:value="cfg.silent_blacklist_enabled" />
            <span class="text-xs text-slate-400 ml-2">可正常参与和扣分，开奖自动跳过</span>
          </NFormItem>
          <NFormItem label="静默黑名单用户 ID 列表">
            <NInput
              v-model:value="cfg.silent_blacklist_user_ids"
              placeholder="多个 Telegram User ID 用逗号分隔"
            />
          </NFormItem>
        </div>
      </NForm>
    </NCard>

    <!-- 2. 全套消息模板编辑与实时预览 -->
    <NCard title="📝 抽奖消息模板编辑与实时预览（共 17 项模板）" size="small" class="rounded-lg">
      <NCollapse :default-expanded-names="['join_success_template', 'draw_result_template', 'congrats_dm_template', 'basic_lottery_template']">
        <NCollapseItem v-for="item in templateCards" :key="item.key" :title="item.label" :name="item.key">
          <div class="grid grid-cols-1 lg:grid-cols-2 gap-4">
            <div class="space-y-1.5">
              <div class="text-xs text-slate-500">{{ item.hint }}</div>
              <NInput v-if="['join_success_template', 'already_joined_template', 'join_failed_template', 'lotto_join_template'].includes(item.key)" v-model:value="cfg[item.key]" type="textarea" :rows="4" />
              <TelegramEditor v-else v-model:value="cfg[item.key]" :rows="4" />
              <p v-if="['join_success_template', 'already_joined_template', 'join_failed_template', 'lotto_join_template'].includes(item.key)" class="text-xs text-slate-500">Telegram 按钮弹窗只支持纯文本。</p>
            </div>
            <div class="bg-slate-900 text-slate-100 rounded-lg p-3 text-xs whitespace-pre-wrap">
              <div class="text-sky-400 font-semibold mb-1">👁 {{ item.label }} · 实时预览</div>
              <div v-html="sanitizePreviewHtml(previewTpl(cfg[item.key]))" />
            </div>
          </div>
        </NCollapseItem>
      </NCollapse>
    </NCard>

    <NSpace justify="end">
      <NButton type="primary" size="large" @click="emit('save')">💾 保存全部群组抽奖配置</NButton>
    </NSpace>
  </div>
</template>
