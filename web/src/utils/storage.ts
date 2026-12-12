export function readMigratingStorageItem(key: string, legacyKey: string): string | null {
  const value = localStorage.getItem(key)
  if (value !== null) {
    localStorage.removeItem(legacyKey)
    return value
  }

  const legacyValue = localStorage.getItem(legacyKey)
  if (legacyValue !== null) {
    localStorage.setItem(key, legacyValue)
    localStorage.removeItem(legacyKey)
  }
  return legacyValue
}

export function writeMigratingStorageItem(key: string, value: string, legacyKey: string): void {
  localStorage.setItem(key, value)
  localStorage.removeItem(legacyKey)
}

export function removeMigratingStorageItem(key: string, legacyKey: string): void {
  localStorage.removeItem(key)
  localStorage.removeItem(legacyKey)
}
