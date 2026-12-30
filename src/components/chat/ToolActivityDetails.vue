<template>
  <!-- 收起详情（画板 02）：工具调用默认折叠，展开后是等宽明细列表 -->
  <details class="chat-activity" data-testid="chat-tool-activity">
    <summary>
      <v-icon :icon="done ? mdiCheckAll : mdiTools" size="15" aria-hidden="true" />
      <span class="activity-summary">{{ summary }}</span>
      <v-icon :icon="mdiChevronDown" size="14" aria-hidden="true" class="activity-chevron" />
    </summary>
    <ul>
      <li v-for="item in items" :key="item.id">
        <div class="activity-line">
          <strong>{{ item.name }}</strong>
          <span class="activity-status" :class="`is-${item.status}`">{{ statusText(item.status) }}</span>
        </div>
        <pre v-if="item.detail">{{ item.detail }}</pre>
      </li>
    </ul>
  </details>
</template>

<script setup lang="ts">
import { mdiCheckAll, mdiChevronDown, mdiTools } from '@mdi/js'
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'

interface ToolActivityItem {
  id: string
  name: string
  status: 'running' | 'completed' | 'failed' | 'done' | 'error'
  detail?: string
}

const props = defineProps<{
  /** 折叠行摘要文案（父级按语境组织，例如"已读取启动日志 · 3 个工具调用"）。 */
  summary: string
  items: ToolActivityItem[]
}>()

const { t } = useI18n()

const done = computed(
  () =>
    props.items.length > 0 &&
    props.items.every(item => item.status === 'completed' || item.status === 'done')
)

function statusText(status: ToolActivityItem['status']): string {
  // 与群组执行状态共用一套词汇；AiChat 的 done/error 映射到同义键。
  if (status === 'done') return t('agents.toolStatus.completed')
  if (status === 'error') return t('agents.toolStatus.failed')
  return t(`agents.toolStatus.${status}`)
}
</script>

<style scoped>
.chat-activity {
  margin-top: 10px;
  color: var(--text-muted);
  font-size: 11px;
  min-width: 0;
}

.chat-activity summary {
  display: flex;
  align-items: center;
  gap: 7px;
  padding: 6px 8px;
  margin: 0 -8px;
  border-radius: 8px;
  list-style: none;
  cursor: pointer;
  color: var(--text-muted);
  min-height: 30px;
}

.chat-activity summary::-webkit-details-marker { display: none; }

.chat-activity summary:hover { background: var(--bg-elevated); color: var(--text); }
.chat-activity summary > .v-icon { flex-shrink: 0; color: var(--success); }
.chat-activity[open] > summary { color: var(--text); }

.activity-chevron {
  margin-left: auto;
  color: var(--text-subtle);
  transition: transform var(--motion-fast);
}

.chat-activity[open] .activity-chevron { transform: rotate(180deg); }

.activity-summary { min-width: 0; overflow-wrap: anywhere; }

.chat-activity ul {
  list-style: none;
  margin: 8px 0 0;
  padding: 0;
  border: 1px solid var(--border);
  border-radius: 10px;
  background: var(--bg-elevated);
}

.chat-activity li { padding: 8px 11px; }
.chat-activity li + li { border-top: 1px solid var(--border); }

.activity-line {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
}

.activity-line strong { color: var(--text); font-weight: 550; overflow-wrap: anywhere; }

.activity-status { flex-shrink: 0; font-size: 10px; }
.activity-status.is-completed, .activity-status.is-done { color: var(--success); }
.activity-status.is-running { color: var(--accent); }
.activity-status.is-failed, .activity-status.is-error { color: var(--danger); }

.chat-activity pre {
  margin: 6px 0 0;
  padding: 7px 9px;
  border-radius: 7px;
  background: var(--bg);
  border: 1px solid var(--border);
  color: var(--text-muted);
  font-family: var(--jedi-font-mono);
  font-size: 10px;
  line-height: 1.7;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  max-height: 150px;
  overflow-y: auto;
}

@media (prefers-reduced-motion: reduce) {
  .activity-chevron { transition: none; }
}
</style>
