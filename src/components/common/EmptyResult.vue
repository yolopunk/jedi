<template>
  <div class="empty-result">
    <v-icon :icon="icon || mdiMagnify" size="22" aria-hidden="true" />
    <p role="status">{{ message }}</p>
    <button v-if="action" type="button" @click="$emit('reset')">{{ action }}</button>
  </div>
</template>

<script setup lang="ts">
import { mdiMagnify } from '@mdi/js'

defineProps<{ message: string; action?: string; icon?: string }>()
defineEmits<{ reset: [] }>()
</script>

<style scoped>
.empty-result {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: clamp(16px, 4vh, 40px) 16px;
  color: var(--text-muted);
  text-align: center;
}
.empty-result p {
  margin: 0;
  max-width: 44ch;
  font-size: 13px;
  line-height: 1.6;
  overflow-wrap: anywhere;
}
.empty-result button {
  min-height: 32px;
  padding: 0 12px;
  border: 1px solid var(--border-strong);
  border-radius: var(--toolbar-radius, 8px);
  color: var(--text);
  background: var(--bg);
  font-size: 13px;
  cursor: pointer;
}
.empty-result button:hover {
  background: var(--bg-elevated);
  border-color: var(--accent);
}
</style>
