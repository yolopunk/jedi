<template>
  <div class="pin-root" @pointerdown="onPointerDown" @wheel.prevent="onWheel" @pointerleave="closeMenu" @contextmenu.prevent="onContextMenu">
    <!-- 贴住的截图本体 -->
    <div class="pin-card" :style="{ opacity: opacity / 100 }">
      <div class="pin-stage" @dblclick="closeSelf" @auxclick="onAuxClick">
        <div v-if="failed" class="pin-broken">
          <span>{{ t('screenshot.imageMissing') }}</span>
          <button class="console-btn" type="button" @click="closeSelf">{{ t('common.close') }}</button>
        </div>
        <img
          v-else-if="src"
          ref="imgEl"
          :src="src"
          :alt="t('screenshot.pin.pinned')"
          draggable="false"
          :style="imgStyle"
          @load="onLoaded"
          @error="failed = true"
        />
      </div>
    </div>

    <!-- 右键菜单：替代原顶部悬浮条，任何操作都不遮挡贴图内容 -->
    <div
      v-if="menuOpen"
      class="pin-menu"
      role="menu"
      :aria-label="t('screenshot.pin.menu')"
      :style="{ left: `${menuX}px`, top: `${menuY}px` }"
      @pointerdown.stop
      @contextmenu.prevent
      @wheel.stop
    >
      <div class="pm-row">
        <button class="pm-btn" type="button" :aria-label="t('screenshot.pin.zoomOut')" @click="stepZoom(-0.25)">
          <svg width="12" height="12" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="M4 8h8" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>
        </button>
        <span class="pm-value">{{ zoomLabel }}</span>
        <button class="pm-btn" type="button" :aria-label="t('screenshot.pin.zoomIn')" @click="stepZoom(0.25)">
          <svg width="12" height="12" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="M8 4v8M4 8h8" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>
        </button>
      </div>
      <div class="pm-row">
        <span class="pm-opacity">
          {{ t('screenshot.pin.opacity', { value: opacity }) }}
          <input v-model.number="opacity" class="pt-slider" type="range" min="20" max="100" step="5" :aria-label="t('screenshot.pin.opacityLabel')" />
        </span>
      </div>
      <span class="pm-divider" aria-hidden="true"></span>
      <button class="pm-item" type="button" role="menuitemcheckbox" :aria-checked="alwaysOnTop" @click="toggleAlwaysOnTop">
        <svg width="12" height="12" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="M9.5 2.5 13.5 6.5 11.2 7.1 8.9 9.4C8.7 10.5 9 11.6 9.8 12.4L8.4 13.8C6.9 12.3 5.9 11 5.5 9.9L2.7 12.8 1.6 11.7 4.4 8.9C3.3 8.5 2 7.5 0.6 6L2 4.6C2.8 5.4 3.9 5.7 5 5.5L7.3 3.2Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" transform="translate(1 1)"/></svg>
        <span>{{ t('screenshot.pin.alwaysOnTop') }}</span>
        <svg v-if="alwaysOnTop" class="pm-check" width="11" height="11" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="M3 8.5l3 3 7-7" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>
      </button>
      <button class="pm-item" type="button" role="menuitem" @click="copyImage(); closeMenu()">
        <svg width="12" height="12" viewBox="0 0 16 16" fill="none" aria-hidden="true"><rect x="5.5" y="5.5" width="8" height="8" rx="1.8" stroke="currentColor" stroke-width="1.3"/><path d="M10.5 5.5V3.8A1.3 1.3 0 0 0 9.2 2.5H3.8A1.3 1.3 0 0 0 2.5 3.8v5.4a1.3 1.3 0 0 0 1.3 1.3h1.7" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/></svg>
        <span>{{ t('screenshot.copy') }}</span>
      </button>
      <button class="pm-item" type="button" role="menuitem" @click="resetView(); closeMenu()">
        <svg width="12" height="12" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="M13.8 8a5.8 5.8 0 1 1-1.7-4.1M13.8 2.8v2.7h-2.7" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"/></svg>
        <span>{{ t('screenshot.pin.reset') }}</span>
      </button>
      <span class="pm-divider" aria-hidden="true"></span>
      <button class="pm-item pm-danger" type="button" role="menuitem" @click="closeSelf">
        <svg width="12" height="12" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>
        <span>{{ t('screenshot.pin.unpin') }}</span>
      </button>
    </div>

    <span class="pin-hint" :class="{ hide: hintHidden }">{{ t('screenshot.pin.hint') }}</span>
  </div>
</template>

<script setup lang="ts">
import { convertFileSrc } from '@tauri-apps/api/core'
import { getCurrentWindow, LogicalSize } from '@tauri-apps/api/window'
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { copyScreenshotFile, takePinPath } from '@/api/screenshot'

const { t } = useI18n()
const window_ = getCurrentWindow()

// 菜单尺寸估值：右键弹出位置钳制用（CSS 改动时同步更新）
const MENU_W = 176
const MENU_H = 236

const src = ref('')
const rawPath = ref('')
const failed = ref(false)
const opacity = ref(100)
const zoom = ref(1)
const alwaysOnTop = ref(true)
const imgEl = ref<HTMLImageElement | null>(null)
const natural = ref<{ w: number; h: number } | null>(null)
const displayScale = ref(1)
const hintHidden = ref(false)
const menuOpen = ref(false)
const menuX = ref(0)
const menuY = ref(0)

const zoomLabel = computed(() => `${Math.round(zoom.value * 100)}%`)
const imgStyle = computed(() =>
  natural.value
    ? {
        width: `${Math.max(1, Math.round((natural.value.w * zoom.value) / displayScale.value))}px`,
        height: 'auto',
      }
    : undefined
)

async function applySize() {
  if (!natural.value) return
  const w = Math.max(1, Math.round((natural.value.w * zoom.value) / displayScale.value))
  const h = Math.max(1, Math.round((natural.value.h * zoom.value) / displayScale.value))
  try {
    await window_.setSize(new LogicalSize(w, h))
  } catch {
    /* 权限缺失时保持窗口原尺寸，仅缩放图片 */
  }
}

async function onLoaded() {
  const img = imgEl.value
  if (!img) return
  natural.value = { w: img.naturalWidth, h: img.naturalHeight }
  try {
    displayScale.value = await window_.scaleFactor()
  } catch {
    displayScale.value = 1
  }
  // CSS 逻辑像素尺寸乘以显示器缩放比后，与截图的原始像素尺寸一致。
  zoom.value = 1
  await applySize()
}

function stepZoom(delta: number) {
  const next = Math.min(4, Math.max(0.2, zoom.value + delta))
  if (next === zoom.value) return
  zoom.value = next
  void applySize()
}

/** 滚轮缩放 / Ctrl+滚轮透明度（PixPin 交互） */
function onWheel(event: WheelEvent) {
  closeMenu()
  const up = event.deltaY < 0
  if (event.ctrlKey || event.metaKey) {
    const next = Math.min(100, Math.max(20, opacity.value + (up ? 5 : -5)))
    if (next === opacity.value) return
    opacity.value = next
    return
  }
  const step = up ? 0.1 : -0.1
  const next = Math.min(4, Math.max(0.2, zoom.value + step))
  if (next === zoom.value) return
  zoom.value = next
  void applySize()
}

/** 中键：重置为 100% 原始大小 */
function onAuxClick(event: MouseEvent) {
  if (event.button !== 1) return
  event.preventDefault()
  zoom.value = 1
  void applySize()
}

async function toggleAlwaysOnTop() {
  alwaysOnTop.value = !alwaysOnTop.value
  try {
    await window_.setAlwaysOnTop(alwaysOnTop.value)
  } catch {
    alwaysOnTop.value = !alwaysOnTop.value
  }
}

/** 重置显示：缩放与不透明度一并复原 */
function resetView() {
  zoom.value = 1
  opacity.value = 100
  void applySize()
}

function closeMenu() {
  menuOpen.value = false
}

/** 右键弹出贴图菜单：坐标钳制在窗口内，贴图窗口本身就只有图片大 */
function onContextMenu(event: MouseEvent) {
  const margin = 4
  menuX.value = Math.max(
    margin,
    Math.min(event.clientX - 8, window.innerWidth - MENU_W - margin)
  )
  menuY.value = Math.max(
    margin,
    Math.min(event.clientY - 6, window.innerHeight - MENU_H - margin)
  )
  menuOpen.value = true
}

function onPointerDown(event: PointerEvent) {
  if (event.button !== 0) return
  // 菜单开着时，窗口内下一次点击先收起菜单，不触发拖动
  if (menuOpen.value) {
    closeMenu()
    return
  }
  // 双击关闭：系统拖拽循环可能吞掉 dblclick，用 detail 点击计数兜底
  if ((event as MouseEvent).detail >= 2) {
    void closeSelf()
    return
  }
  const target = event.target as HTMLElement
  if (target.closest('input')) return
  void window_.startDragging()
}

async function copyImage() {
  if (!rawPath.value) return
  try {
    await copyScreenshotFile(rawPath.value)
  } catch {
    /* 静默：贴图窗口内不弹错误条 */
  }
}

async function closeSelf() {
  try {
    await window_.close()
  } catch {
    /* already gone */
  }
}

function onKeyDown(event: KeyboardEvent) {
  if (event.key === 'Escape') {
    event.preventDefault()
    // 菜单开着先收菜单；没有菜单才关闭贴图
    if (menuOpen.value) {
      closeMenu()
      return
    }
    void closeSelf()
  }
}

onMounted(async () => {
  window.addEventListener('keydown', onKeyDown)
  try {
    const path = await takePinPath()
    rawPath.value = path
    src.value = convertFileSrc(path)
  } catch {
    failed.value = true
  }
  window.setTimeout(() => {
    hintHidden.value = true
  }, 4000)
})

onUnmounted(() => {
  window.removeEventListener('keydown', onKeyDown)
})
</script>

<style scoped>
.pin-root {
  position: fixed;
  inset: 0;
  box-sizing: border-box;
  padding: 0;
  background: transparent;
  user-select: none;
  overflow: visible;
  font-family: var(--jedi-font-ui);
}

.pin-card {
  position: relative;
  height: 100%;
  box-sizing: border-box;
  background: transparent;
}

.pin-stage {
  height: 100%;
  background: transparent;
  overflow: hidden;
  display: grid;
  place-items: center;
}

.pin-stage img {
  display: block;
  max-width: none;
  user-select: none;
}

.pin-broken {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 10px;
  color: var(--text-muted);
  font-size: 12px;
}

.pin-menu {
  position: absolute;
  z-index: 5;
  display: flex;
  flex-direction: column;
  padding: 5px;
  border-radius: 10px;
  border: 1px solid var(--border);
  background: var(--bg);
  box-shadow: 0 10px 26px rgba(39, 40, 46, 0.16);
}

.pm-row {
  display: flex;
  align-items: center;
  gap: 2px;
}

.pm-btn {
  display: grid;
  place-items: center;
  width: 26px;
  height: 26px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
}

.pm-btn:hover {
  background: rgb(var(--ink-rgb) / 0.06);
  color: var(--text);
}

.pm-value {
  min-width: 38px;
  text-align: center;
  font: 500 10px var(--jedi-font-mono);
  color: var(--text);
}

.pm-opacity {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  height: 26px;
  padding: 0 8px;
  border-radius: 6px;
  background: rgb(var(--accent-rgb) / 0.08);
  color: var(--accent);
  font-size: 10.5px;
  font-weight: 600;
}

.pt-slider {
  width: 72px;
  accent-color: var(--accent);
  cursor: pointer;
}

.pm-divider {
  height: 1px;
  margin: 4px 6px;
  background: var(--border);
}

.pm-item {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  height: 28px;
  padding: 0 10px;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--text);
  font-size: 11.5px;
  cursor: pointer;
  text-align: left;
}

.pm-item:hover {
  background: rgb(var(--ink-rgb) / 0.06);
}

.pm-item .pm-check {
  margin-left: auto;
  color: var(--accent);
}

.pm-danger {
  color: var(--danger);
}

.pm-danger:hover {
  background: rgb(var(--danger-rgb) / 0.1);
}

.pin-hint {
  position: absolute;
  left: 50%;
  bottom: 6px;
  transform: translateX(-50%);
  display: inline-flex;
  align-items: center;
  height: 26px;
  padding: 0 10px;
  border-radius: 7px;
  border: 1px solid var(--border);
  background: rgb(var(--bg-rgb) / 0.92);
  font: 500 10px var(--jedi-font-mono);
  color: var(--text-muted);
  white-space: nowrap;
  transition: opacity 0.4s ease;
  z-index: 2;
}

.pin-hint.hide {
  opacity: 0;
}

@media (prefers-reduced-motion: reduce) {
  .pin-hint {
    transition: none;
  }
}
</style>
