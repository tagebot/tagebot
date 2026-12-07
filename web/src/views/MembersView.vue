<script setup lang="ts">
import { ref, onMounted, watch } from 'vue'
import {
  NCard, NInput, NButton, NSpace, NTag, NModal, NForm, NFormItem,
  NInputNumber, NTable, NEmpty, NCheckbox, NCheckboxGroup, useMessage
} from 'naive-ui'
import { apiFetch } from '../api/client'
import { useGroupStore } from '../stores/group'
import NoGroupSelected from '../components/NoGroupSelected.vue'
import { pointsLevelProgress } from '../utils/pointsLevels'

const groupStore = useGroupStore()
const message = useMessage()
const search = ref('')
const members = ref<any[]>([])
const syncingTag = ref<number | null>(null)
let membersRequest = 0
const levelFor = (member: any) => pointsLevelProgress(member.points, groupStore.currentGroup?.settings?.points_levels)
const pointsModal = ref({
  show: false,
  tg_user_id: 0,
  name: '',
  delta: 10,
  remark: '',
})
const customTagModal = ref({ show: false, tg_user_id: 0, name: '', tag_ids: [] as string[] })

async function loadMembers() {
  const request = ++membersRequest
  const groupId = groupStore.currentGroupId
  members.value = []
  if (!groupId) return
  try {
    const q = search.value ? `?search=${encodeURIComponent(search.value)}` : ''
    const res = await apiFetch(`/api/groups/${groupId}/members${q}`)
    if (request !== membersRequest || groupStore.currentGroupId !== groupId) return
    members.value = res.members || []
  } catch (e: any) {
    if (request !== membersRequest || groupStore.currentGroupId !== groupId) return
    message.error(e.message)
  }
}

watch(() => groupStore.currentGroupId, () => {
  pointsModal.value.show = false
  customTagModal.value.show = false
  search.value = ''
  void loadMembers()
}, { flush: 'sync' })
onMounted(loadMembers)

async function syncLevelTag(tgUserId: number) {
  const groupId = groupStore.currentGroupId
  if (!groupId || syncingTag.value !== null) return
  syncingTag.value = tgUserId
  try {
    const result = await apiFetch(`/api/groups/${groupId}/members/${tgUserId}/level-tag`, { method: 'POST' })
    if (groupStore.currentGroupId !== groupId) return
    if (result.status === 'skipped') message.warning('该成员不适用普通成员标签，已跳过同步')
    else message.success(result.status === 'unchanged' ? 'Telegram 标签已是当前等级' : `已同步 Telegram 标签：${result.tag}`)
  } catch (error: any) {
    if (groupStore.currentGroupId === groupId) message.error(error.message || '标签同步失败')
  } finally { syncingTag.value = null }
}

async function submitPoints() {
  if (!groupStore.currentGroupId) return
  try {
    await apiFetch(`/api/groups/${groupStore.currentGroupId}/members/${pointsModal.value.tg_user_id}/points`, {
      method: 'POST',
      body: JSON.stringify({ delta: pointsModal.value.delta, remark: pointsModal.value.remark }),
    })
    message.success('积分调整成功')
    pointsModal.value.show = false
    await loadMembers()
  } catch (e: any) {
    message.error(e.message)
  }
}

async function doAction(tgUserId: number, action: string) {
  if (!groupStore.currentGroupId) return
  try {
    await apiFetch(`/api/groups/${groupStore.currentGroupId}/members/${tgUserId}/action`, {
      method: 'POST',
      body: JSON.stringify({ action, mute_minutes: 60 }),
    })
    message.success(`操作 ${action} 已执行`)
    await loadMembers()
  } catch (e: any) {
    message.error(e.message)
  }
}

function editCustomTags(member: any) {
  customTagModal.value = {
    show: true,
    tg_user_id: member.tg_user_id,
    name: member.first_name || member.username || String(member.tg_user_id),
    tag_ids: [...(member.custom_tag_ids || [])],
  }
}

async function saveCustomTags() {
  const groupId = groupStore.currentGroupId
  if (!groupId) return
  try {
    const result = await apiFetch(`/api/groups/${groupId}/members/${customTagModal.value.tg_user_id}/custom-tags`, {
      method: 'PUT',
      body: JSON.stringify({ tag_ids: customTagModal.value.tag_ids }),
    })
    if (groupStore.currentGroupId !== groupId) return
    const member = members.value.find(m => m.tg_user_id === customTagModal.value.tg_user_id)
    if (member) {
      member.custom_tags = result.custom_tags || []
      member.custom_tag_ids = result.tag_ids || []
    }
    if (result.warning) message.warning(result.warning)
    else message.success('成员标签已更新')
    customTagModal.value.show = false
  } catch (error: any) {
    message.error(error.message || '成员标签保存失败')
  }
}
</script>

<template>
  <div class="space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <h1 class="text-2xl font-bold text-slate-900">📇 群成员档案库</h1>
      <NSpace>
        <NInput v-model:value="search" placeholder="搜索昵称 / @username / ID" class="w-60" @keyup.enter="loadMembers" />
        <NButton type="primary" @click="loadMembers">查询成员</NButton>
      </NSpace>
    </div>

    <NoGroupSelected v-if="!groupStore.currentGroup" />

    <NCard v-else class="rounded-xl shadow-sm">
      <NEmpty v-if="members.length === 0" description="暂无群成员记录" />
      <NTable v-else :bordered="false" :single-line="false" size="small">
        <thead>
          <tr>
            <th>成员昵称</th>
            <th>Telegram ID</th>
            <th>积分余额</th>
            <th>等级 / 升级进度</th>
            <th>签到（累计/连签）</th>
            <th>有效发言</th>
            <th>状态标签</th>
            <th>自定义标签</th>
            <th>快捷治理操作</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="m in members" :key="m.id">
            <td>
              <div class="font-medium">{{ m.first_name }} {{ m.last_name }}</div>
              <div class="text-xs text-slate-400">{{ m.username ? '@' + m.username : '-' }}</div>
            </td>
            <td class="font-mono text-xs">{{ m.tg_user_id }}</td>
            <td class="font-bold text-indigo-600">{{ m.points }}</td>
            <td>
              <NTag size="small" type="info">{{ levelFor(m).label }}</NTag>
              <div class="mt-1 text-xs text-slate-500">{{ levelFor(m).next_label ? `距「${levelFor(m).next_label}」还需 ${levelFor(m).points_to_next} 分` : '已达到最高等级' }}</div>
            </td>
            <td>{{ m.total_checkins }} / {{ m.checkin_streak }}天</td>
            <td>{{ m.message_count }}</td>
            <td>
              <NSpace size="small">
                <NTag v-if="m.is_whitelisted" size="small" type="success">白名单</NTag>
                <NTag v-if="m.is_muted" size="small" type="warning">禁言中</NTag>
                <NTag v-if="m.is_banned" size="small" type="error">已封禁</NTag>
                <NTag v-if="m.warns_count > 0" size="small" type="warning">警告 {{ m.warns_count }}</NTag>
              </NSpace>
            </td>
            <td>
              <NSpace size="small">
                <NTag v-for="tag in m.custom_tags || []" :key="tag" size="small" type="success">{{ tag }}</NTag>
                <span v-if="!(m.custom_tags || []).length" class="text-xs text-slate-400">-</span>
              </NSpace>
            </td>
            <td>
              <NSpace size="small">
                <NButton
                  size="tiny"
                  type="primary"
                  secondary
                  @click="pointsModal = { show: true, tg_user_id: m.tg_user_id, name: m.first_name || String(m.tg_user_id), delta: 10, remark: '' }"
                >
                  调积分
                </NButton>
                <NButton v-if="(groupStore.currentGroup.settings.custom_user_tags || []).length" size="tiny" @click="editCustomTags(m)">编辑自定义标签</NButton>
                <NButton v-if="groupStore.currentGroup.settings.telegram_level_tags_enabled" size="tiny" :loading="syncingTag === m.tg_user_id" :disabled="syncingTag !== null" @click="syncLevelTag(m.tg_user_id)">同步等级标签</NButton>
                <NButton size="tiny" @click="doAction(m.tg_user_id, m.is_whitelisted ? 'unwhitelist' : 'whitelist')">
                  {{ m.is_whitelisted ? '移白名单' : '加白名单' }}
                </NButton>
                <NButton v-if="m.warns_count > 0" size="tiny" @click="doAction(m.tg_user_id, 'reset_warns')">
                  清零警告
                </NButton>
                <NButton size="tiny" type="warning" @click="doAction(m.tg_user_id, m.is_muted ? 'unmute' : 'mute')">
                  {{ m.is_muted ? '解禁' : '禁言1h' }}
                </NButton>
                <NButton size="tiny" type="error" @click="doAction(m.tg_user_id, m.is_banned ? 'unban' : 'ban')">
                  {{ m.is_banned ? '解封' : '封禁' }}
                </NButton>
              </NSpace>
            </td>
          </tr>
        </tbody>
      </NTable>
    </NCard>

    <NModal v-model:show="pointsModal.show" preset="card" :title="`调整积分：${pointsModal.name}`" class="max-w-md">
      <NForm>
        <NFormItem label="积分变动值（正数增加，负数扣除）">
          <NInputNumber v-model:value="pointsModal.delta" class="w-full" />
        </NFormItem>
        <NFormItem label="备注说明">
          <NInput v-model:value="pointsModal.remark" placeholder="例如：活动奖励" />
        </NFormItem>
        <NButton type="primary" block @click="submitPoints">确认提交</NButton>
      </NForm>
    </NModal>

    <NModal v-model:show="customTagModal.show" preset="card" :title="`设置成员标签：${customTagModal.name}`" class="max-w-md">
      <div v-if="(groupStore.currentGroup?.settings?.custom_user_tags || []).length">
        <p class="mb-3 text-sm text-slate-600">选择要绑定到该成员的标签，可多选。</p>
        <NCheckboxGroup v-model:value="customTagModal.tag_ids">
          <NSpace vertical>
            <NCheckbox v-for="tag in groupStore.currentGroup?.settings?.custom_user_tags || []" :key="tag.id" :value="tag.id" :label="tag.label" />
          </NSpace>
        </NCheckboxGroup>
        <NButton class="mt-5" type="primary" block @click="saveCustomTags">保存成员标签</NButton>
      </div>
      <NEmpty v-else description="请先在群友标签级别管理中创建标签" />
    </NModal>
  </div>
</template>
