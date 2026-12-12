<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from 'vue'

const props = defineProps<{ botUsername: string }>()
const emit = defineEmits<{ authenticated: [authData: Record<string, unknown>] }>()

const root = ref<HTMLElement | null>(null)
let callbackName = ''
let script: HTMLScriptElement | null = null

onMounted(() => {
  const username = props.botUsername.trim().replace(/^@/, '')
  if (!username || !root.value) return

  callbackName = `tagebotTelegramAuth_${Math.random().toString(36).slice(2)}`
  ;(window as any)[callbackName] = (authData: Record<string, unknown>) => emit('authenticated', authData)
  script = document.createElement('script')
  script.async = true
  script.src = 'https://telegram.org/js/telegram-widget.js?22'
  script.dataset.telegramLogin = username
  script.dataset.size = 'large'
  script.dataset.userpic = 'false'
  script.dataset.requestAccess = 'write'
  script.dataset.onauth = `${callbackName}(user)`
  root.value.appendChild(script)
})

onBeforeUnmount(() => {
  if (callbackName) delete (window as any)[callbackName]
  script?.remove()
})
</script>

<template>
  <div ref="root" class="flex min-h-11 justify-center" />
</template>
