<template>
  <button type="button" class="p-item" @click="$emit('open')">
    <span class="p-tile" :class="tone ? `p-tile--${tone}` : undefined">
      <v-icon :icon="icon" size="21" />
    </span>
    <span class="p-grow">
      <b>{{ title }}</b>
      <small v-if="detail">{{ detail }}</small>
    </span>
    <span v-if="meta" class="p-meta">{{ meta }}</span>
    <v-icon class="p-chevron" :icon="mdiChevronRight" size="16" />
  </button>
</template>

<script setup lang="ts">
import { mdiChevronRight } from '@mdi/js'

// Home「接着上次」/ Search 结果 / Space 活动共用的列表行：
// 图标 tile + 标题/说明 + 右侧时间与箭头，对应设计稿的 .item 结构。
defineProps<{
  icon: string
  title: string
  detail?: string
  /** 右侧的时间或状态短语（已翻译好的文本）。 */
  meta?: string
  /** tile 着色档位；缺省为主题蓝。 */
  tone?: 'blue' | 'ok' | 'warn' | 'muted'
}>()

defineEmits<{ open: [] }>()
</script>

<style scoped>
.p-item {
  display: flex;
  align-items: center;
  gap: 14px;
  width: 100%;
  min-height: 64px;
  padding: 12px 10px;
  border: 0;
  border-radius: 10px;
  background: transparent;
  color: inherit;
  font: inherit;
  text-align: left;
  cursor: pointer;
  transition: background-color var(--motion-fast) ease, color var(--motion-fast) ease;
}

.p-item:hover {
  background: rgb(var(--text-rgb) / 0.05);
  color: inherit;
}

.p-item:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

.p-tile {
  display: inline-grid;
  place-items: center;
  width: 40px;
  height: 40px;
  flex-shrink: 0;
  border-radius: 11px;
  background: rgb(var(--accent-rgb) / 0.1);
  color: var(--accent);
}

.p-tile--ok {
  background: rgb(var(--success-rgb) / 0.12);
  color: var(--success);
}

.p-tile--warn {
  background: rgb(var(--warning-rgb) / 0.14);
  color: var(--warning);
}

.p-tile--muted {
  background: rgb(var(--text-rgb) / 0.07);
  color: var(--text-muted);
}

.p-grow {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-width: 0;
}

.p-grow b {
  font-size: 14px;
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.p-grow small {
  margin-top: 3px;
  font-size: 13px;
  color: var(--text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.p-meta {
  flex-shrink: 0;
  font-size: 13px;
  color: var(--text-muted);
}

.p-chevron {
  flex-shrink: 0;
  color: var(--text-muted);
}

@media (max-width: 560px) {
  .p-item {
    gap: 10px;
    padding-inline: 4px;
  }

  .p-meta {
    display: none;
  }
}
</style>
