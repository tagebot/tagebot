<script setup lang="ts">
import { ref } from 'vue'
import { NCard, NForm, NFormItem, NInputNumber, NButton, NAlert, useMessage } from 'naive-ui'
import { apiFetch } from '../api/client'
import { useGroupStore } from '../stores/group'
import { useAuthStore } from '../stores/auth'
import NoGroupSelected from '../components/NoGroupSelected.vue'
import { readMigratingStorageItem, removeMigratingStorageItem, writeMigratingStorageItem } from '../utils/storage'

const groupStore = useGroupStore()
const auth = useAuthStore()
const message = useMessage()
const loading = ref(false)
const form = ref({
  old_tg_user_id: null as number | null,
  new_tg_user_id: null as number | null,
  fee_percent: 0,
})

async function submit() {
  if (!groupStore.currentGroupId || !form.value.old_tg_user_id || !form.value.new_tg_user_id) {
    message.warning('请填写完整的原账号与目标新账号 Telegram ID')
    return
  }
  // Preserve the operation ID across timeouts/reloads so a retry cannot
  // transfer newly received points a second time.
  if (!auth.user?.id) {
    message.warning('正在加载账户信息，请稍后重试')
    return
  }
  const payloadKey = JSON.stringify([auth.user.id, groupStore.currentGroupId, form.value.old_tg_user_id, form.value.new_tg_user_id, form.value.fee_percent])
  const storageKey = `tagebot:pending-transfer:${payloadKey}`
  const legacyStorageKey = storageKey.replace('tagebot:', 'teleops:')
  let requestId = readMigratingStorageItem(storageKey, legacyStorageKey)
  if (!requestId) {
    const bytes = new Uint8Array(16)
    crypto.getRandomValues(bytes)
    requestId = Array.from(bytes, b => b.toString(16).padStart(2, '0')).join('')
    writeMigratingStorageItem(storageKey, requestId, legacyStorageKey)
  }
  loading.value = true
  try {
    const res = await apiFetch(`/api/groups/${groupStore.currentGroupId}/members/inherit`, {
      method: 'POST',
      body: JSON.stringify({ ...form.value, request_id: requestId }),
    })
    message.success(`资产迁移成功！实际到账 ${res.transferred} 积分（迁移后余额：${res.new_balance}）`)
    removeMigratingStorageItem(storageKey, legacyStorageKey)
    form.value = { old_tg_user_id: null, new_tg_user_id: null, fee_percent: 0 }
  } catch (e: any) {
    message.error(e.message)
  } finally {
    loading.value = false
  }
}
</script>

<template>
  <div class="space-y-4">
    <h1 class="text-2xl font-bold text-slate-900">🔄 群友积分与资产继承</h1>
    <NoGroupSelected v-if="!groupStore.currentGroup" />

    <NCard v-else class="rounded-xl shadow-sm max-w-xl">
      <NAlert type="warning" class="mb-4" :show-icon="false">
        将旧 Telegram 账号的<b>积分、累计签到数、最高连签与有效发言数</b>一键原子迁移至新账号；迁移完成后旧账号资产自动清零并写入双向流水与审计日志。
      </NAlert>
      <NForm>
        <NFormItem label="原账号 Telegram User ID（迁出后清零）">
          <NInputNumber v-model:value="form.old_tg_user_id" :show-button="false" placeholder="输入旧号数字 ID" class="w-full" />
        </NFormItem>
        <NFormItem label="目标新账号 Telegram User ID">
          <NInputNumber v-model:value="form.new_tg_user_id" :show-button="false" placeholder="输入新号数字 ID" class="w-full" />
        </NFormItem>
        <NFormItem label="迁移手续费比例 (0% - 100%)">
          <NInputNumber v-model:value="form.fee_percent" :min="0" :max="100" class="w-full" />
        </NFormItem>
        <NButton type="warning" block size="large" :loading="loading" @click="submit">
          确认执行积分继承迁移
        </NButton>
      </NForm>
    </NCard>
  </div>
</template>
