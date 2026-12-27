<template>
  <div class="worker-card" :class="`status-${worker.status}`">
    <!-- Status Icon -->
    <div class="status-icon">
      <!-- idle -->
      <svg v-if="worker.status === 'idle'" width="18" height="18" viewBox="0 0 24 24" fill="none">
        <circle cx="12" cy="12" r="9" stroke="currentColor" stroke-width="1.5"/>
        <path d="M12 7v5l3 3" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>
      </svg>
      <!-- running -->
      <svg v-else-if="worker.status === 'running'" width="18" height="18" viewBox="0 0 24 24" fill="none">
        <circle cx="12" cy="12" r="9" stroke="currentColor" stroke-width="1.5"/>
        <path d="M12 6v6l4 2" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>
      </svg>
      <!-- completed -->
      <svg v-else-if="worker.status === 'completed'" width="18" height="18" viewBox="0 0 24 24" fill="none">
        <circle cx="12" cy="12" r="9" stroke="currentColor" stroke-width="1.5"/>
        <path d="M8 12l3 3 5-5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>
      </svg>
      <!-- failed -->
      <svg v-else-if="worker.status === 'failed'" width="18" height="18" viewBox="0 0 24 24" fill="none">
        <circle cx="12" cy="12" r="9" stroke="currentColor" stroke-width="1.5"/>
        <path d="M15 9l-6 6M9 9l6 6" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>
      </svg>
      <!-- interrupted (app restart while active) -->
      <svg v-else-if="worker.status === 'interrupted'" width="18" height="18" viewBox="0 0 24 24" fill="none">
        <circle cx="12" cy="12" r="9" stroke="currentColor" stroke-width="1.5"/>
        <path d="M12 8v4M12 16h.01" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>
      </svg>
      <!-- stopped -->
      <svg v-else-if="worker.status === 'stopped'" width="18" height="18" viewBox="0 0 24 24" fill="none">
        <circle cx="12" cy="12" r="9" stroke="currentColor" stroke-width="1.5"/>
        <rect x="9" y="9" width="6" height="6" rx="1" fill="currentColor"/>
      </svg>
    </div>

    <!-- Info -->
    <div class="worker-info">
      <div class="worker-description" :title="worker.description">{{ worker.description }}</div>
      <div class="worker-meta">
        <span v-if="worker.progress" class="worker-progress">{{ worker.progress }}</span>
        <span v-else class="worker-status-text">{{ statusText }}</span>
        <span v-if="executorLabel" class="worker-executor" :title="executorTitle">{{ executorLabel }}</span>
        <span v-if="elapsedTime" class="worker-elapsed">{{ elapsedTime }}</span>
      </div>
      <div v-if="worker.cwd" class="worker-cwd" :title="worker.cwd">{{ worker.cwd }}</div>
      <div v-if="errorText && worker.status !== 'completed'" class="worker-error" :title="worker.error">
        {{ errorText }}
      </div>
    </div>

    <!-- Stop Button -->
    <button
      v-if="worker.status === 'running'"
      class="stop-btn"
      :aria-label="t('agentTrace.stopWorker')"
      :title="t('agentTrace.stopWorker')"
      @click.stop="$emit('stop', worker.id)"
    >
      <svg width="14" height="14" viewBox="0 0 24 24" fill="none">
        <rect x="6" y="6" width="12" height="12" rx="2" fill="currentColor"/>
      </svg>
    </button>
  </div>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { WorkerStatus } from '@/agent/poolTypes'

const props = defineProps<{
  worker: WorkerStatus
}>()

defineEmits<(e: 'stop', workerId: string) => void>()

const { t } = useI18n()

const statusText = computed(() => t(`agentTrace.status.${props.worker.status}`))

// Show who actually runs this task (P1-04 展示实际执行者): the engine name
// frozen at schedule time; the title explains the execution mode.
const executorLabel = computed(() => props.worker.executorName || props.worker.engineId || '')

const executorTitle = computed(() => {
  if (!props.worker.engineId) return undefined
  if (props.worker.mode === 'discussion') {
    return t('agentPool.executorDiscussion', {
      engine: props.worker.executorName || props.worker.engineId,
    })
  }
  return t('agentPool.executorBuiltin')
})

// Preflight/timeout/abort failures carry a stable code; prefer its localized
// text over the raw technical message.
const errorText = computed(() => {
  if (props.worker.errorCode && props.worker.errorCode !== 'run-failed') {
    return t(`agentPool.errors.${props.worker.errorCode}`)
  }
  return props.worker.error || ''
})

const elapsedTime = computed(() => {
  if (!props.worker.started_at || props.worker.status === 'idle') return null
  const end = props.worker.completed_at ?? Date.now()
  const elapsed = end - props.worker.started_at
  const seconds = Math.floor(elapsed / 1000)
  if (seconds < 60) return `${seconds}s`
  const minutes = Math.floor(seconds / 60)
  const remainingSeconds = seconds % 60
  if (minutes < 60) return `${minutes}m ${remainingSeconds}s`
  const hours = Math.floor(minutes / 60)
  return `${hours}h ${minutes % 60}m`
})
</script>

<style scoped>
.worker-card {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 12px 14px;
  background:rgb(var(--ink-rgb) / 0.03);
  border: 1px solid rgb(var(--text-rgb) / 0.06);
  border-radius: 10px;
  transition: all 0.2s ease;
}

.worker-card:hover {
  background:rgb(var(--ink-rgb) / 0.05);
}

.worker-card.status-idle {
  border-color: rgb(var(--text-rgb) / 0.08);
}

.worker-card.status-running {
  border-color: rgb(var(--accent-rgb) / 0.25);
  background: rgb(var(--accent-rgb) / 0.04);
}

.worker-card.status-completed {
  border-color: rgb(var(--success-rgb) / 0.25);
  background: rgb(var(--success-rgb) / 0.03);
}

.worker-card.status-failed {
  border-color: rgb(var(--danger-rgb) / 0.25);
  background: rgb(var(--danger-rgb) / 0.03);
}

.worker-card.status-stopped {
  border-color: rgb(var(--text-rgb) / 0.08);
  opacity: 0.7;
}

.status-icon {
  width: 32px;
  height: 32px;
  display: flex;
  align-items: center;
  justify-content: center;
  border-radius: 8px;
  flex-shrink: 0;
}

.status-idle .status-icon {
  background:rgb(var(--ink-rgb) / 0.06);
  color: rgb(var(--text-rgb) / 0.3);
}

.status-running .status-icon {
  background: rgb(var(--accent-rgb) / 0.1);
  color: var(--accent);
}

.status-completed .status-icon {
  background: rgb(var(--success-rgb) / 0.1);
  color: var(--success);
}

.status-failed .status-icon {
  background: rgb(var(--danger-rgb) / 0.1);
  color: var(--danger);
}

.status-stopped .status-icon {
  background:rgb(var(--ink-rgb) / 0.04);
  color: rgb(var(--text-rgb) / 0.3);
}

.worker-card.status-interrupted {
  border-color: rgb(var(--warning-rgb) / 0.3);
  background: rgb(var(--warning-rgb) / 0.05);
}

.status-interrupted .status-icon {
  background: rgb(var(--warning-rgb) / 0.12);
  color: var(--warning);
}

.status-interrupted .worker-status-text {
  color: var(--warning);
}

.worker-info {
  flex: 1;
  min-width: 0;
}

.worker-description {
  font-size: 13px;
  font-weight: 500;
  color: rgb(var(--text-rgb) / 0.85);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.worker-meta {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 3px;
}

.worker-status-text {
  font-size: 12px;
  color: rgb(var(--text-rgb) / 0.35);
  flex-shrink: 0;
}

.status-running .worker-status-text {
  color: var(--accent);
}

.status-completed .worker-status-text {
  color: var(--success);
}

.status-failed .worker-status-text {
  color: var(--danger);
}

.worker-progress {
  font-size: 12px;
  color: var(--accent);
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.worker-executor {
  font-size: 11px;
  color: rgb(var(--text-rgb) / 0.5);
  flex-shrink: 0;
  padding: 1px 6px;
  background: rgb(var(--ink-rgb) / 0.05);
  border: 1px solid rgb(var(--text-rgb) / 0.1);
  border-radius: 6px;
}

.worker-cwd {
  margin-top: 3px;
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 11px;
  color: rgb(var(--text-rgb) / 0.35);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.worker-error {
  margin-top: 3px;
  font-size: 11px;
  line-height: 1.45;
  color: var(--danger);
  overflow: hidden;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
}

.status-stopped .worker-error,
.status-interrupted .worker-error {
  color: rgb(var(--text-rgb) / 0.45);
}

.worker-elapsed {
  font-size: 12px;
  color: rgb(var(--text-rgb) / 0.25);
  flex-shrink: 0;
}

.worker-elapsed::before {
  content: '·';
  margin-right: 8px;
}

.stop-btn {
  width: 28px;
  height: 28px;
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgb(var(--danger-rgb) / 0.08);
  border: 1px solid rgb(var(--danger-rgb) / 0.2);
  border-radius: 6px;
  color: var(--danger);
  cursor: pointer;
  transition: all 0.15s ease;
  flex-shrink: 0;
}

.stop-btn:hover {
  background: rgb(var(--danger-rgb) / 0.15);
  border-color: rgb(var(--danger-rgb) / 0.4);
}
</style>
