<script setup lang="ts">
import { onMounted } from 'vue'
import { useRouter } from 'vue-router'
import { NCard, NTable, NTag, NButton, NSpace, NEmpty, useMessage } from 'naive-ui'
import { useGroupStore } from '../stores/group'

const groupStore = useGroupStore()
const router = useRouter()
const message = useMessage()

onMounted(() => {
  groupStore.loadGroups()
})

async function switchAndGo(gid: string, path: string) {
  await groupStore.selectGroup(gid)
  message.success('已切换当前管理群组')
  router.push(path)
}
</script>

<template>
  <div class="space-y-4">
    <div class="flex items-center justify-between">
      <h1 class="text-2xl font-bold text-slate-900">🏘️ 纳管群组列表</h1>
      <NButton size="small" type="primary" secondary @click="groupStore.loadGroups()">刷新群组</NButton>
    </div>

    <NCard class="rounded-xl shadow-sm">
      <NEmpty v-if="groupStore.groups.length === 0" description="暂无已纳管群组，请将机器人拉入 Telegram 群组并发送一条消息" />
      <NTable v-else size="small" :bordered="false">
        <thead>
          <tr>
            <th>群组名称</th>
            <th>Telegram Chat ID</th>
            <th>群类型</th>
            <th>入群验证</th>
            <th>每日签到</th>
            <th>当前选中</th>
            <th>快捷配置入口</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="g in groupStore.groups" :key="g.id">
            <td class="font-bold text-slate-800">{{ g.title }}</td>
            <td class="font-mono text-xs">{{ g.tg_chat_id }}</td>
            <td>
              <NTag size="small" type="info">{{ g.chat_type }}</NTag>
              <NTag v-if="g.is_forum" size="small" type="warning" class="ml-1">话题群</NTag>
            </td>
            <td>
              <NTag :type="g.settings?.verify_enabled ? 'success' : 'default'" size="small">
                {{ g.settings?.verify_enabled ? '已开启' : '关闭' }}
              </NTag>
            </td>
            <td>
              <NTag :type="g.settings?.checkin_enabled ? 'success' : 'default'" size="small">
                {{ g.settings?.checkin_enabled ? '已开启' : '关闭' }}
              </NTag>
            </td>
            <td>
              <NTag v-if="groupStore.currentGroupId === g.id" type="success" size="small">✅ 当前管理中</NTag>
              <NButton v-else size="tiny" @click="groupStore.selectGroup(g.id)">切换至此群</NButton>
            </td>
            <td>
              <NSpace size="small">
                <NButton size="tiny" type="primary" secondary @click="switchAndGo(g.id, '/onboarding/verify')">入群风控</NButton>
                <NButton size="tiny" type="info" secondary @click="switchAndGo(g.id, '/engagement/checkin')">签到配置</NButton>
                <NButton size="tiny" secondary @click="switchAndGo(g.id, '/members/list')">群成员</NButton>
              </NSpace>
            </td>
          </tr>
        </tbody>
      </NTable>
    </NCard>
  </div>
</template>
