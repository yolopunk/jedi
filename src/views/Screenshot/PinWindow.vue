<template>
  <section v-if="preview" class="shot-preview" @mouseenter="pausePreview" @mouseleave="scheduleClose">
    <button class="dismiss" @click="closeSelf" :aria-label="t('common.close')">×</button>
    <img v-if="src" :src="src" draggable="false" :alt="t('screenshot.dragHint')" :title="t('screenshot.dragHint')"
      @pointerdown.left.prevent="beginDrag" @error="notify(t('screenshot.imageMissing'))" @pointermove="dragFile" @pointerup="dragStart = null" @pointercancel="dragStart = null" />
    <button v-if="stack.length > 1" class="stack" @click="cycle" :title="t('screenshot.recent')">{{ stackIndex + 1 }} / {{ stack.length }} ›</button>
    <nav>
      <button @click="copyImage">{{ t('screenshot.copy') }}</button>
      <button @click="previewAction('edit')">{{ t('screenshot.editPreview') }}</button>
      <button @click="previewAction('pin')">{{ t('screenshot.pinPreview') }}</button>
      <button @click="previewAction('chat')">AI</button>
      <button @click="previewAction('ocr')">OCR</button>
      <button @click="saveAs">{{ t('screenshot.savePin') }}</button>
    </nav>
    <span v-if="feedback" class="pin-hint">{{ feedback }}</span>
  </section>
  <div v-else class="pin-root" @pointerdown="onPointerDown" @pointermove="dragPin" @pointerup="dragStart = null" @pointercancel="dragStart = null" @wheel.prevent="onWheel" @pointerleave="closeMenu" @contextmenu.prevent="onContextMenu">
    <!-- 贴住的截图本体 -->
    <div class="pin-card" :style="{ opacity: opacity / 100 }">
      <div class="pin-stage" @dblclick="toggleOriginal" @auxclick="onAuxClick">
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
      <button class="pm-item" type="button" @click="saveAs">{{ t('screenshot.savePin') }} · Ctrl S</button>
      <button class="pm-item" type="button" @click="locked = !locked; closeMenu()">{{ locked ? '✓ ' : '' }}{{ t('screenshot.lockPin') }}</button>
      <button class="pm-item" type="button" @click="passthrough">{{ t('screenshot.passthrough') }}</button>
      <button class="pm-item pm-danger" type="button" role="menuitem" @click="closeSelf">
        <svg width="12" height="12" viewBox="0 0 16 16" fill="none" aria-hidden="true"><path d="M4 4l8 8M12 4l-8 8" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>
        <span>{{ t('screenshot.pin.unpin') }}</span>
      </button>
    </div>

    <span class="pin-hint" :class="{ hide: hintHidden && !feedback }">{{ feedback || t('screenshot.pin.hint') }}</span>
  </div>
</template>

<script setup lang="ts">
import { convertFileSrc } from '@tauri-apps/api/core'
import { PhysicalPosition } from '@tauri-apps/api/dpi'
import { emitTo } from '@tauri-apps/api/event'
import { getCurrentWindow, LogicalSize } from '@tauri-apps/api/window'
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  copyScreenshotFile,
  enablePinPassthrough,
  exportScreenshotFile,
  pinScreenshotFile,
  takePinPath,
} from '@/api/screenshot'

const { t } = useI18n()
const window_ = getCurrentWindow()
const preview = window_.label === 'screenshot-pin-preview'
const locked = ref(false)
const feedback = ref('')
let feedbackTimer = 0
let closeTimer = 0
let dragStart: MouseEvent | null = null
function notify(value: string) {
  feedback.value = value
  clearTimeout(feedbackTimer)
  feedbackTimer = window.setTimeout(() => {
    feedback.value = ''
  }, 1100)
}
async function passthrough() {
  closeMenu()
  try {
    await enablePinPassthrough()
  } catch {
    notify(t('screenshot.pinKeys'))
  }
}
function pausePreview() {
  clearTimeout(closeTimer)
}
function scheduleClose() {
  pausePreview()
  closeTimer = window.setTimeout(closeSelf, 5500)
}
function beginDrag(e: PointerEvent) {
  dragStart = e
  const image = e.target as HTMLElement
  image.setPointerCapture(e.pointerId)
}
async function dragFile(e: PointerEvent) {
  if (
    !dragStart ||
    !(e.buttons & 1) ||
    Math.hypot(e.clientX - dragStart.clientX, e.clientY - dragStart.clientY) < 5
  )
    return
  dragStart = null
  pausePreview()
  try {
    await exportScreenshotFile(rawPath.value, false)
  } catch (err) {
    notify(String(err))
  } finally {
    if (!document.querySelector('.shot-preview:hover')) scheduleClose()
  }
}
async function saveAs() {
  closeMenu()
  try {
    await exportScreenshotFile(rawPath.value, true)
  } catch (err) {
    notify(String(err))
  }
}
async function previewAction(action: 'pin' | 'chat' | 'edit' | 'ocr') {
  try {
    if (action === 'pin') await pinScreenshotFile(rawPath.value)
    else
      await emitTo(
        'main',
        action === 'chat' ? 'screenshot-captured' : 'screenshot-' + action,
        rawPath.value
      )
    await closeSelf()
  } catch (err) {
    notify(String(err))
  }
}
let movement = Promise.resolve()
function nudge(dx: number, dy: number) {
  if (locked.value) return
  movement = movement
    .then(async () => {
      const pos = await window_.outerPosition()
      await window_.setPosition(
        new PhysicalPosition(Math.round(pos.x + dx), Math.round(pos.y + dy))
      )
    })
    .catch(err => notify(String(err)))
}

// 菜单尺寸估值：右键弹出位置钳制用（CSS 改动时同步更新）
const MENU_W = 176
const MENU_H = 292

const src = ref('')
const rawPath = ref('')
const stack = ref<string[]>([])
const stackIndex = ref(0)
function cycle() {
  stackIndex.value = (stackIndex.value + 1) % stack.value.length
  rawPath.value = stack.value[stackIndex.value]
  src.value = convertFileSrc(rawPath.value)
}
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
    notify(next + '%')
    opacity.value = next
    return
  }
  const step = up ? 0.1 : -0.1
  const next = Math.min(4, Math.max(0.2, zoom.value + step))
  if (next === zoom.value) return
  const offset = displayScale.value * (1 - next / zoom.value)
  nudge(event.clientX * offset, event.clientY * offset)
  expanded = 0
  zoom.value = next
  notify(zoomLabel.value)
  void applySize()
}

let previousZoom = 0.5
function toggleOriginal() {
  if (Math.abs(zoom.value - 1) < 0.001) zoom.value = previousZoom
  else {
    previousZoom = zoom.value
    zoom.value = 1
  }
  notify(zoomLabel.value)
  void applySize()
}
let expanded = 0
function onAuxClick(event: MouseEvent) {
  if (event.button !== 1 || !natural.value) return
  event.preventDefault()
  if (expanded) {
    zoom.value = expanded
    expanded = 0
  } else {
    expanded = zoom.value
    zoom.value = Math.min(
      zoom.value,
      (160 * displayScale.value) / Math.max(natural.value.w, natural.value.h)
    )
  }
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
  menuX.value = Math.max(margin, Math.min(event.clientX - 8, window.innerWidth - MENU_W - margin))
  menuY.value = Math.max(margin, Math.min(event.clientY - 6, window.innerHeight - MENU_H - margin))
  menuOpen.value = true
}

function onPointerDown(event: PointerEvent) {
  if (event.button !== 0) return
  // 菜单开着时，窗口内下一次点击先收起菜单，不触发拖动
  if (menuOpen.value) {
    closeMenu()
    return
  }
  const target = event.target as HTMLElement
  if (!locked.value && !target.closest('button, input')) beginDrag(event)
}

// Wait for real movement so the system drag loop cannot swallow double clicks.
function dragPin(event: PointerEvent) {
  if (
    !dragStart ||
    !(event.buttons & 1) ||
    Math.hypot(event.clientX - dragStart.clientX, event.clientY - dragStart.clientY) < 3
  )
    return
  dragStart = null
  const root = event.target as HTMLElement
  if (root.hasPointerCapture(event.pointerId)) root.releasePointerCapture(event.pointerId)
  void window_.startDragging().catch(err => notify(String(err)))
}

async function copyImage() {
  if (!rawPath.value) return
  try {
    await copyScreenshotFile(rawPath.value)
    notify(t('screenshot.copiedPin'))
  } catch {
    notify(t('screenshot.imageMissing'))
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
  const key = event.key.toLowerCase()
  if ((event.metaKey || event.ctrlKey) && ['c', 's'].includes(key)) {
    event.preventDefault()
    if (key === 'c') void copyImage()
    else void saveAs()
    return
  }
  if (!preview && key.startsWith('arrow') && !(event.target instanceof HTMLInputElement)) {
    event.preventDefault()
    const step = event.shiftKey ? 10 : 1
    nudge(
      key === 'arrowleft' ? -step : key === 'arrowright' ? step : 0,
      key === 'arrowup' ? -step : key === 'arrowdown' ? step : 0
    )
  }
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
  void window_.listen<string>('export-error', event => notify(event.payload))
  if (preview && !document.querySelector('.shot-preview:hover')) scheduleClose()
  try {
    const path = await takePinPath()
    rawPath.value = path
    src.value = convertFileSrc(path)
    if (preview) {
      try {
        const now = Date.now()
        const last: { path: string; time: number }[] = JSON.parse(
          localStorage.getItem('jedi.previewStack') || '[]'
        )
        const recent = [
          { path, time: now },
          ...last.filter(item => item.path !== path && now - item.time < 30000),
        ].slice(0, 5)
        stack.value = recent.map(item => item.path)
        localStorage.setItem('jedi.previewStack', JSON.stringify(recent))
      } catch {
        stack.value = [path]
      }
    }
  } catch {
    failed.value = true
  }
  window.setTimeout(() => {
    hintHidden.value = true
  }, 4000)
})

onUnmounted(() => {
  pausePreview()
  clearTimeout(feedbackTimer)
  window.removeEventListener('keydown', onKeyDown)
})
</script>

<style scoped>
.shot-preview {
  position: fixed; inset: 5px; display: grid; grid-template-rows: 1fr 34px;
  border: 1px solid rgb(255 255 255 / .22); border-radius: 14px;
  background: #20242b; color: #fff; padding: 6px; user-select: none;
  box-shadow: 0 2px 6px #0004; overflow: hidden;
}
.shot-preview img { width: 100%; height: 132px; object-fit: contain; cursor: grab; border-radius: 9px; background: #14171b; }
.shot-preview nav { display: flex; justify-content: space-around; align-items: center; }
.shot-preview button { font: 500 11px var(--jedi-font-ui); color: white; padding: 4px; border-radius: 6px; }
.shot-preview .stack { position: absolute; left: 10px; top: 10px; background: #14171bd9; padding: 4px 8px; }
.shot-preview .dismiss { position: absolute; right: 10px; top: 10px; background: #14171bcc; border-radius: 50%; width: 24px; height: 24px; font: 16px/14px sans-serif; }
.shot-preview button:hover { background: #48669b; }
.shot-preview .pin-hint { bottom: 50px; }
.pin-hint { pointer-events: none; }
.pin-menu { max-height: calc(100vh - 8px); max-width: calc(100vw - 8px); overflow: auto; }
.pin-menu > * { flex-shrink: 0; }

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
  background: rgb(var(--accent-rgb) / 0.1);
  color: var(--accent);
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
  background: rgb(var(--accent-rgb) / 0.1);
  color: var(--accent);
}

.pm-item .pm-check {
  margin-left: auto;
  color: var(--accent);
}

.pm-item.pm-danger,
.pm-item.pm-danger:hover {
  color: var(--danger);
}

.pm-item.pm-danger:hover {
  background: rgb(var(--danger-rgb) / 0.1);
}

.pm-btn:focus-visible,
.pm-item:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 1px;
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
