<template>
  <AutomationPanel
    v-if="taskCenter && store.initialized"
    :groups="store.groups"
    :initial-group-id="taskCenter.groupId"
    :initial-text="taskCenter.text"
    :initial-run-id="taskCenter.runId"
    :entry-seq="taskCenterSeq"
    @close="taskCenter = undefined"
    @open-group="openGroup"
  />
  <v-dialog v-else-if="taskCenter" :model-value="true" max-width="420" @update:model-value="taskCenter = undefined">
    <v-card class="pa-5">
      <v-progress-linear v-if="store.loading" indeterminate />
      <p v-else role="alert">{{ store.error || t('agents.loadFailed') }}</p>
      <v-btn variant="text" @click="taskCenter = undefined">{{ t('common.cancel') }}</v-btn>
    </v-card>
  </v-dialog>
</template>

<script setup lang="ts">
import { onMounted } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { taskCenter, taskCenterSeq } from '@/agent/taskInbox'
import { useAgentsStore } from '@/stores/agents'
import AutomationPanel from './AutomationPanel.vue'

const { t } = useI18n()
const router = useRouter()
const store = useAgentsStore()
onMounted(() => {
  void store.init()
})
function openGroup(id: string) {
  if (!store.groups.some(group => group.id === id)) return
  store.selectGroup(id)
  taskCenter.value = undefined
  void router.push('/agents')
}
</script>
