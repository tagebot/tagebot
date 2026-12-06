<script setup lang="ts">
import { useMessage } from 'naive-ui'
import { useGroupStore } from '../stores/group'
import LotteryConfigPanel from '../components/LotteryConfigPanel.vue'
import NoGroupSelected from '../components/NoGroupSelected.vue'

const groupStore = useGroupStore()
const message = useMessage()

async function save() {
  try {
    await groupStore.saveSettings()
    message.success('群组抽奖全局模板与风控配置已保存')
  } catch (e: any) {
    message.error(e.message)
  }
}
</script>

<template>
  <div class="space-y-4">
    <h1 class="text-2xl font-bold text-slate-900">🎨 群组抽奖全局模板与黑名单配置（28 项）</h1>
    <NoGroupSelected v-if="!groupStore.currentGroup" />
    <LotteryConfigPanel v-else :settings="groupStore.currentGroup.settings" @save="save" />
  </div>
</template>
