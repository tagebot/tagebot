<script setup lang="ts">
import { NCard, NForm, NFormItem, NSwitch, NInputNumber, NInput, NButton, NDivider, useMessage } from 'naive-ui'
import { useGroupStore } from '../stores/group'
import NoGroupSelected from '../components/NoGroupSelected.vue'

const groupStore = useGroupStore()
const message = useMessage()

async function save() {
  await groupStore.saveSettings()
  message.success('积分与晒单规则已保存')
}
</script>

<template>
  <div class="space-y-4">
    <h1 class="text-2xl font-bold text-slate-900">⚙️ 积分获取与晒单打卡规则</h1>
    <NoGroupSelected v-if="!groupStore.currentGroup" />

    <NCard v-else class="rounded-xl shadow-sm max-w-2xl">
      <NForm label-placement="left" label-width="190">
        <NDivider title-placement="left">群内有效发言积分</NDivider>
        <NFormItem label="开启群内发言奖励积分">
          <NSwitch v-model:value="groupStore.currentGroup.settings.msg_points_enabled" />
        </NFormItem>
        <NFormItem label="单次有效发言奖励积分">
          <NInputNumber v-model:value="groupStore.currentGroup.settings.msg_points_amount" :min="0" class="w-full" />
        </NFormItem>
        <NFormItem label="发言获分冷却间隔（秒）">
          <NInputNumber v-model:value="groupStore.currentGroup.settings.msg_points_cooldown_secs" :min="5" class="w-full" />
        </NFormItem>
        <NFormItem label="每日发言积分获取上限">
          <NInputNumber v-model:value="groupStore.currentGroup.settings.msg_points_daily_cap" :min="0" class="w-full" />
        </NFormItem>

        <NDivider title-placement="left">EchoWave 晒单 / 打卡关键词额外激励</NDivider>
        <NFormItem label="开启关键词额外积分">
          <NSwitch v-model:value="groupStore.currentGroup.settings.keyword_points_enabled" />
        </NFormItem>
        <NFormItem label="触发关键词（逗号分隔）">
          <NInput v-model:value="groupStore.currentGroup.settings.keyword_points_list" placeholder="晒单,打卡,盈,损" />
        </NFormItem>
        <NFormItem label="命中关键词额外奖励积分">
          <NInputNumber v-model:value="groupStore.currentGroup.settings.keyword_points_amount" :min="0" class="w-full" />
        </NFormItem>
        <p class="mb-3 text-sm text-slate-500">关键词可单独开启，文字和图片或视频附文均可匹配；奖励与发言积分共用冷却时间和每日上限（上限为 0 时不发放）。命中后积分直接到账，不自动发送群回复；签到等指令按各自规则处理。</p>

        <NButton type="primary" :loading="groupStore.saving" @click="save">💾 保存积分规则</NButton>
      </NForm>
    </NCard>
  </div>
</template>
