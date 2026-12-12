<script setup lang="ts">
import { computed } from 'vue'
import { NAlert, NButton, NCard, NTable, NTag, useMessage } from 'naive-ui'
import { useGroupStore } from '../stores/group'

type Command = { cmd: string; desc: string }
const groups = useGroupStore()
const message = useMessage()

const memberCmds: Command[] = [
  { cmd: '/checkin', desc: '每日签到领取积分；也可使用 /sign 或本群签到口令。' },
  { cmd: '/my', desc: '查看个人积分、等级、连签和发言数；/me、/level 也可使用。' },
  { cmd: '/top', desc: '查看本群积分排行榜；也可使用 /rank。' },
  { cmd: '/shop', desc: '打开积分商城；也可使用 /mall。' },
  { cmd: '/hb 100 5', desc: '发放 100 积分、5 份拼手气红包；末尾可加 equal 或口令。' },
  { cmd: '/report', desc: '回复违规消息举报，可在命令后附理由；也可使用本群举报口令或 @admin。' },
  { cmd: '/help', desc: '查看机器人提供的群内帮助。' },
]
const adminCmds: Command[] = [
  { cmd: '查积分', desc: '回复群友消息查询其本群积分；也可回复后发送 /checkpoints。' },
  { cmd: '加积分 50', desc: '回复群友消息增加积分；也可使用 /addpoints 50，后面可附原因。' },
  { cmd: '扣积分 20', desc: '回复群友消息扣减积分；也可使用 /removepoints 20，后面可附原因。' },
  { cmd: '/addpoints', desc: '不回复时发送 /addpoints 用户ID 积分；扣减使用 /removepoints 用户ID 积分。' },
  { cmd: '/warn', desc: '回复成员并警告，可附原因；达到配置阈值后执行相应处罚。' },
  { cmd: '/unwarn', desc: '回复成员撤销一次警告；/resetwarn 清空警告。' },
  { cmd: '/mute 10m', desc: '回复成员禁言；支持 m、h、d 等时长，省略时默认为 60 分钟。' },
  { cmd: '/unmute', desc: '回复成员解除禁言。' },
  { cmd: '/kick', desc: '回复成员移出群聊，允许再次加入。' },
  { cmd: '/ban', desc: '回复成员封禁，可附时长；不填时长为永久。' },
  { cmd: '/dban', desc: '回复违规消息，删除该消息并封禁发送者。' },
  { cmd: '/unban', desc: '回复成员解除封禁。' },
  { cmd: '/wl', desc: '回复成员加入风控白名单；/unwl 移出。此名单与等级权限白名单分别管理。' },
  { cmd: '/info', desc: '回复成员查看其在本群的运营信息。' },
  { cmd: '/use', desc: '群管理员在商品所属群发送 /use 核销码，核销商城兑换凭证。' },
  { cmd: '核销 1234', desc: '回复本机器人在开奖群发送的任意消息，赞助商或群管理员可核销本群中奖码。' },
  { cmd: '/hx 1234', desc: '在开奖群快速核销中奖码；仅本场赞助商和本群管理员有权限。' },
  { cmd: '/settings', desc: '获取后台入口；也可使用 /panel。需要配置 PUBLIC_URL。' },
]
const privateCmds: Command[] = [
  { cmd: '/start', desc: '在私聊中启用机器人并接收后续私信。' },
  { cmd: '邀请', desc: '私聊获取专属邀请链接和邀请统计；也可使用 /invite 或 /invitelink。' },
  { cmd: '/mywins', desc: '私聊查看本人中奖凭证；也可使用 /prize。' },
  { cmd: '/myredemptions', desc: '私聊查看本人的商城兑换凭证。' },
  { cmd: '/admin', desc: '管理员私聊查看可管理的群组；也可使用 /manage。' },
]

const configuredCmds = computed(() => {
  const s = groups.currentGroup?.settings
  if (!s) return []
  const rows: Command[] = []
  const add = (cmd: unknown, desc: string) => { if (typeof cmd === 'string' && cmd.trim()) rows.push({ cmd: cmd.trim(), desc }) }
  if (s.checkin_enabled) {
    add(s.checkin_keyword, '本群签到口令。')
    add(s.checkin_rank_command, '本群连续签到排行。')
    add(s.checkin_calendar_command, '本群签到日历和补签入口。')
  }
  if (s.report?.enabled) add(s.report.command, '回复违规消息举报，可在口令后附理由。')
  add(s.lottery?.query_command, '查询本群正在进行的抽奖；活动报名口令在具体活动中设置。')
  if (s.curfew?.commands_enabled) {
    add(s.curfew.start_command, '群管理员开启宵禁，禁止普通成员发言。')
    add(s.curfew.end_command, '群管理员解除宵禁，恢复群组原有发言权限。')
  }
  if (s.level_content_permissions?.enabled) {
    add(s.level_content_permissions.whitelist_add_command, '管理员回复成员，加入等级权限白名单。')
    add(s.level_content_permissions.whitelist_remove_command, '管理员回复成员，移出等级权限白名单。')
  }
  return rows
})

async function copyCmd(cmd: string) {
  try {
    if (!navigator.clipboard?.writeText) throw new Error('clipboard unavailable')
    await navigator.clipboard.writeText(cmd)
    message.success('指令已复制')
  } catch {
    message.error('无法访问剪贴板，请手动选择并复制指令')
  }
}
</script>

<template>
  <div class="space-y-5">
    <h1 class="text-2xl font-bold text-slate-900">📖 群管与成员指令速查手册</h1>
    <NAlert type="info">群管理操作通常需回复目标成员消息，也可按用户 ID 操作。多机器人群请使用 <code>/ban@机器人用户名</code> 或 <code>@机器人用户名 ban</code> 指定执行机器人。管理员和机器人均需具备相应权限。</NAlert>
    <NAlert type="warning">匿名管理员可执行群管理命令，操作结果会公开显示；积分调整回复约 30 秒后删除。Telegram 不提供匿名操作者的个人身份和单项权限，命令按群身份执行并记录，请谨慎授予管理员匿名发言权限。匿名签到需点击个人签到按钮。</NAlert>

    <NCard title="当前群组的自定义口令" class="rounded-xl shadow-sm">
      <p v-if="!groups.currentGroup" class="text-sm text-slate-600">请先在顶部选择群组，查看该群已启用的口令。</p>
      <p v-else-if="!configuredCmds.length" class="text-sm text-slate-600">当前群没有已启用的自定义口令。</p>
      <NTable v-else size="small" :bordered="false">
        <thead><tr><th>口令</th><th>用途</th><th>操作</th></tr></thead>
        <tbody><tr v-for="item in configuredCmds" :key="item.cmd + item.desc"><td><NTag size="small" type="info">{{ item.cmd }}</NTag></td><td>{{ item.desc }}</td><td><NButton size="tiny" quaternary @click="copyCmd(item.cmd)">复制</NButton></td></tr></tbody>
      </NTable>
    </NCard>

    <div class="grid grid-cols-1 lg:grid-cols-2 gap-5">
      <NCard v-for="section in [{ title: '👥 群成员指令', rows: memberCmds }, { title: '👮 群管理员指令', rows: adminCmds }, { title: '💬 私聊机器人', rows: privateCmds }]" :key="section.title" :title="section.title" class="rounded-xl shadow-sm">
        <NTable size="small" :bordered="false">
          <thead><tr><th>示例</th><th>功能说明</th><th>操作</th></tr></thead>
          <tbody><tr v-for="item in section.rows" :key="item.cmd"><td><NTag size="small" type="info" class="font-mono">{{ item.cmd }}</NTag></td><td class="text-xs text-slate-600">{{ item.desc }}</td><td><NButton size="tiny" quaternary @click="copyCmd(item.cmd)">复制</NButton></td></tr></tbody>
        </NTable>
      </NCard>
    </div>
  </div>
</template>
