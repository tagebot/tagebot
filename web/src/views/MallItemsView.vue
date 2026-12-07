<script setup lang="ts">
import { ref, onMounted, watch } from 'vue'
import { NCard, NButton, NModal, NForm, NFormItem, NInput, NInputNumber, NTag, NSpace, NTable, NEmpty, useMessage } from 'naive-ui'
import { apiFetch } from '../api/client'
import { useGroupStore } from '../stores/group'
import NoGroupSelected from '../components/NoGroupSelected.vue'

const groupStore = useGroupStore()
const message = useMessage()
const items = ref<any[]>([])
const showCreate = ref(false)
const cdkeyModal = ref({ show: false, itemId: '', itemTitle: '', text: '' })
const form = ref({ title: '', description: '', cost_points: 100, stock: -1 })
let itemsRequest = 0

async function loadItems() {
  const request = ++itemsRequest
  const groupId = groupStore.currentGroupId
  items.value = []
  if (!groupId) return
  try {
    const res = await apiFetch(`/api/groups/${groupId}/mall/items`)
    if (request === itemsRequest && groupStore.currentGroupId === groupId) items.value = res.items || []
  } catch (e: any) {
    if (request === itemsRequest && groupStore.currentGroupId === groupId) message.error(e.message || '加载商品失败')
  }
}

watch(() => groupStore.currentGroupId, () => {
  showCreate.value = false
  cdkeyModal.value = { show: false, itemId: '', itemTitle: '', text: '' }
  form.value = { title: '', description: '', cost_points: 100, stock: -1 }
  void loadItems()
}, { flush: 'sync' })
onMounted(loadItems)

async function createItem() {
  if (!groupStore.currentGroupId) return
  try {
    await apiFetch(`/api/groups/${groupStore.currentGroupId}/mall/items`, {
      method: 'POST',
      body: JSON.stringify(form.value),
    })
    message.success('商品上架成功')
    showCreate.value = false
    form.value = { title: '', description: '', cost_points: 100, stock: -1 }
    await loadItems()
  } catch (e: any) {
    message.error(e.message)
  }
}

async function toggleItem(item: any) {
  await apiFetch(`/api/groups/${groupStore.currentGroupId}/mall/items/${item.id}`, {
    method: 'PUT',
    body: JSON.stringify({ is_active: !item.is_active }),
  })
  message.success(item.is_active ? '已下架' : '已上架')
  await loadItems()
}

async function deleteItem(id: string) {
  await apiFetch(`/api/groups/${groupStore.currentGroupId}/mall/items/${id}`, { method: 'DELETE' })
  message.success('商品已删除')
  await loadItems()
}

async function importCdKeys() {
  const codes = cdkeyModal.value.text.split('\n').map((s) => s.trim()).filter(Boolean)
  if (codes.length === 0) return
  const res = await apiFetch(`/api/groups/${groupStore.currentGroupId}/mall/items/${cdkeyModal.value.itemId}/cdkeys`, {
    method: 'POST',
    body: JSON.stringify({ codes }),
  })
  message.success(`成功导入 ${res.added} 条虚拟卡密（当前可用库存：${res.available}）`)
  cdkeyModal.value.show = false
  cdkeyModal.value.text = ''
}
</script>

<template>
  <div class="space-y-4">
    <div class="flex items-center justify-between">
      <h1 class="text-2xl font-bold text-slate-900">🎁 商品列表与虚拟卡密池</h1>
      <NButton type="primary" :disabled="!groupStore.currentGroupId" @click="showCreate = true">+ 上架新商品</NButton>
    </div>

    <NoGroupSelected v-if="!groupStore.currentGroup" />

    <NCard v-else class="rounded-xl shadow-sm">
      <NEmpty v-if="items.length === 0" description="暂无上架商品，群友在群内发送 /shop 即可查看并兑换" />
      <NTable v-else size="small" :bordered="false">
        <thead>
          <tr>
            <th>商品名称</th>
            <th>描述</th>
            <th>兑换积分</th>
            <th>库存</th>
            <th>状态</th>
            <th>操作</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="it in items" :key="it.id">
            <td class="font-bold">{{ it.title }}</td>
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
                  🔑 导入虚拟卡密
                </NButton>
                <NButton size="tiny" @click="toggleItem(it)">{{ it.is_active ? '下架' : '上架' }}</NButton>
                <NButton size="tiny" type="error" quaternary @click="deleteItem(it.id)">删除</NButton>
              </NSpace>
            </td>
          </tr>
        </tbody>
      </NTable>
    </NCard>

    <NModal v-model:show="showCreate" preset="card" title="上架积分商城商品" class="max-w-lg">
      <NForm>
        <NFormItem label="商品名称">
          <NInput v-model:value="form.title" placeholder="例如：月度 VIP 激活码 / 专属头衔" />
        </NFormItem>
        <NFormItem label="商品说明">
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

    <NModal v-model:show="cdkeyModal.show" preset="card" :title="`🔑 批量导入虚拟卡密：${cdkeyModal.itemTitle}`" class="max-w-lg">
      <NForm>
        <NFormItem label="虚拟卡密（每行一条，群友兑换时优先自动出库私信发码）">
          <NInput v-model:value="cdkeyModal.text" type="textarea" :rows="6" placeholder="KEY-001&#10;KEY-002" />
        </NFormItem>
        <NButton type="primary" block @click="importCdKeys">确认批量入库</NButton>
      </NForm>
    </NModal>
  </div>
</template>
