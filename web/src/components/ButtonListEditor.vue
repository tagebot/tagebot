<script setup lang="ts">
import { NButton, NInput } from 'naive-ui'

export interface CustomBtn {
  text: string
  url: string
  callback_data: string
}

const props = defineProps<{
  modelValue: CustomBtn[]
}>()

const emit = defineEmits<{
  (e: 'update:modelValue', v: CustomBtn[]): void
}>()

function addBtn() {
  emit('update:modelValue', [...(props.modelValue || []), { text: '', url: '', callback_data: '' }])
}

function removeBtn(idx: number) {
  const next = [...(props.modelValue || [])]
  next.splice(idx, 1)
  emit('update:modelValue', next)
}
</script>

<template>
  <div class="space-y-2 w-full">
    <div v-for="(btn, idx) in modelValue" :key="idx" class="grid grid-cols-12 gap-2 items-center">
      <NInput v-model:value="btn.text" placeholder="按钮文字（如：前往官网）" size="small" class="col-span-4" />
      <NInput v-model:value="btn.url" placeholder="跳转链接 https://...（优先）" size="small" class="col-span-4" />
      <NInput v-model:value="btn.callback_data" placeholder="或回调数据（可选）" size="small" class="col-span-3" />
      <NButton size="tiny" type="error" quaternary class="col-span-1" @click="removeBtn(idx)">删</NButton>
    </div>
    <NButton size="tiny" dashed @click="addBtn">+ 添加自定义按钮</NButton>
  </div>
</template>
