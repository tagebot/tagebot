import { createRouter, createWebHistory } from 'vue-router'
import MainLayout from '../layouts/MainLayout.vue'
import LoginView from '../views/LoginView.vue'
import DashboardView from '../views/DashboardView.vue'
import BotsView from '../views/BotsView.vue'
import GroupsListView from '../views/GroupsListView.vue'
import OnboardingVerifyView from '../views/OnboardingVerifyView.vue'
import OnboardingNicknameView from '../views/OnboardingNicknameView.vue'
import ModerationAntiSpamView from '../views/ModerationAntiSpamView.vue'
import ModerationFiltersView from '../views/ModerationFiltersView.vue'
import ModerationAutoReplyView from '../views/ModerationAutoReplyView.vue'
import ModerationReportsView from '../views/ModerationReportsView.vue'
import CurfewView from '../views/CurfewView.vue'
import AiReplyView from '../views/AiReplyView.vue'
import MembersView from '../views/MembersView.vue'
import EngagementCheckinView from '../views/EngagementCheckinView.vue'
import EngagementInteractiveView from '../views/EngagementInteractiveView.vue'
import CommandsGuideView from '../views/CommandsGuideView.vue'
import PointsRulesView from '../views/PointsRulesView.vue'
import PointsLevelsView from '../views/PointsLevelsView.vue'
import PointsLedgerView from '../views/PointsLedgerView.vue'
import PointsInheritView from '../views/PointsInheritView.vue'
import PointsRedPacketsView from '../views/PointsRedPacketsView.vue'
import MallItemsView from '../views/MallItemsView.vue'
import MallRedemptionsView from '../views/MallRedemptionsView.vue'
import GrowthInvitesView from '../views/GrowthInvitesView.vue'
import GrowthBroadcastView from '../views/GrowthBroadcastView.vue'
import LotteriesView from '../views/LotteriesView.vue'
import LotteryGlobalConfigView from '../views/LotteryGlobalConfigView.vue'
import GlobalConfigView from '../views/GlobalConfigView.vue'
import UsersView from '../views/UsersView.vue'
import AuditLogsView from '../views/AuditLogsView.vue'
import AccountSecurityView from '../views/AccountSecurityView.vue'
import ServiceFeedbackView from '../views/ServiceFeedbackView.vue'

const router = createRouter({
  history: createWebHistory(),
  routes: [
    { path: '/login', name: 'login', component: LoginView },
    {
      path: '/',
      component: MainLayout,
      meta: { requiresAuth: true },
      children: [
        // 1. 运营工作台
        { path: '', name: 'dashboard', component: DashboardView },
        { path: 'bots', name: 'bots', component: BotsView },
        { path: 'groups-list', name: 'groups-list', component: GroupsListView },

        // 2. 入群与安全风控
        { path: 'onboarding/verify', name: 'onboarding-verify', component: OnboardingVerifyView },
        { path: 'onboarding/nickname', name: 'onboarding-nickname', component: OnboardingNicknameView },
        { path: 'moderation/anti-spam', name: 'mod-antispam', component: ModerationAntiSpamView },
        { path: 'moderation/filters', name: 'mod-filters', component: ModerationFiltersView },
        { path: 'moderation/auto-reply', name: 'mod-autoreply', component: ModerationAutoReplyView },
        { path: 'moderation/reports', name: 'mod-reports', component: ModerationReportsView },
        { path: 'moderation/curfew', name: 'mod-curfew', component: CurfewView },

        // 3. 群友与活跃治理
        { path: 'members/list', name: 'members-list', component: MembersView },
        { path: 'engagement/checkin', name: 'engagement-checkin', component: EngagementCheckinView },
        { path: 'engagement/interactive', name: 'engagement-interactive', component: EngagementInteractiveView },
        { path: 'commands-guide', name: 'commands-guide', component: CommandsGuideView },

        // 4. 积分经济与红包
        { path: 'points/rules', name: 'points-rules', component: PointsRulesView },
        { path: 'points/levels', name: 'points-levels', component: PointsLevelsView },
        { path: 'points/ledger', name: 'points-ledger', component: PointsLedgerView },
        { path: 'points/inherit', name: 'points-inherit', component: PointsInheritView },
        { path: 'points/red-packets', name: 'points-red-packets', component: PointsRedPacketsView },

        // 5. 积分商城与卡密
        { path: 'mall/items', name: 'mall-items', component: MallItemsView },
        { path: 'mall/redemptions', name: 'mall-redemptions', component: MallRedemptionsView },

        // 6. 邀请裂变与广播
        { path: 'growth/invites', name: 'growth-invites', component: GrowthInvitesView },
        { path: 'growth/broadcast', name: 'growth-broadcast', component: GrowthBroadcastView },

        // 7. 抽奖活动中心
        { path: 'lotteries/list', name: 'lotteries-list', component: LotteriesView },
        { path: 'lotteries/create', name: 'lotteries-create', component: LotteriesView },
        { path: 'lotteries/config', name: 'lotteries-config', component: LotteryGlobalConfigView },
        { path: 'service-feedback', name: 'service-feedback', component: ServiceFeedbackView },

        // 8. 平台与安全中心
        { path: 'system/global', name: 'system-global', component: GlobalConfigView },
        { path: 'system/ai', name: 'system-ai', component: AiReplyView },
        { path: 'system/users', name: 'system-users', component: UsersView },
        { path: 'system/audit', name: 'system-audit', component: AuditLogsView },
        { path: 'system/security', name: 'system-security', component: AccountSecurityView },

        // Backwards-compatible legacy redirects
        { path: 'groups', redirect: '/onboarding/verify' },
        { path: 'members', redirect: '/members/list' },
        { path: 'mall', redirect: '/mall/items' },
        { path: 'lotteries', redirect: '/lotteries/list' },
        { path: 'global-config', redirect: '/system/global' },
        { path: 'users', redirect: '/system/security' },
      ],
    },
  ],
})

router.beforeEach((to) => {
  const token = localStorage.getItem('tagebot_token')
  if (to.meta.requiresAuth && !token) {
    return '/login'
  }
  if (to.path === '/login' && token && !to.query.group_id) {
    return '/'
  }
  return true
})

export default router
