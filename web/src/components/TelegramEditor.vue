<script setup lang="ts">
import { computed, nextTick, ref } from 'vue'
import { sanitizePreviewHtml } from '../utils/previewHtml'

const props = withDefaults(defineProps<{ value?: string | null, rows?: number, placeholder?: string, maxlength?: number, disabled?: boolean }>(), { value: '', rows: 4, placeholder: '', disabled: false })
const emit = defineEmits<{ (event: 'update:value', value: string): void }>()
const editor = ref<HTMLTextAreaElement | null>(null)
const link = ref('')
const preview = computed(() => sanitizePreviewHtml((props.value || '').replace(/<br\s*\/?\s*>/gi, '\n')))
const tools = [
  { label: '粗体', tag: 'b' }, { label: '斜体', tag: 'i' }, { label: '下划线', tag: 'u' },
  { label: '删除线', tag: 's' }, { label: '隐藏', tag: 'tg-spoiler' },
  { label: '代码', tag: 'code' }, { label: '代码块', tag: 'pre' }, { label: '引用', tag: 'blockquote' },
]

function wrap(tag: string, attribute = '') {
  const el = editor.value
  if (!el || props.disabled) return
  const text = props.value || ''
  const start = el.selectionStart
  const end = el.selectionEnd
  const open = `<${tag}${attribute}>`
  const close = `</${tag}>`
  const next = text.slice(0, start) + open + text.slice(start, end) + close + text.slice(end)
  if (props.maxlength && next.length > props.maxlength) return
  emit('update:value', next)
  nextTick(() => { el.focus(); el.setSelectionRange(start + open.length, end + open.length) })
}

function insertLink() {
  const url = link.value.trim()
  if (!/^(https?:\/\/|tg:\/\/)/i.test(url)) return
  wrap('a', ` href="${url.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;').replace(/>/g, '&gt;')}"`)
}
</script>

<template>
  <div class="telegram-editor w-full">
    <div class="flex flex-wrap gap-1 mb-2" role="toolbar" aria-label="Telegram 消息格式">
      <button v-for="tool in tools" :key="tool.tag" type="button" :disabled="disabled" class="rounded border px-2 py-1 text-xs hover:bg-slate-100 disabled:opacity-50" @mousedown.prevent @click="wrap(tool.tag)">{{ tool.label }}</button>
    </div>
    <div class="flex gap-1 mb-2">
      <input v-model="link" :disabled="disabled" aria-label="链接地址" placeholder="https:// 或 tg:// 链接" class="min-w-0 flex-1 rounded border px-2 py-1 text-sm" />
      <button type="button" :disabled="disabled || !/^(https?:\/\/|tg:\/\/)/i.test(link.trim())" class="rounded border px-2 py-1 text-xs disabled:opacity-50" @mousedown.prevent @click="insertLink">链接</button>
    </div>
    <textarea ref="editor" :value="value || ''" :rows="rows" :placeholder="placeholder" :maxlength="maxlength" :disabled="disabled" aria-label="Telegram 消息内容" class="w-full rounded border px-3 py-2 text-sm" @input="emit('update:value', ($event.target as HTMLTextAreaElement).value)" />
    <details class="mt-1 text-xs text-slate-600"><summary class="cursor-pointer">查看格式预览</summary><div class="mt-2 rounded bg-slate-100 p-3 whitespace-pre-wrap break-words" v-html="preview" /></details>
  </div>
</template>
