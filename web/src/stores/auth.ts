import { defineStore } from 'pinia'
import { apiFetch } from '../api/client'
import { readMigratingStorageItem, removeMigratingStorageItem, writeMigratingStorageItem } from '../utils/storage'

export interface UserInfo {
  id: string
  username: string
  role: 'super_admin' | 'tenant_admin' | 'group_mod'
  totp_enabled: boolean
  is_active: boolean
  telegram_id?: number | null
}

export const useAuthStore = defineStore('auth', {
  state: () => ({
    token: readMigratingStorageItem('tagebot_token', 'teleops_token') || '',
    user: null as UserInfo | null,
  }),
  getters: {
    isLoggedIn: (s) => !!s.token,
    isSuperAdmin: (s) => s.user?.role === 'super_admin',
  },
  actions: {
    setSession(token: string, user: UserInfo) {
      this.token = token
      this.user = user
      writeMigratingStorageItem('tagebot_token', token, 'teleops_token')
    },
    logout() {
      this.token = ''
      this.user = null
      removeMigratingStorageItem('tagebot_token', 'teleops_token')
    },
    async fetchMe() {
      if (!this.token) return
      try {
        const res = await apiFetch('/api/auth/me')
        this.user = res.user
      } catch {
        this.logout()
      }
    },
  },
})
