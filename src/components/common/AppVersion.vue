<template>
  <span v-if="version" class="app-version">v{{ version }}</span>
</template>

<script setup lang="ts">
import { ref } from 'vue'
import { getAppVersion } from '@/api/app'

const version = ref('')
getAppVersion()
  .then(value => {
    version.value = value
  })
  .catch(error => console.error('Failed to read app version:', error))
</script>

<style scoped>
.app-version {
  color: var(--text-muted);
  font-size: 12px;
  font-weight: 400;
  font-variant-numeric: tabular-nums;
}
</style>
