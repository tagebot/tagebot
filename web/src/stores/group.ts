import { defineStore } from 'pinia'
import { apiFetch } from '../api/client'

export const useGroupStore = defineStore('group', {
  state: () => ({
    groups: [] as any[],
    currentGroupId: localStorage.getItem('teleops_current_group_id') || '',
    currentGroup: null as any,
    loading: false,
    saving: false,
  }),
  actions: {
    async loadGroups() {
      this.loading = true
      try {
        const res = await apiFetch('/api/groups')
        this.groups = res.groups || []
        if (this.groups.length > 0) {
          const exists = this.groups.some((g) => g.id === this.currentGroupId)
          if (!this.currentGroupId || !exists) {
            await this.selectGroup(this.groups[0].id)
          } else if (!this.currentGroup || this.currentGroup.id !== this.currentGroupId) {
            await this.selectGroup(this.currentGroupId)
          }
        } else {
          this.currentGroupId = ''
          this.currentGroup = null
        }
      } finally {
        this.loading = false
      }
    },
    async selectGroup(groupId: string) {
      this.currentGroupId = groupId
      localStorage.setItem('teleops_current_group_id', groupId)
      if (!groupId) {
        this.currentGroup = null
        return
      }
      const res = await apiFetch(`/api/groups/${groupId}`)
      this.currentGroup = res.group
      this.ensureNestedDefaults()
    },
    ensureNestedDefaults() {
      if (!this.currentGroup?.settings) return
      const s = this.currentGroup.settings
      s.nickname_filter ??= { enabled: false, block_keywords: '', block_regex: '', block_no_username: false, block_links_in_name: false, action: 'kick' }
      s.valid_message ??= { min_chars: 2, exclude_commands: true, exclude_forwards: true, exclude_pure_emoji: true }
      s.force_sub ??= { enabled: false, required_chats: [], prompt_delete_secs: 30 }
      s.lang_whitelist ??= { enabled: false, allowed_scripts: ['zh', 'en', 'digit'], action: 'delete' }
      s.anti_flood ??= { enabled: false, window_secs: 10, max_messages: 6, max_text_length: 1500, action: 'mute', mute_seconds: 600 }
      s.report ??= { enabled: true, auto_delete_threshold: 3, admin_log_chat_id: null }
      s.random_drop ??= { enabled: false, chance_percent: 5, min_points: 5, max_points: 20, cooldown_secs: 300 }
      s.speech_streak ??= { enabled: true, milestone_3_bonus: 10, milestone_7_bonus: 30, milestone_30_bonus: 150 }
      s.chat_cost ??= { enabled: false, cost_per_message: 0, cost_with_link: 0 }
      s.lottery ??= {}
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
