import { readMigratingStorageItem, removeMigratingStorageItem } from '../utils/storage'

const API_BASE = import.meta.env.VITE_API_BASE || ''

export async function apiFetch<T = any>(
  path: string,
  options: RequestInit = {}
): Promise<T> {
  const token = readMigratingStorageItem('tagebot_token', 'teleops_token')
  const headers: Record<string, string> = {
    'Content-Type': 'application/json',
    ...(options.headers as Record<string, string> || {}),
  }
  if (token) {
    headers['Authorization'] = `Bearer ${token}`
  }

  const resp = await fetch(`${API_BASE}${path}`, {
    ...options,
    headers,
  })

  const data = await resp.json().catch(() => ({ ok: false, error: resp.statusText }))
  if (resp.status === 401 && !path.startsWith('/api/auth/login')) {
    removeMigratingStorageItem('tagebot_token', 'teleops_token')
    if (window.location.pathname !== '/login') {
      window.location.href = '/login'
    }
  }
  if (!resp.ok && !data.require_2fa) {
    throw new Error(data.error || `HTTP ${resp.status}`)
  }
  return data as T
}
