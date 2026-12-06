<script setup lang="ts">
import { NCard, NForm, NFormItem, NInputNumber, NSwitch, NSpace, useMessage } from 'naive-ui'
import { useGroupStore } from '../stores/group'
import EngagementConfigPanel from '../components/EngagementConfigPanel.vue'
import NoGroupSelected from '../components/NoGroupSelected.vue'

const groupStore = useGroupStore()
const message = useMessage()

async function save() {
  try {
    await groupStore.saveSettings()
    message.success('有效发言、火花、宝箱与扣费配置已保存')
  } catch (e: any) {
    message.error(e.message)
  }
}
</script>

<template>
  <div class="space-y-4">
    <h1 class="text-2xl font-bold text-slate-900">🔥 火花·天降宝箱·有效发言与扣费</h1>
    <NoGroupSelected v-if="!groupStore.currentGroup" />

    <template v-else>
      <NCard title="✅ 有效发言判定门槛（仅有效发言计入火花、积分与排行榜）" size="small" class="rounded-xl shadow-sm">
        <NForm label-placement="left" label-width="170" class="max-w-3xl">
          <div class="grid grid-cols-1 md:grid-cols-2 gap-x-6">
            <NFormItem label="最少有效字符数">
              <NInputNumber v-model:value="groupStore.currentGroup.settings.valid_message.min_chars" :min="1" class="w-full" />
            </NFormItem>
            <NFormItem label="过滤排除项">
              <NSpace>
                <NSwitch v-model:value="groupStore.currentGroup.settings.valid_message.exclude_commands"><template #checked>排命令</template><template #unchecked>含命令</template></NSwitch>
                <NSwitch v-model:value="groupStore.currentGroup.settings.valid_message.exclude_forwards"><template #checked>排转发</template><template #unchecked>含转发</template></NSwitch>
                <NSwitch v-model:value="groupStore.currentGroup.settings.valid_message.exclude_pure_emoji"><template #checked>排纯表情</template><template #unchecked>含表情</template></NSwitch>
              </NSpace>
            </NFormItem>
          </div>
        </NForm>
      </NCard>

      <EngagementConfigPanel :settings="groupStore.currentGroup.settings" @save="save" />
    </template>
  </div>
</template>
