<script setup lang="ts">
import { useMessage } from 'naive-ui'
import { useGroupStore } from '../stores/group'
import CheckinConfigPanel from '../components/CheckinConfigPanel.vue'
import NoGroupSelected from '../components/NoGroupSelected.vue'

const groupStore = useGroupStore()
const message = useMessage()

async function save() {
  try {
    await groupStore.saveSettings()
    message.success('每日签到系统 21 项配置已保存')
  } catch (e: any) {
    message.error(e.message)
  }
}
</script>

<template>
  <div class="space-y-4">
    <h1 class="text-2xl font-bold text-slate-900">📅 每日签到系统配置（含排行榜、签到日历与补签）</h1>
    <NoGroupSelected v-if="!groupStore.currentGroup" />
    <CheckinConfigPanel v-else :settings="groupStore.currentGroup.settings" @save="save" />
  </div>
</template>
