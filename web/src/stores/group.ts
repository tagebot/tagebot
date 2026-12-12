import { defineStore } from 'pinia'
import { apiFetch } from '../api/client'
import { readMigratingStorageItem, removeMigratingStorageItem, writeMigratingStorageItem } from '../utils/storage'

export const useGroupStore = defineStore('group', {
  state: () => ({
    groups: [] as any[],
    currentGroupId: readMigratingStorageItem('tagebot_current_group_id', 'teleops_current_group_id') || '',
    currentGroup: null as any,
    loading: false,
    saving: false,
    loadVersion: 0,
    selectVersion: 0,
  }),
  actions: {
    async loadGroups() {
      const version = ++this.loadVersion
      this.loading = true
      try {
        const res = await apiFetch('/api/groups')
        // An older request may finish after a deletion-triggered refresh.
        if (version !== this.loadVersion) return
        this.groups = res.groups || []
        const selectableGroups = this.groups.filter((g) => g.chat_type !== 'channel')
        if (selectableGroups.length > 0) {
          const exists = selectableGroups.some((g) => g.id === this.currentGroupId)
          if (!this.currentGroupId || !exists) {
            await this.selectGroup(selectableGroups[0].id)
          } else if (!this.currentGroup || this.currentGroup.id !== this.currentGroupId) {
            await this.selectGroup(this.currentGroupId)
          }
        } else {
          ++this.selectVersion
          this.currentGroupId = ''
          this.currentGroup = null
          removeMigratingStorageItem('tagebot_current_group_id', 'teleops_current_group_id')
        }
      } finally {
        if (version === this.loadVersion) this.loading = false
      }
    },
    async selectGroup(groupId: string) {
      const version = ++this.selectVersion
      this.currentGroupId = groupId
      this.currentGroup = null
      if (!groupId) {
        removeMigratingStorageItem('tagebot_current_group_id', 'teleops_current_group_id')
        return
      }
      writeMigratingStorageItem('tagebot_current_group_id', groupId, 'teleops_current_group_id')
      try {
        const res = await apiFetch(`/api/groups/${groupId}`)
        // Ignore responses for a selection that has since been cleared or changed.
        if (version !== this.selectVersion || this.currentGroupId !== groupId) return
        this.currentGroup = res.group
        this.ensureNestedDefaults()
      } catch (error) {
        if (version !== this.selectVersion || this.currentGroupId !== groupId) return
        if (this.currentGroupId === groupId) {
          this.currentGroupId = ''
          this.currentGroup = null
          removeMigratingStorageItem('tagebot_current_group_id', 'teleops_current_group_id')
        }
        throw error
      }
    },
    ensureNestedDefaults() {
      if (!this.currentGroup?.settings) return
      const s = this.currentGroup.settings
      s.nickname_filter ??= { enabled: false, block_keywords: '', block_regex: '', block_no_username: false, block_links_in_name: false, action: 'kick' }
      s.valid_message ??= { min_chars: 2, exclude_commands: true, exclude_forwards: true, exclude_pure_emoji: true }
      s.force_sub ??= { enabled: false, required_chats: [], prompt_delete_secs: 30 }
      s.lang_whitelist ??= { enabled: false, allowed_scripts: ['zh', 'en', 'digit'], action: 'delete' }
      s.anti_flood ??= { enabled: false, window_secs: 10, max_messages: 6, max_text_length: 1500, action: 'mute', mute_seconds: 600 }
      s.report ??= { enabled: true, command: '举报', auto_delete_threshold: 3, admin_log_chat_id: null }
      s.report.command ??= '举报'
      s.random_drop ??= { enabled: false, chance_percent: 5, min_points: 5, max_points: 20, cooldown_secs: 300 }
      s.speech_streak ??= { enabled: true, milestone_3_bonus: 10, milestone_7_bonus: 30, milestone_30_bonus: 150 }
      s.chat_cost ??= { enabled: false, cost_per_message: 0, cost_with_link: 0 }
      s.lottery ??= {}
      s.service_feedback ??= { enabled: false, due_days: 3, penalty_action: 'none', penalty_points: 50, mute_seconds: 3600, service_label: '老师服务体验' }
    },
    async saveSettings() {
      if (!this.currentGroup) return
      this.saving = true
      try {
        await apiFetch(`/api/groups/${this.currentGroup.id}/settings`, {
          method: 'PUT',
          body: JSON.stringify(this.currentGroup.settings),
        })
      } finally {
        this.saving = false
      }
    },
  },
})
