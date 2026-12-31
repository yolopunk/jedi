<template>
  <div class="pins-page">
    <header class="page-head">
      <div class="page-title">
        <h1 class="page-heading">{{ $t('desktop.shell.pins.title') }}</h1>
        <small>{{ $t('desktop.shell.pins.subtitle') }}</small>
      </div>
      <RouterLink to="/apps" class="btn btn-primary">
        <v-icon :icon="mdiCheck" size="18" />
        {{ $t('desktop.shell.pins.done') }}
      </RouterLink>
    </header>

    <!-- 排序面板：拖动或上下箭头（含键盘）调整顺序，固定状态实时生效 -->
    <div class="panel" :inert="!desktop.loaded">
      <div
        v-for="(app, index) in desktop.orderedApps"
        :key="app.id"
        class="pin-row"
        :class="{ 'is-dragging': dragIndex === index }"
        draggable="true"
        tabindex="0"
        :aria-label="$t(app.nameKey)"
        @dragstart="onDragStart(index, $event)"
        @dragover="dragIndex !== null && $event.preventDefault()"
        @drop="onDrop(index, $event)"
        @dragend="dragIndex = null"
        @keydown="onRowKeydown(index, $event)"
      >
        <span class="drag-grip" aria-hidden="true">
          <v-icon :icon="mdiDragVertical" size="16" />
        </span>
        <span class="tile" :class="`tile--${app.tile}`">
          <v-icon :icon="app.icon" size="22" />
        </span>
        <b class="grow">{{ $t(app.nameKey) }}</b>
        <button
          type="button"
          class="row-btn"
          :disabled="index === 0"
          :aria-label="$t('desktop.shell.pins.moveUp')"
          :title="$t('desktop.shell.pins.moveUp')"
          @click="move(index, index - 1)"
        >
          <v-icon :icon="mdiArrowUp" size="18" />
        </button>
        <button
          type="button"
          class="row-btn"
          :disabled="index === desktop.orderedApps.length - 1"
          :aria-label="$t('desktop.shell.pins.moveDown')"
          :title="$t('desktop.shell.pins.moveDown')"
          @click="move(index, index + 1)"
        >
          <v-icon :icon="mdiArrowDown" size="18" />
        </button>
        <button
          type="button"
          class="row-btn pin-btn"
          :class="desktop.isPinned(app.id) ? 'is-muted' : 'is-blue'"
          :aria-pressed="desktop.isPinned(app.id)"
          @click="desktop.togglePin(app.id)"
        >
          <v-icon :icon="mdiPinOutline" size="18" />
          {{ pinLabel(app.id) }}
        </button>
      </div>
    </div>

    <!-- 折叠开关与恢复默认 -->
    <div class="foot">
      <label class="switch-label">
        <span>{{ $t('desktop.shell.pins.collapseApps') }}</span>
        <v-switch
          :model-value="!desktop.appsExpanded"
          hide-details
          density="compact"
          :aria-label="$t('desktop.shell.pins.collapseApps')"
          @update:model-value="value => desktop.setAppsExpanded(!value)"
        />
      </label>
      <button type="button" class="btn btn-outline" @click="desktop.restoreDefaults()">
        <v-icon :icon="mdiRestore" size="18" />
        {{ $t('desktop.shell.pins.restore') }}
      </button>
    </div>
  </div>
</template>

<script setup lang="ts">
import {
  mdiArrowDown,
  mdiArrowUp,
  mdiCheck,
  mdiDragVertical,
  mdiPinOutline,
  mdiRestore,
} from '@mdi/js'
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useDesktopStore } from '@/stores/desktop'

const { t } = useI18n()
const desktop = useDesktopStore()

/** 正在拖拽行的下标；drop 后由 dragend 复位。 */
const dragIndex = ref<number | null>(null)

// Pins 页的开关语义是「折叠」，与应用分组展开状态相反。
function pinLabel(id: string): string {
  return desktop.isPinned(id) ? t('desktop.shell.apps.unpin') : t('desktop.shell.apps.pin')
}

function move(from: number, to: number): void {
  desktop.moveApp(from, to)
}

function onDragStart(index: number, event: DragEvent): void {
  dragIndex.value = index
  event.dataTransfer?.setData('text/plain', String(index))
  if (event.dataTransfer) {
    event.dataTransfer.effectAllowed = 'move'
  }
}

function onDrop(index: number, event: DragEvent): void {
  event.preventDefault()
  const from = dragIndex.value
  dragIndex.value = null
  if (from === null) return
  move(from, index)
}

/** 行内键盘排序：↑/↓ 移动（Home/End 移到首/尾），配合行焦点可用纯键盘完成整理。 */
function onRowKeydown(index: number, event: KeyboardEvent): void {
  const last = desktop.orderedApps.length - 1
  switch (event.key) {
    case 'ArrowUp':
      event.preventDefault()
      move(index, index - 1)
      break
    case 'ArrowDown':
      event.preventDefault()
      move(index, index + 1)
      break
    case 'Home':
      event.preventDefault()
      move(index, 0)
      break
    case 'End':
      event.preventDefault()
      move(index, last)
      break
    default:
      break
  }
}
</script>

<style scoped>
/* 对应设计稿 .studio 管理页 */
.pins-page {
  display: flex;
  flex-direction: column;
  gap: 21px;
  width: 100%;
  max-width: 1170px;
  min-width: 0;
  margin: 0 auto;
  padding: 6px var(--page-gutter) 28px;
  overflow-y: auto;
  font-family: var(--jedi-font-ui);
  color: var(--text);
}

.page-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
  padding-top: 14px;
}

.page-title h1 {
  margin: 0;
  font-size: 27px;
  font-weight: 600;
  letter-spacing: -0.6px;
  line-height: 1.4;
}

.page-title small {
  display: block;
  margin-top: 7px;
  max-width: 560px;
  font-size: 13px;
  color: var(--text-muted);
}

/* 按钮 */
.btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  min-height: 40px;
  padding: 0 14px;
  border: 0;
  border-radius: 10px;
  font: inherit;
  font-size: 14px;
  text-decoration: none;
  cursor: pointer;
  transition: background-color var(--motion-fast) ease, color var(--motion-fast) ease,
    filter var(--motion-fast) ease;
}

.btn-primary {
  background: var(--accent);
  color: var(--on-accent);
  font-weight: 600;
}

.btn-primary:hover {
  filter: brightness(0.94);
}

.btn-outline {
  border: 1px solid var(--border);
  background: var(--bg);
  color: var(--text);
}

.btn-outline:hover {
  border-color: var(--border-strong);
  background: rgb(var(--accent-rgb) / 0.06);
  color: var(--accent);
}

.btn:focus-visible,
.pin-row:focus-visible,
.row-btn:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

/* 面板与行（设计稿 .panel / .item） */
.panel {
  border: 1px solid var(--border);
  border-radius: 16px;
  background: var(--bg);
  overflow: hidden;
}

.pin-row {
  display: flex;
  align-items: center;
  gap: 14px;
  min-height: 64px;
  padding: 12px;
  border-bottom: 1px solid var(--border);
  cursor: grab;
  user-select: none;
}

.pin-row:last-child {
  border-bottom: 0;
}

.pin-row:hover {
  background: rgb(var(--text-rgb) / 0.04);
}

.pin-row.is-dragging {
  opacity: 0.55;
}

.drag-grip {
  display: inline-flex;
  color: var(--text-subtle);
}

/* tile 配色与应用库一致 */
.tile {
  display: inline-grid;
  place-items: center;
  width: 40px;
  height: 40px;
  flex-shrink: 0;
  border: 1px solid rgb(var(--text-rgb) / 0.08);
  border-radius: 12px;
  background: rgb(var(--accent-rgb) / 0.1);
  color: var(--accent);
}

.tile--green {
  background: #e3f4ed;
  color: #197258;
}

.tile--orange {
  background: #fff0df;
  color: #96520e;
}

.tile--purple {
  background: #efe8ff;
  color: #6b46b6;
}

:global(.dark-theme) .tile--green,
:global(.dark-theme) .tile--orange,
:global(.dark-theme) .tile--purple {
  background: rgb(var(--accent-rgb) / 0.12);
  color: var(--accent);
}

.grow {
  flex: 1;
  min-width: 0;
  font-size: 15px;
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.row-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  min-height: 36px;
  min-width: 36px;
  padding: 0 8px;
  border: 0;
  border-radius: 9px;
  background: transparent;
  color: var(--text-muted);
  font: inherit;
  font-size: 13px;
  cursor: pointer;
  transition: background-color var(--motion-fast) ease, color var(--motion-fast) ease;
}

.row-btn:hover:not(:disabled) {
  background: rgb(var(--accent-rgb) / 0.08);
  color: var(--accent);
}

.row-btn:disabled {
  opacity: 0.35;
  cursor: default;
}

.pin-btn.is-blue {
  color: var(--accent);
}

.pin-btn.is-muted {
  color: var(--text-muted);
}

/* 折叠开关与恢复默认 */
.foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}

.switch-label {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  font-size: 14px;
  color: var(--text);
  cursor: pointer;
}

@media (max-width: 600px) {
  .pins-page {
    gap: 16px;
    padding: 4px 16px 18px;
  }

  .pin-row {
    gap: 8px;
  }

  .row-btn {
    min-width: 32px;
  }
}
</style>
