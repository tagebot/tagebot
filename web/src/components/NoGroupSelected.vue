<script setup lang="ts">
import { useRouter } from 'vue-router'
import { NCard, NEmpty, NButton } from 'naive-ui'

const router = useRouter()
</script>

<template>
  <NCard class="rounded-xl shadow-sm py-10">
    <NEmpty description="尚未选择或发现任何 Telegram 群组">
      <template #extra>
        <div class="text-xs text-slate-500 mb-3">
          请先在「机器人接入管理」中添加 Bot，并将机器人拉入群组设为管理员后发送任意一条消息即可自动纳管。
        </div>
        <NButton type="primary" size="small" @click="router.push('/bots')">
          前往机器人接入管理
        </NButton>
      </template>
    </NEmpty>
  </NCard>
</template>
