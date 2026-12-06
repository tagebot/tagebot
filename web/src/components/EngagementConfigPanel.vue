<script setup lang="ts">
import { NCard, NForm, NFormItem, NSwitch, NInputNumber, NButton, NSpace, NAlert } from 'naive-ui'

const props = defineProps<{
  settings: any
}>()

const emit = defineEmits<{
  (e: 'save'): void
}>()

const s = props.settings
if (s) {
  s.random_drop ??= { enabled: false, chance_percent: 5, min_points: 5, max_points: 20, cooldown_secs: 300 }
  s.speech_streak ??= { enabled: true, milestone_3_bonus: 10, milestone_7_bonus: 30, milestone_30_bonus: 150 }
  s.chat_cost ??= { enabled: false, cost_per_message: 0, cost_with_link: 0 }
}
</script>

<template>
  <div class="space-y-4 mt-2">
    <NAlert type="info" :show-icon="false">
      🧧 <b>积分红包已内置开启</b>：群友可在群内发送 <code>/hb 总积分 份数</code>（拼手气）、<code>/hb 100 5 equal</code>（等额）或 <code>/hb 100 5 口令</code>（口令红包），24小时未领完自动退回余额。
    </NAlert>

    <div class="grid grid-cols-1 lg:grid-cols-3 gap-4">
      <!-- M2-07 随机掉落 -->
      <NCard title="🎟 天降随机宝箱" size="small">
        <NForm label-placement="left" label-width="120">
          <NFormItem label="开启随机掉落">
            <NSwitch v-model:value="settings.random_drop.enabled" />
          </NFormItem>
          <NFormItem label="触发概率 (%)">
            <NInputNumber v-model:value="settings.random_drop.chance_percent" :min="1" :max="100" class="w-full" />
          </NFormItem>
          <NFormItem label="最小掉落积分">
            <NInputNumber v-model:value="settings.random_drop.min_points" :min="1" class="w-full" />
          </NFormItem>
          <NFormItem label="最大掉落积分">
            <NInputNumber v-model:value="settings.random_drop.max_points" :min="1" class="w-full" />
          </NFormItem>
          <NFormItem label="冷却时间 (秒)">
            <NInputNumber v-model:value="settings.random_drop.cooldown_secs" :min="10" class="w-full" />
          </NFormItem>
        </NForm>
      </NCard>

      <!-- M2-08 发言火花 -->
      <NCard title="🔥 连续发言火花" size="small">
        <NForm label-placement="left" label-width="130">
          <NFormItem label="开启发言火花">
            <NSwitch v-model:value="settings.speech_streak.enabled" />
          </NFormItem>
          <NFormItem label="连聊 3 天奖励">
            <NInputNumber v-model:value="settings.speech_streak.milestone_3_bonus" :min="0" class="w-full" />
          </NFormItem>
          <NFormItem label="连聊 7 天奖励">
            <NInputNumber v-model:value="settings.speech_streak.milestone_7_bonus" :min="0" class="w-full" />
          </NFormItem>
          <NFormItem label="连聊 30 天奖励">
            <NInputNumber v-model:value="settings.speech_streak.milestone_30_bonus" :min="0" class="w-full" />
          </NFormItem>
        </NForm>
      </NCard>

      <!-- M2-10 聊天积分消耗 -->
      <NCard title="💸 聊天积分消耗" size="small">
        <NForm label-placement="left" label-width="130">
          <NFormItem label="开启发言扣分">
            <NSwitch v-model:value="settings.chat_cost.enabled" />
          </NFormItem>
          <NFormItem label="普通发言扣分">
            <NInputNumber v-model:value="settings.chat_cost.cost_per_message" :min="0" class="w-full" />
          </NFormItem>
          <NFormItem label="带链接发言扣分">
            <NInputNumber v-model:value="settings.chat_cost.cost_with_link" :min="0" class="w-full" />
          </NFormItem>
          <p class="text-sm text-slate-500">普通群消息按此规则扣分；管理员和白名单成员免扣，签到及其他指令按各自规则处理。余额不足时尝试删除消息，机器人需有删消息权限。发言奖励可能同时到账，请在积分流水查看扣分与奖励。</p>
        </NForm>
      </NCard>
    </div>

    <NSpace justify="end">
      <NButton type="primary" @click="emit('save')">💾 保存互动生态配置</NButton>
    </NSpace>
  </div>
</template>
