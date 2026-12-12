<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import {
  NLayout, NLayoutSider, NLayoutHeader, NLayoutContent,
  NMenu, NButton, NTag, NSpace, NSelect, useMessage
} from 'naive-ui'
import { useAuthStore } from '../stores/auth'
import { useGroupStore } from '../stores/group'
import { apiFetch } from '../api/client'

const route = useRoute()
const router = useRouter()
const auth = useAuthStore()
const groupStore = useGroupStore()
// Recreate group-specific pages when the selected group changes. This closes
// dialogs and clears unsent forms that were opened for the previous group.
const groupScopedPrefixes = ['/onboarding/', '/moderation/', '/members/', '/engagement/', '/points/', '/mall/', '/lotteries/', '/service-feedback']
const pageKey = computed(() => {
  const scoped = groupScopedPrefixes.some(prefix => route.path.startsWith(prefix)) || route.path === '/growth/invites' || route.path === '/growth/broadcast'
  return scoped ? `${route.fullPath}:${groupStore.currentGroupId || 'none'}` : route.fullPath
})
const message = useMessage()
const appVersion = ref('')

// 菜单默认全部收起
const expandedKeys = ref<string[]>([])
const siderCollapsed = ref(false)

function expandAll() {
  expandedKeys.value = menuOptions.value.map((g: any) => g.key)
}

function collapseAll() {
  expandedKeys.value = []
}

let groupRefreshTimer: ReturnType<typeof setInterval> | undefined
function refreshVisibleGroups() {
  if (document.visibilityState === 'visible' && auth.isLoggedIn && !groupStore.loading) {
    groupStore.loadGroups().catch(() => {})
  }
}
onMounted(async () => {
  apiFetch('/api/health').then(info => { appVersion.value = info.version || '' }).catch(() => {})
  groupRefreshTimer = setInterval(refreshVisibleGroups, 30_000)
  document.addEventListener('visibilitychange', refreshVisibleGroups)
  await auth.fetchMe()
  await groupStore.loadGroups().catch(() => {})
})
onBeforeUnmount(() => {
  if (groupRefreshTimer) clearInterval(groupRefreshTimer)
  document.removeEventListener('visibilitychange', refreshVisibleGroups)
})

const menuOptions = computed(() => {
  const sysChildren: any[] = []
  if (auth.isSuperAdmin) {
    sysChildren.push(
      { label: '🌐 平台全局配置', key: '/system/global' },
      { label: '👥 多用户 RBAC 管理', key: '/system/users' },
      { label: '📋 操作审计日志', key: '/system/audit' },
    )
  }
  sysChildren.push({ label: '🤖 群组 AI 自动回复', key: '/system/ai' })
  sysChildren.push({ label: '🔐 账号安全与 2FA', key: '/system/security' })

  return [
    {
      label: '📊 运营工作台',
      key: 'grp-overview',
      children: [
        { label: '📈 数据总览看板', key: '/' },
        { label: '🤖 机器人接入管理', key: '/bots' },
        { label: '🏘️ 纳管群组列表', key: '/groups-list' },
      ],
    },
    {
      label: '🛡️ 入群与安全风控',
      key: 'grp-mod',
      children: [
        { label: '🚪 入群验证与欢迎词', key: '/onboarding/verify' },
        { label: '🚫 入群昵称风控', key: '/onboarding/nickname' },
        { label: '⚡ 防刷屏·强关注·语种', key: '/moderation/anti-spam' },
        { label: '⚔️ 敏感词与处罚阶梯', key: '/moderation/filters' },
        { label: '💬 关键词自动回复', key: '/moderation/auto-reply' },
        { label: '🚨 群聊举报配置', key: '/moderation/reports' },
        { label: '🔇 群宵禁管理', key: '/moderation/curfew' },
      ],
    },
    {
      label: '👥 群友与活跃治理',
      key: 'grp-members',
      children: [
        { label: '📇 群成员档案库', key: '/members/list' },
        { label: '🏷️ 群友标签级别管理', key: '/points/levels' },
        { label: '📅 每日签到系统 (21项)', key: '/engagement/checkin' },
        { label: '🔥 火花·宝箱·发言扣费', key: '/engagement/interactive' },
        { label: '📖 群管与成员指令表', key: '/commands-guide' },
      ],
    },
    {
      label: '💎 积分经济与红包',
      key: 'grp-points',
      children: [
        { label: '⚙️ 积分与晒单规则', key: '/points/rules' },
        { label: '📜 积分流水账本', key: '/points/ledger' },
        { label: '🔄 群友积分继承', key: '/points/inherit' },
        { label: '🧧 群内积分红包', key: '/points/red-packets' },
      ],
    },
    {
      label: '🛒 积分商城与卡密',
      key: 'grp-mall',
      children: [
        { label: '🎁 商品与虚拟卡密池', key: '/mall/items' },
        { label: '🔑 兑换订单与核销中心', key: '/mall/redemptions' },
      ],
    },
    {
      label: '🔗 邀请裂变与广播',
      key: 'grp-growth',
      children: [
        { label: '🔗 专属邀请链与排行', key: '/growth/invites' },
        { label: '📢 多群与话题广播', key: '/growth/broadcast' },
      ],
    },
    {
      label: '🎁 抽奖活动中心',
      key: 'grp-lottery',
      children: [
        { label: '🎟️ 抽奖活动管理 (7玩法)', key: '/lotteries/list' },
        { label: '🎨 抽奖全局模板配置', key: '/lotteries/config' },
        { label: '📝 老师服务体验报告', key: '/service-feedback' },
      ],
    },
    {
      label: '⚙️ 平台与安全中心',
      key: 'grp-system',
      children: sysChildren,
    },
  ]
})

function handleSelect(key: string) {
  if (key.startsWith('/')) {
    router.push(key)
  }
}

async function handleGroupChange(gid: string) {
  try {
    await groupStore.selectGroup(gid)
    message.success(`已切换管理群组：${groupStore.currentGroup?.title || ''}`)
  } catch (e: any) {
    message.error(e.message)
  }
}

async function refreshGroups() {
  try {
    await groupStore.loadGroups()
    message.success('群组列表已刷新')
  } catch (e: any) {
    message.error(e.message || '群组列表加载失败')
  }
}

function handleLogout() {
  auth.logout()
  router.push('/login')
}

watch(
  () => route.path,
  () => {
    if (groupStore.groups.length === 0 && auth.isLoggedIn) {
      groupStore.loadGroups().catch(() => {})
    }
  }
)
</script>

<template>
  <NLayout has-sider class="min-h-screen">
    <NLayoutSider
      v-model:collapsed="siderCollapsed"
      bordered
      show-trigger
      collapse-mode="width"
      :collapsed-width="64"
      :width="252"
      content-style="padding: 12px 6px 24px 6px;"
      class="bg-white shadow-sm"
    >
      <div class="px-4 pb-4 mb-2 border-b border-slate-100">
        <div class="flex items-center justify-between">
          <div class="text-xl font-extrabold tracking-tight text-slate-900">⚡ TegetBot</div>
          <NTag size="tiny" type="success" round>Pro</NTag>
        </div>
        <div class="text-xs text-slate-500 mt-0.5">Telegram 社群全栈运营中台</div>
      </div>

      <div v-if="!siderCollapsed" class="px-3 pb-2 flex gap-2">
        <NButton size="tiny" secondary class="flex-1" @click="expandAll">⊞ 一键展开</NButton>
        <NButton size="tiny" secondary class="flex-1" @click="collapseAll">⊟ 一键收起</NButton>
      </div>

      <NMenu
        :value="route.path"
        v-model:expanded-keys="expandedKeys"
        :options="menuOptions"
        :indent="18"
        @update:value="handleSelect"
      />
    </NLayoutSider>

    <NLayout class="app-main">
      <NLayoutHeader bordered class="app-header">
        <div class="group-picker">
          <span class="group-picker__label">当前管理群组：</span>
          <NSelect
            :value="groupStore.currentGroupId || null"
            class="group-picker__select"
            size="small"
            :loading="groupStore.loading"
            :placeholder="groupStore.loading ? '正在加载群组…' : groupStore.groups.some(g => g.chat_type !== 'channel') ? '请选择群组' : '暂无群组（先拉机器人进群）'"
            :options="groupStore.groups.filter(g => g.chat_type !== 'channel').map(g => ({ label: `${g.title} (${g.tg_chat_id}) · ${g.bot_username ? '@' + g.bot_username : (g.bot_name || '未知 Bot')}`, value: g.id }))"
            @update:value="handleGroupChange"
          />
          <NButton size="tiny" secondary :loading="groupStore.loading" @click="refreshGroups">刷新群列表</NButton>
        </div>

        <NSpace align="center" class="header-actions">
          <NTag v-if="appVersion" size="small" round>系统版本 v{{ appVersion }}</NTag>
          <NTag v-if="auth.user" :type="auth.isSuperAdmin ? 'warning' : 'info'" size="small" round>
            {{ auth.user.username }} · {{ auth.isSuperAdmin ? '👑 超级管理员' : '👥 群管理员' }}
          </NTag>
          <NButton size="small" quaternary type="error" @click="handleLogout">
            退出
          </NButton>
        </NSpace>
      </NLayoutHeader>

      <NLayoutContent class="p-6 bg-slate-50 min-h-[calc(100vh-60px)]">
        <router-view v-slot="{ Component }"><component :is="Component" :key="pageKey" /></router-view>
      </NLayoutContent>
    </NLayout>
  </NLayout>
</template>

<style scoped>
.app-main {
  min-width: 0;
}

.app-header {
  position: sticky;
  top: 0;
  z-index: 10;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px 20px;
  min-height: 60px;
  padding: 12px 24px;
  background: #fff;
}

.group-picker {
  display: flex;
  flex: 1 1 320px;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px 12px;
  min-width: 0;
}

.group-picker__label {
  flex: none;
  color: #64748b;
  font-size: 12px;
  font-weight: 600;
  white-space: nowrap;
}

/* Naive UI sets .n-select to width: 100%; keep it inside the header flex row. */
.group-picker .group-picker__select {
  flex: 1 1 180px;
  width: auto;
  min-width: 0;
  max-width: 320px;
}

.header-actions {
  flex: 0 1 auto;
  min-width: 0;
}

@media (max-width: 640px) {
  .app-header {
    padding: 10px 12px;
  }

  .group-picker .group-picker__select {
    max-width: none;
  }
}
</style>
