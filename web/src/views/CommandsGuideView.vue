<script setup lang="ts">
import { NCard, NTable, NTag, NButton, useMessage } from 'naive-ui'

const message = useMessage()

const memberCmds = [
  { cmd: '/checkin 或 签到', desc: '每日签到领积分（支持自定义口令与自动自毁）' },
  { cmd: '签到排行', desc: '查看连续签到分页排行榜（支持翻页按钮）' },
  { cmd: '签到日历', desc: '查看本月签到日历网格并支持点击漏签日期补签' },
  { cmd: '/my 或 /me', desc: '查看个人积分余额、段位头衔、连签与发言数' },
  { cmd: '/top', desc: '查看本群总积分排行榜 Top 10' },
  { cmd: '/shop 或 /mall', desc: '打开积分商城，点击按钮兑换卡密或核销码' },
  { cmd: '/hb 100 5 [equal|口令]', desc: '发出拼手气 / 等额 / 口令积分红包' },
  { cmd: '抽奖', desc: '查询本群当前所有进行中的抽奖活动并快捷参与' },
  { cmd: '/invite', desc: '生成本人专属 Telegram 入群追踪邀请链接' },
  { cmd: '/invitetop', desc: '查看本群邀请裂变排行榜 Top 10' },
  { cmd: '/report [理由]', desc: '（回复违规消息）向管理员举报违规内容' },
  { cmd: '/mywins（私聊）', desc: '私信机器人查看本人所有中奖兑换码' },
  { cmd: '/myredemptions（私聊）', desc: '查看自己的商城兑换凭证' },
]

const adminCmds = [
  { cmd: '/warn [原因]', desc: '（回复或带ID）警告成员，满阈值自动触发禁言/封禁' },
  { cmd: '/unwarn / /resetwarn', desc: '撤销一次警告 / 清零该成员全部警告记录' },
  { cmd: '/mute [10m|2h|7d]', desc: '按指定时长禁言成员（默认 60 分钟）' },
  { cmd: '/unmute', desc: '立即解除成员禁言状态' },
  { cmd: '/kick', desc: '移出群聊但不拉黑（允许重新入群）' },
  { cmd: '/ban [时长] / /dban', desc: '封禁成员（/dban 同时撤回被回复的违规消息）' },
  { cmd: '/unban', desc: '解除黑名单封禁' },
  { cmd: '/wl / /unwl', desc: '加入 / 移出群白名单（免验证、免过滤、免扣费）' },
  { cmd: '/info', desc: '查看目标群友完整运营档案' },
  { cmd: '/addpoints 50', desc: '回复成员消息增加积分；也可使用 /addpoints 用户ID 50' },
  { cmd: '/removepoints 20', desc: '回复成员消息扣减积分；也可使用 /removepoints 用户ID 20' },
  { cmd: '/admin（私聊）', desc: '查看有权管理的群，并配置验证、外链、转发和签到开关' },
  { cmd: '/use <核销码>', desc: '核销积分商城兑换码或抽奖中奖码' },
  { cmd: '/verifywin <中奖码>（私聊）', desc: '开奖赞助商或管理员私信核销中奖奖品' },
]

function copyCmd(c: string) {
  navigator.clipboard?.writeText(c.split(' ')[0])
  message.success(`已复制指令：${c.split(' ')[0]}`)
}
</script>

<template>
  <div class="space-y-5">
    <h1 class="text-2xl font-bold text-slate-900">📖 群管与成员指令速查手册</h1>

    <div class="text-sm text-slate-600">群内可回复目标消息发送指令，或使用 <code>/ban@机器人用户名</code>、<code>@机器人用户名 ban</code>、<code>@机器人用户名 加积分 50</code> 指定机器人。执行处罚需要群管理员及机器人具备相应权限；匿名管理员请切换个人身份。</div>

    <div class="grid grid-cols-1 lg:grid-cols-2 gap-5">
      <NCard title="👥 全体群友可用指令" class="rounded-xl shadow-sm">
        <NTable size="small" :bordered="false">
          <thead>
            <tr>
              <th>指令 / 触发词</th>
              <th>功能说明</th>
              <th>操作</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="item in memberCmds" :key="item.cmd">
              <td><NTag size="small" type="info" class="font-mono">{{ item.cmd }}</NTag></td>
              <td class="text-xs text-slate-600">{{ item.desc }}</td>
              <td><NButton size="tiny" quaternary @click="copyCmd(item.cmd)">复制</NButton></td>
            </tr>
          </tbody>
        </NTable>
      </NCard>

      <NCard title="👮 群管理员与赞助商指令" class="rounded-xl shadow-sm">
        <NTable size="small" :bordered="false">
          <thead>
            <tr>
              <th>指令 / 参数</th>
              <th>功能说明</th>
              <th>操作</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="item in adminCmds" :key="item.cmd">
              <td><NTag size="small" type="warning" class="font-mono">{{ item.cmd }}</NTag></td>
              <td class="text-xs text-slate-600">{{ item.desc }}</td>
              <td><NButton size="tiny" quaternary @click="copyCmd(item.cmd)">复制</NButton></td>
            </tr>
          </tbody>
        </NTable>
      </NCard>
    </div>
  </div>
</template>
