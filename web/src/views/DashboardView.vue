<script setup lang="ts">
import { ref, onMounted } from 'vue'
import { useRouter } from 'vue-router'
import { NCard, NGrid, NGi, NStatistic, NTag, NSpace } from 'naive-ui'
import { apiFetch } from '../api/client'

const router = useRouter()
const stats = ref({
  total_bots: 0,
  active_bots: 0,
  total_groups: 0,
  total_members: 0,
  total_points_issued: 0,
  active_lotteries: 0,
  pending_verifications: 0,
  total_users: 0,
})

const shortcuts = [
  { title: '🚪 入群验证与昵称风控', desc: '算术/Emoji验证、欢迎自毁、昵称黑名单、防炸群', path: '/onboarding/verify' },
  { title: '⚡ 防刷屏·强关注·自动回复', desc: '8级中间件流水线、强制关注频道、语种白名单', path: '/moderation/anti-spam' },
  { title: '📅 每日签到系统 (21项)', desc: '签到日历、漏签补签、连续签到排行榜与模板预览', path: '/engagement/checkin' },
  { title: '🧧 积分红包·火花·天降宝箱', desc: '二倍均值拼手气红包、连聊火花里程碑、随机宝箱', path: '/points/red-packets' },
  { title: '🛒 积分商城与虚拟卡密池', desc: '自动私信发卡密、EW核销码、群友积分继承迁移', path: '/mall/items' },
  { title: '🎁 抽奖中心 (7玩法/8门槛)', desc: '动态追加多奖品、静默黑名单、赞助商私信核销', path: '/lotteries/list' },
  { title: '🔗 专属邀请链接与广播', desc: '原生追踪邀请链、入群审批卡片、多群/话题群发', path: '/growth/invites' },
  { title: '📖 群管与成员指令速查表', desc: '全套管理员处罚指令与群友互动指令一键复制', path: '/commands-guide' },
]

onMounted(async () => {
  try {
    const res = await apiFetch('/api/dashboard/stats')
    if (res.stats) stats.value = res.stats
  } catch {}
})
</script>

<template>
  <div class="space-y-6">
    <div class="flex items-center justify-between">
      <h1 class="text-2xl font-bold text-slate-900">📈 运营数据总览工作台</h1>
      <NSpace>
        <NTag type="success" round>Rust 高并发内核运行中</NTag>
        <NTag type="info" round>Docker / Cloudflare D1 双端架构</NTag>
      </NSpace>
    </div>

    <NGrid :cols="4" :x-gap="14" :y-gap="14" responsive="screen" item-responsive>
      <NGi span="4 m:2 l:1">
        <NCard class="rounded-xl shadow-sm">
          <NStatistic label="托管机器人（在线 / 总数）" :value="`${stats.active_bots} / ${stats.total_bots}`" />
        </NCard>
      </NGi>
      <NGi span="4 m:2 l:1">
        <NCard class="rounded-xl shadow-sm">
          <NStatistic label="已纳管群组数" :value="stats.total_groups" />
        </NCard>
      </NGi>
      <NGi span="4 m:2 l:1">
        <NCard class="rounded-xl shadow-sm">
          <NStatistic label="群成员档案总数" :value="stats.total_members" />
        </NCard>
      </NGi>
      <NGi span="4 m:2 l:1">
        <NCard class="rounded-xl shadow-sm">
          <NStatistic label="群内流通总积分" :value="stats.total_points_issued" />
        </NCard>
      </NGi>
      <NGi span="4 m:2 l:1">
        <NCard class="rounded-xl shadow-sm">
          <NStatistic label="进行中抽奖活动" :value="stats.active_lotteries" />
        </NCard>
      </NGi>
      <NGi span="4 m:2 l:1">
        <NCard class="rounded-xl shadow-sm">
          <NStatistic label="待验证新入群成员" :value="stats.pending_verifications" />
        </NCard>
      </NGi>
    </NGrid>

    <div>
      <div class="text-base font-bold text-slate-800 mb-3">🧭 核心业务模块快捷导航</div>
      <div class="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-4 gap-4">
        <div
          v-for="s in shortcuts"
          :key="s.path"
          class="bg-white p-4 rounded-xl border border-slate-100 shadow-sm hover:shadow-md hover:border-indigo-300 cursor-pointer transition-all"
          @click="router.push(s.path)"
        >
          <div class="font-bold text-slate-900 text-sm">{{ s.title }}</div>
          <div class="text-xs text-slate-500 mt-1.5 leading-relaxed">{{ s.desc }}</div>
        </div>
      </div>
    </div>
  </div>
</template>
