<script setup lang="ts">
import { ref, onMounted, watch } from 'vue'
import {
  NCard, NSelect, NTabs, NTabPane, NButton, NModal, NForm, NFormItem,
  NInput, NInputNumber, NSwitch, NTag, NSpace, NTable, NEmpty, useMessage
} from 'naive-ui'
import { apiFetch } from '../api/client'

const message = useMessage()
const groups = ref<any[]>([])
const selectedGroupId = ref<string | null>(null)
const items = ref<any[]>([])
const redemptions = ref<any[]>([])
const showCreate = ref(false)
const verifyCode = ref('')
const cdkeyModal = ref({ show: false, itemId: '', itemTitle: '', text: '' })
const form = ref({
  title: '',
  description: '',
  cost_points: 100,
  stock: -1,
})

async function loadGroups() {
  const res = await apiFetch('/api/groups')
  groups.value = res.groups || []
  if (groups.value.length > 0 && !selectedGroupId.value) {
    selectedGroupId.value = groups.value[0].id
  }
}

async function loadMallData() {
  if (!selectedGroupId.value) return
  try {
    const [iRes, rRes] = await Promise.all([
      apiFetch(`/api/groups/${selectedGroupId.value}/mall/items`),
      apiFetch(`/api/groups/${selectedGroupId.value}/mall/redemptions`),
    ])
    items.value = iRes.items || []
    redemptions.value = rRes.redemptions || []
  } catch (e: any) {
    message.error(e.message)
  }
}

watch(selectedGroupId, loadMallData)
onMounted(loadGroups)

async function createItem() {
  if (!selectedGroupId.value) return
  try {
    await apiFetch(`/api/groups/${selectedGroupId.value}/mall/items`, {
      method: 'POST',
      body: JSON.stringify(form.value),
    })
    message.success('商品已上架')
    showCreate.value = false
    form.value = { title: '', description: '', cost_points: 100, stock: -1 }
    await loadMallData()
  } catch (e: any) {
    message.error(e.message)
  }
}

async function toggleItem(item: any) {
  if (!selectedGroupId.value) return
  try {
    await apiFetch(`/api/groups/${selectedGroupId.value}/mall/items/${item.id}`, {
      method: 'PUT',
      body: JSON.stringify({ is_active: !item.is_active }),
    })
    message.success(item.is_active ? '已下架' : '已上架')
    await loadMallData()
  } catch (e: any) {
    message.error(e.message)
  }
}

async function deleteItem(itemId: string) {
  if (!selectedGroupId.value) return
  try {
    await apiFetch(`/api/groups/${selectedGroupId.value}/mall/items/${itemId}`, { method: 'DELETE' })
    message.success('商品已删除')
    await loadMallData()
  } catch (e: any) {
    message.error(e.message)
  }
}

async function redeemByCode(code?: string) {
  const c = (code || verifyCode.value).trim()
  if (!c) return
  try {
    await apiFetch('/api/mall/redeem-code', {
      method: 'POST',
      body: JSON.stringify({ code: c }),
    })
    message.success(`核销码 ${c} 核销成功！`)
    verifyCode.value = ''
    await loadMallData()
  } catch (e: any) {
    message.error(e.message)
  }
}

async function importCdKeys() {
  if (!selectedGroupId.value || !cdkeyModal.value.itemId) return
  const codes = cdkeyModal.value.text.split('\n').map((s) => s.trim()).filter(Boolean)
  if (codes.length === 0) return
  try {
    const res = await apiFetch(`/api/groups/${selectedGroupId.value}/mall/items/${cdkeyModal.value.itemId}/cdkeys`, {
      method: 'POST',
      body: JSON.stringify({ codes }),
    })
    message.success(`成功导入 ${res.added} 条虚拟卡密（当前可用库存：${res.available}）`)
    cdkeyModal.value.show = false
    cdkeyModal.value.text = ''
  } catch (e: any) {
    message.error(e.message)
  }
}
</script>

<template>
  <div class="space-y-4">
    <div class="flex flex-wrap items-center justify-between gap-3">
      <h1 class="text-2xl font-bold text-slate-900">🛒 积分商城与核销码</h1>
      <NSpace>
        <NSelect
          v-model:value="selectedGroupId"
          class="w-64"
          placeholder="选择群组"
          :options="groups.map(g => ({ label: g.title, value: g.id }))"
        />
        <NButton type="primary" :disabled="!selectedGroupId" @click="showCreate = true">+ 上架商品</NButton>
      </NSpace>
    </div>

    <NCard class="rounded-xl shadow-sm">
      <NTabs type="line" animated>
        <NTabPane name="items" tab="🎁 商城商品列表">
          <NEmpty v-if="items.length === 0" description="暂无上架商品，群友发送 /shop 可查看并兑换" />
          <NTable v-else size="small" :bordered="false">
            <thead>
              <tr>
                <th>商品名称</th>
                <th>说明</th>
                <th>所需积分</th>
                <th>库存</th>
                <th>状态</th>
                <th>操作</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="it in items" :key="it.id">
                <td class="font-semibold">{{ it.title }}</td>
                <td class="text-xs text-slate-500">{{ it.description || '-' }}</td>
                <td class="font-bold text-indigo-600">{{ it.cost_points }}</td>
                <td>{{ it.stock < 0 ? '不限量' : it.stock }}</td>
                <td>
                  <NTag :type="it.is_active ? 'success' : 'default'" size="small">
                    {{ it.is_active ? '上架中' : '已下架' }}
                  </NTag>
                </td>
                <td>
                  <NSpace size="small">
                    <NButton size="tiny" type="info" secondary @click="cdkeyModal = { show: true, itemId: it.id, itemTitle: it.title, text: '' }">
                      🔑 导入卡密
                    </NButton>
                    <NButton size="tiny" @click="toggleItem(it)">{{ it.is_active ? '下架' : '上架' }}</NButton>
                    <NButton size="tiny" type="error" quaternary @click="deleteItem(it.id)">删除</NButton>
                  </NSpace>
                </td>
              </tr>
            </tbody>
          </NTable>
        </NTabPane>

        <NTabPane name="redemptions" tab="🔑 核销码与兑换记录">
          <div class="flex gap-2 mb-4 max-w-md">
            <NInput v-model:value="verifyCode" placeholder="输入核销码（如 EW-8F3K9A2B）" @keyup.enter="redeemByCode()" />
            <NButton type="primary" @click="redeemByCode()">立即核销</NButton>
          </div>
          <NEmpty v-if="redemptions.length === 0" description="暂无兑换记录" />
          <NTable v-else size="small" :bordered="false">
            <thead>
              <tr>
                <th>核销码</th>
                <th>商品</th>
                <th>兑换人</th>
                <th>消耗积分</th>
                <th>状态</th>
                <th>核销人</th>
                <th>操作</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="r in redemptions" :key="r.id">
                <td class="font-mono font-bold">{{ r.redeem_code }}</td>
                <td>{{ r.item_title }}</td>
                <td>{{ r.display_name }} ({{ r.tg_user_id }})</td>
                <td>{{ r.cost_points }}</td>
                <td>
                  <NTag :type="r.status === 'used' ? 'success' : 'warning'" size="small">
                    {{ r.status === 'used' ? '已核销' : '待核销' }}
                  </NTag>
                </td>
                <td>{{ r.used_by || '-' }}</td>
                <td>
                  <NButton v-if="r.status === 'pending'" size="tiny" type="primary" @click="redeemByCode(r.redeem_code)">
                    一键核销
                  </NButton>
                </td>
              </tr>
            </tbody>
          </NTable>
        </NTabPane>
      </NTabs>
    </NCard>

    <NModal v-model:show="cdkeyModal.show" preset="card" :title="`🔑 批量导入虚拟卡密：${cdkeyModal.itemTitle}`" class="max-w-lg">
      <NForm>
        <NFormItem label="卡密列表（每行一条，兑换时自动出库私信发放）">
          <NInput v-model:value="cdkeyModal.text" type="textarea" :rows="6" placeholder="KEY-001&#10;KEY-002&#10;KEY-003" />
        </NFormItem>
        <NButton type="primary" block @click="importCdKeys">确认批量入库</NButton>
      </NForm>
    </NModal>

    <NModal v-model:show="showCreate" preset="card" title="上架积分商城商品" class="max-w-lg">
      <NForm>
        <NFormItem label="商品名称">
          <NInput v-model:value="form.title" placeholder="例如：VIP 专属头衔 / 周边礼品" />
        </NFormItem>
        <NFormItem label="商品描述">
          <NInput v-model:value="form.description" type="textarea" :rows="2" />
        </NFormItem>
        <NFormItem label="兑换所需积分">
          <NInputNumber v-model:value="form.cost_points" :min="0" class="w-full" />
        </NFormItem>
        <NFormItem label="库存数量（-1 表示不限量）">
          <NInputNumber v-model:value="form.stock" :min="-1" class="w-full" />
        </NFormItem>
        <NButton type="primary" block @click="createItem">确认上架</NButton>
      </NForm>
    </NModal>
  </div>
</template>
