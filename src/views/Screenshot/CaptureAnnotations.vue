<template>
  <canvas
    ref="canvas"
    class="annotation-layer"
    :class="{ drawing: tool && !disabled, interactive: interactive && !disabled }"
    :width="crop.width"
    :height="crop.height"
    aria-hidden="true"
    @pointerdown="start"
    @pointermove="move"
    @pointerleave="hover = null; redraw()"
    @dblclick="editText"
    @pointerup="end"
    @pointercancel="abortStroke"
    @lostpointercapture="abortStroke"
  />
  <div
    v-if="curveHandle"
    class="curve-handle"
    :style="curveHandle"
    aria-hidden="true"
    @pointerdown.stop="startBend"
    @pointermove.stop="bendMove"
    @pointerup.stop="end"
    @pointercancel="abortStroke"
    @lostpointercapture="abortStroke"
  ></div>
  <textarea
    v-if="textLayout"
    ref="textInput"
    v-model="textValue"
    class="capture-text"
    :style="textLayout.style"
    :aria-label="t('screenshot.toolText')"
    :placeholder="t('screenshot.textPlaceholder')"
    rows="2"
    wrap="off"
    maxlength="1000"
    spellcheck="false"
    @pointerdown.stop
    @contextmenu.stop
    @keydown="onTextKey"
    @blur="commitText"
  ></textarea>
</template>

<script setup lang="ts">
import { computed, nextTick, onUnmounted, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import type { PhysicalRect } from '@/api/screenshot'
import {
  type Annotation,
  type AnnotationTool,
  cloneAnnotation,
  drawAnnotations,
  drawSelectionOutline,
  hitTestAnnotation,
  MOSAIC_BLOCK,
  type Point,
  type Stroke,
  TEXT_FONT_FAMILY,
  TEXT_LINE_HEIGHT,
  translateAnnotation,
} from './capture-annotations'

const props = defineProps<{
  crop: PhysicalRect
  frame: HTMLImageElement | null
  tool: AnnotationTool | null
  color: string
  width: number
  textSize: number
  disabled: boolean
}>()
const emit = defineEmits<{ activate: [] }>()

const { t } = useI18n()
const canvas = ref<HTMLCanvasElement | null>(null)
const textInput = ref<HTMLTextAreaElement | null>(null)
const textValue = ref('')
const textDraft = shallowRef<{
  point: Point
  bounds: DOMRect
  original?: Annotation
  color: string
  size: number
} | null>(null)
const textLayout = computed(() => {
  const draft = textDraft.value
  if (!draft) return null
  const { bounds, point, color, size } = draft
  const crop = props.crop
  const scaleX = crop.width / bounds.width
  const scaleY = crop.height / bounds.height
  const lines = textValue.value.split('\n')
  const font = `600 ${size}px ${TEXT_FONT_FAMILY}`
  const ctx = canvas.value?.getContext('2d')
  let textWidth = 0
  if (ctx) {
    ctx.save()
    ctx.font = font
    for (const line of lines) textWidth = Math.max(textWidth, ctx.measureText(line).width)
    ctx.restore()
  }
  const width = Math.min(bounds.width, Math.max(144, Math.ceil(textWidth) + 4))
  const height = Math.min(bounds.height, Math.max(2, lines.length) * size * TEXT_LINE_HEIGHT)
  // 编辑框和导出的文字共用贴边后的起点。
  const left = Math.max(0, Math.min((point.x - crop.x) / scaleX, bounds.width - width))
  const top = Math.max(0, Math.min((point.y - crop.y) / scaleY, bounds.height - height))
  return {
    point: { x: crop.x + left * scaleX, y: crop.y + top * scaleY },
    size: size * scaleY,
    color,
    style: {
      left: `${left}px`,
      top: `${top}px`,
      width: `${width}px`,
      height: `${height}px`,
      color,
      fontFamily: TEXT_FONT_FAMILY,
      fontSize: `${size}px`,
      lineHeight: TEXT_LINE_HEIGHT,
    },
  }
})

// ---- 标注历史：快照栈，同时支持「新增」和「移动/弯曲」两类操作 ----
const history = shallowRef<Annotation[][]>([[]])
const cursorIndex = ref(0)
const marks = computed<Annotation[]>(() => history.value[cursorIndex.value] ?? [])
/** 手势过程中的实时预览（移动中的标注、被弯曲的箭头），提交后清空 */
const previewMarks = shallowRef<Annotation[] | null>(null)
const selected = shallowRef<Annotation | null>(null)

type Gesture =
  | { kind: 'draw'; pointer: number; stroke: Stroke }
  | { kind: 'move'; pointer: number; origin: Annotation; start: Point; changed: boolean }
  | { kind: 'bend'; pointer: number; changed: boolean; release: () => void }
const gesture = shallowRef<Gesture | null>(null)

const canUndo = computed(() => cursorIndex.value > 0)
const canRedo = computed(() => cursorIndex.value < history.value.length - 1)
const isDrawing = computed(() => !!gesture.value)
const hasEdits = computed(() => cursorIndex.value > 0 || !!textDraft.value || isDrawing.value)
/** 已画过标注（或有输入中的文字）时，画布需要接收指针事件以支持拖动 */
const interactive = computed(() => marks.value.length > 0 || !!props.tool)
const selectedMark = computed<Annotation | null>(() => {
  const mark = selected.value
  if (!mark) return null
  const list = (gesture.value ? previewMarks.value : null) ?? marks.value
  return list.includes(mark) ? mark : null
})
/** 选中箭头的弯曲控制手柄：未弯曲时停在中点，拖开即变贝塞尔曲线 */
const curveHandle = computed(() => {
  const mark = selectedMark.value
  if (!mark || mark.tool !== 'arrow' || props.disabled || gesture.value?.kind === 'draw')
    return null
  const { crop } = props
  const control = mark.control ?? {
    x: (mark.start.x + mark.end.x) / 2,
    y: (mark.start.y + mark.end.y) / 2,
  }
  return {
    left: `${((control.x - crop.x) / crop.width) * 100}%`,
    top: `${((control.y - crop.y) / crop.height) * 100}%`,
  }
})

let animation = 0
let mosaicSource: HTMLCanvasElement | undefined

let hover: Point | null = null
const nextNumber = computed(() =>
  marks.value.reduce(
    (n, mark) => (mark.tool === 'number' ? Math.max(n, (mark.number ?? 0) + 1) : n),
    1
  )
)
function paint(ctx: CanvasRenderingContext2D, preview: boolean) {
  ctx.save()
  ctx.translate(-props.crop.x, -props.crop.y)
  const activeStroke = gesture.value?.kind === 'draw' ? gesture.value.stroke : undefined
  const list = ((preview ? previewMarks.value : null) ?? marks.value).filter(
    mark => mark !== textDraft.value?.original
  )
  const annotations = preview && activeStroke ? [...list, activeStroke] : list
  if (props.frame && !mosaicSource && annotations.some(mark => mark.tool === 'mosaic')) {
    mosaicSource = document.createElement('canvas')
    mosaicSource.width = Math.ceil(props.frame.naturalWidth / MOSAIC_BLOCK)
    mosaicSource.height = Math.ceil(props.frame.naturalHeight / MOSAIC_BLOCK)
    mosaicSource
      .getContext('2d')
      ?.drawImage(
        props.frame,
        0,
        0,
        props.frame.naturalWidth / MOSAIC_BLOCK,
        props.frame.naturalHeight / MOSAIC_BLOCK
      )
  }
  drawAnnotations(ctx, annotations, mosaicSource)
  if (preview && props.tool === 'number' && hover && !gesture.value && canvas.value) {
    ctx.save()
    ctx.globalAlpha = 0.72
    drawAnnotations(
      ctx,
      [
        {
          tool: 'number',
          number: nextNumber.value,
          color: props.color,
          width: (props.width * props.crop.width) / canvas.value.getBoundingClientRect().width,
          start: hover,
          end: hover,
          points: [],
        },
      ],
      undefined
    )
    ctx.restore()
  }
  const outlined = selectedMark.value
  // 选中描边只在预览时画，导出的 PNG 不带选中框。
  if (preview && outlined && !activeStroke) drawSelectionOutline(ctx, outlined)
  ctx.restore()
}

function redraw() {
  if (animation) return
  animation = requestAnimationFrame(() => {
    animation = 0
    const layer = canvas.value
    const ctx = layer?.getContext('2d')
    if (!ctx || !layer) return
    ctx.clearRect(0, 0, layer.width, layer.height)
    paint(ctx, true)
  })
}

function commitMarks(next: Annotation[]) {
  previewMarks.value = null
  history.value = [...history.value.slice(0, cursorIndex.value + 1), next]
  cursorIndex.value = history.value.length - 1
  redraw()
}

function deleteSelected() {
  const mark = selectedMark.value
  if (!mark || gesture.value) return
  commitMarks(marks.value.filter(item => item !== mark))
  selected.value = null
}

function scaleForMark(text: boolean) {
  const bounds = canvas.value?.getBoundingClientRect()
  if (!bounds?.width || !bounds.height) return 1
  return text ? props.crop.height / bounds.height : props.crop.width / bounds.width
}

const selectedStyle = computed(() => {
  const draft = textDraft.value
  if (draft) return { tool: 'text' as const, color: draft.color, size: draft.size }
  const mark = selectedMark.value
  if (!mark) return null
  const size =
    mark.tool === 'text' ? mark.size / scaleForMark(true) : mark.width / scaleForMark(false)
  return { tool: mark.tool, color: mark.color, size: Math.round(size) }
})

let resizing: Annotation | null = null
function endResize() {
  resizing = null
}

function updateStyle(patch: { color?: string; size?: number }, continuous = false) {
  const draft = textDraft.value
  if (draft) {
    textDraft.value = { ...draft, ...patch }
    return
  }
  const mark = selectedMark.value
  if (!mark || gesture.value) return
  const changed = { ...mark, color: patch.color ?? mark.color }
  if (patch.size !== undefined) {
    if (changed.tool === 'text') changed.size = patch.size * scaleForMark(true)
    else changed.width = patch.size * scaleForMark(false)
  }
  const next = marks.value.map(item => (item === mark ? changed : item))
  if (continuous && resizing === mark) {
    history.value = [...history.value.slice(0, cursorIndex.value), next]
    redraw()
  } else commitMarks(next)
  resizing = continuous ? changed : null
  selected.value = changed
}

function clearSelection() {
  commitText()
  selected.value = null
  endResize()
  redraw()
}

function navigateHistory(delta: number) {
  endResize()
  const index = selected.value ? marks.value.indexOf(selected.value) : -1
  cursorIndex.value += delta
  selected.value = marks.value[index] ?? null
  redraw()
}

function undo() {
  commitText()
  if (gesture.value || cursorIndex.value === 0) return
  navigateHistory(-1)
}

function redo() {
  if (gesture.value || cursorIndex.value >= history.value.length - 1) return
  navigateHistory(1)
}

function pointAt(e: MouseEvent, bounds: DOMRect): Point {
  const { x, y, width, height } = props.crop
  return {
    x: x + Math.min(Math.max(0, ((e.clientX - bounds.left) * width) / bounds.width), width),
    y: y + Math.min(Math.max(0, ((e.clientY - bounds.top) * height) / bounds.height), height),
  }
}

function hitTestMark(point: Point): Annotation | null {
  const list = previewMarks.value ?? marks.value
  for (let i = list.length - 1; i >= 0; i--) {
    const mark = list[i]
    if (mark.tool === 'text') {
      const ctx = canvas.value?.getContext('2d')
      if (!ctx) continue
      ctx.save()
      ctx.font = `600 ${mark.size}px ${TEXT_FONT_FAMILY}`
      const lines = mark.text.split('\n')
      const width = Math.max(...lines.map(line => ctx.measureText(line).width))
      ctx.restore()
      if (
        point.x >= mark.point.x &&
        point.x <= mark.point.x + width &&
        point.y >= mark.point.y &&
        point.y <= mark.point.y + lines.length * mark.size * TEXT_LINE_HEIGHT
      )
        return mark
      continue
    }
    if (hitTestAnnotation(mark, point, mark.width / 2 + 6)) return mark
  }
  return null
}

function releasePointer(pointer: number) {
  const layer = canvas.value
  if (layer?.hasPointerCapture(pointer)) layer.releasePointerCapture(pointer)
}

function beginMove(hit: Annotation, pointer: number, point: Point) {
  selected.value = hit
  gesture.value = { kind: 'move', pointer, origin: hit, start: point, changed: false }
  previewMarks.value = marks.value
  redraw()
}

function applyDraw(active: Extract<Gesture, { kind: 'draw' }>, point: Point) {
  const stroke = active.stroke
  if (point.x === stroke.end.x && point.y === stroke.end.y) return
  stroke.end = point
  if (stroke.tool === 'pen' || stroke.tool === 'mosaic') stroke.points.push(point)
  redraw()
}

function applyMove(active: Extract<Gesture, { kind: 'move' }>, point: Point) {
  const dx = Math.round(point.x - active.start.x)
  const dy = Math.round(point.y - active.start.y)
  if (!dx && !dy && !active.changed) return
  active.changed = true
  const moved = translateAnnotation(active.origin, dx, dy)
  previewMarks.value = marks.value.map(mark => (mark === active.origin ? moved : mark))
  selected.value = moved
  redraw()
}

/** 弯曲箭头：控制点拖离中点即成曲线，拖回中点附近吸附回直线 */
function applyBend(active: Extract<Gesture, { kind: 'bend' }>, point: Point) {
  const mark = selected.value
  if (!mark || mark.tool !== 'arrow') return
  const bounds = canvas.value?.getBoundingClientRect()
  const snap = (8 * props.crop.width) / (bounds?.width || props.crop.width)
  const midX = (mark.start.x + mark.end.x) / 2
  const midY = (mark.start.y + mark.end.y) / 2
  const next = cloneAnnotation(mark)
  if (Math.hypot(point.x - midX, point.y - midY) <= snap) {
    if (next.control) {
      next.control = undefined
      active.changed = true
    }
  } else {
    if (!next.control || Math.hypot(point.x - next.control.x, point.y - next.control.y) > 0.5) {
      active.changed = true
    }
    next.control = point
  }
  previewMarks.value = (previewMarks.value ?? marks.value).map(item =>
    item === mark ? next : item
  )
  selected.value = next
  redraw()
}

function applyGesture(point: Point, snap = false) {
  const active = gesture.value
  if (!active) return
  if (active.kind === 'draw') {
    const { tool, start } = active.stroke
    if (snap && (tool === 'arrow' || tool === 'line')) {
      const dx = point.x - start.x,
        dy = point.y - start.y
      const angle = (Math.round(Math.atan2(dy, dx) / (Math.PI / 4)) * Math.PI) / 4
      point = {
        x: start.x + Math.cos(angle) * Math.hypot(dx, dy),
        y: start.y + Math.sin(angle) * Math.hypot(dx, dy),
      }
    }
    applyDraw(active, point)
  } else if (active.kind === 'move') applyMove(active, point)
  else applyBend(active, point)
}

function start(e: PointerEvent) {
  hover = null
  const { tool, disabled } = props
  const layer = canvas.value
  if (!layer || e.button !== 0 || gesture.value || disabled) return
  const bounds = layer.getBoundingClientRect()
  const point = pointAt(e, bounds)
  if (!tool) {
    // 空闲模式：按住已画的标记拖动；空白处放行给选区拖拽
    const hit = hitTestMark(point)
    if (hit) {
      e.preventDefault()
      e.stopPropagation()
      emit('activate')
      layer.setPointerCapture(e.pointerId)
      beginMove(hit, e.pointerId, point)
    } else if (selected.value) {
      selected.value = null
      redraw()
    }
    return
  }
  e.preventDefault()
  e.stopPropagation()
  commitText()
  emit('activate')
  const hit = hitTestMark(point)
  if (hit) {
    // 工具模式下按在已有标记上优先移动它，画新形状从空白处开始
    layer.setPointerCapture(e.pointerId)
    beginMove(hit, e.pointerId, point)
    return
  }
  selected.value = null
  if (tool === 'text') {
    textDraft.value = {
      point,
      bounds,
      color: props.color,
      size: props.textSize,
    }
    nextTick(() => textInput.value?.focus({ preventScroll: true }))
    return
  }
  const scale = props.crop.width / bounds.width
  layer.setPointerCapture(e.pointerId)
  gesture.value = {
    kind: 'draw',
    pointer: e.pointerId,
    stroke: {
      tool,
      number: tool === 'number' ? nextNumber.value : undefined,
      color: props.color,
      width: props.width * scale,
      start: point,
      end: point,
      points: [point],
    },
  }
  redraw()
}

function move(e: PointerEvent) {
  const layer = canvas.value
  const active = gesture.value
  if (!layer || (active && active.pointer !== e.pointerId)) return
  const point = pointAt(e, layer.getBoundingClientRect())
  if (active) {
    e.stopPropagation()
    applyGesture(point, e.shiftKey)
    return
  }
  if (props.tool === 'number') {
    hover = hitTestMark(point) ? null : point
    redraw()
  }
  // 悬停反馈：工具模式下按到已有标记会优先移动，光标相应提示
  if (!props.disabled && props.tool) layer.style.cursor = hitTestMark(point) ? 'move' : ''
}

function end(e: PointerEvent) {
  const active = gesture.value
  if (!active || active.pointer !== e.pointerId) return
  const layer = canvas.value
  if (layer) applyGesture(pointAt(e, layer.getBoundingClientRect()), e.shiftKey)
  gesture.value = null
  if (active.kind === 'bend') active.release()
  else releasePointer(active.pointer)
  if (active.kind === 'draw') {
    const { stroke } = active
    if (
      stroke.tool === 'number' ||
      stroke.tool === 'pen' ||
      stroke.tool === 'mosaic' ||
      Math.hypot(stroke.end.x - stroke.start.x, stroke.end.y - stroke.start.y) >= 2
    ) {
      commitMarks([...marks.value, stroke])
      selected.value = stroke
    } else {
      redraw()
    }
  } else if (active.changed && previewMarks.value) {
    commitMarks(previewMarks.value)
  } else {
    previewMarks.value = null
    redraw()
  }
}

function abortStroke(e?: PointerEvent) {
  const active = gesture.value
  if (!active || (e && e.pointerId !== active.pointer)) {
    // 无手势时（Esc）：先取消选中，再由覆盖窗决定是否退出截图
    if (!e && !active && selected.value) {
      selected.value = null
      redraw()
      return true
    }
    return false
  }
  gesture.value = null
  previewMarks.value = null
  if (active.kind === 'bend') active.release()
  else releasePointer(active.pointer)
  redraw()
  return true
}

function startBend(e: PointerEvent) {
  const handleEl = e.currentTarget as HTMLElement | null
  const mark = selectedMark.value
  if (
    !handleEl ||
    !mark ||
    mark.tool !== 'arrow' ||
    gesture.value ||
    e.button !== 0 ||
    props.disabled
  )
    return
  e.preventDefault()
  handleEl.setPointerCapture(e.pointerId)
  const pointer = e.pointerId
  gesture.value = {
    kind: 'bend',
    pointer,
    changed: false,
    release: () => {
      if (handleEl.hasPointerCapture(pointer)) handleEl.releasePointerCapture(pointer)
    },
  }
}

function bendMove(e: PointerEvent) {
  const active = gesture.value
  const layer = canvas.value
  if (!active || active.kind !== 'bend' || active.pointer !== e.pointerId || !layer) return
  applyGesture(pointAt(e, layer.getBoundingClientRect()), e.shiftKey)
}

function editText(e: MouseEvent) {
  if (!canvas.value || props.disabled) return
  const bounds = canvas.value.getBoundingClientRect()
  const hit = hitTestMark(pointAt(e, bounds))
  if (hit?.tool !== 'text') return
  e.stopPropagation()
  selected.value = null
  textValue.value = hit.text
  textDraft.value = { ...hit, size: hit.size / scaleForMark(true), bounds, original: hit }
  nextTick(() => textInput.value?.focus({ preventScroll: true }))
}

function commitText() {
  const original = textDraft.value?.original
  const layout = textLayout.value
  if (!layout) return
  const { point, color, size } = layout
  const text = textValue.value
  textDraft.value = null
  textValue.value = ''
  if (text.trim()) {
    const mark: Annotation = { tool: 'text', point, color, size, text }
    commitMarks(
      original ? marks.value.map(item => (item === original ? mark : item)) : [...marks.value, mark]
    )
    selected.value = mark
  }
}

function onTextKey(e: KeyboardEvent) {
  if (e.isComposing || e.keyCode === 229) return
  if (e.key === 'Escape') {
    e.preventDefault()
    e.stopPropagation()
    textDraft.value = null
    textValue.value = ''
    emit('activate')
  } else if (e.key === 'Enter' && !e.shiftKey) {
    e.preventDefault()
    e.stopPropagation()
    commitText()
    emit('activate')
  }
}

async function exportPng(): Promise<string | undefined> {
  commitText()
  if (!marks.value.length) return undefined
  const frame = props.frame
  const { x, y, width, height } = props.crop
  const output = document.createElement('canvas')
  output.width = width
  output.height = height
  const ctx = output.getContext('2d')
  if (!ctx || !frame) throw new Error('PNG canvas unavailable')
  ctx.drawImage(frame, x, y, width, height, 0, 0, width, height)
  paint(ctx, false)
  const blob = await new Promise<Blob>((resolve, reject) => {
    output.toBlob(
      value => (value ? resolve(value) : reject(new Error('PNG encoding failed'))),
      'image/png'
    )
  })
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(reader.result as string)
    reader.onerror = () => reject(reader.error)
    reader.readAsDataURL(blob)
  })
}

watch(() => props.crop, redraw, { flush: 'post' })
watch(
  () => props.frame,
  () => {
    mosaicSource = undefined
    redraw()
  }
)
watch(
  () => props.tool,
  () => {
    hover = null
    commitText()
    redraw()
  }
)
watch([textDraft, () => props.width, () => props.color], redraw)
onUnmounted(() => cancelAnimationFrame(animation))

defineExpose({
  deleteSelected,
  selectedStyle,
  updateStyle,
  endResize,
  clearSelection,
  canUndo,
  canRedo,
  hasEdits,
  isDrawing,
  undo,
  redo,
  abortStroke,
  exportPng,
})
</script>

<style scoped>
.annotation-layer {
  position: absolute;
  inset: 0;
  display: block;
  width: 100%;
  height: 100%;
  pointer-events: none;
  touch-action: none;
}

/* 已有标注时画布可交互：按住标记拖动移动，空白处事件穿透给选区 */
.annotation-layer.interactive {
  pointer-events: auto;
}

.annotation-layer.drawing {
  cursor: crosshair;
}

/* 箭头弯曲控制手柄：未弯曲时停在线段中点 */
.curve-handle {
  position: absolute;
  width: 12px;
  height: 12px;
  transform: translate(-50%, -50%);
  border: 1.5px solid var(--accent, #539bf5);
  border-radius: 50%;
  background: #fff;
  box-shadow: 0 1px 3px rgba(0, 0, 0, 0.28);
  cursor: grab;
  touch-action: none;
  z-index: 2;
}

.curve-handle:active {
  cursor: grabbing;
}

.curve-handle::before {
  position: absolute;
  inset: -5px;
  content: '';
}

.capture-text {
  position: absolute;
  box-sizing: border-box;
  z-index: 1;
  padding: 0;
  resize: none;
  border: 0;
  outline: 1px solid #69b8ff;
  border-radius: 5px;
  background: #0f1218;
  font-weight: 600;
  white-space: pre;
  scrollbar-width: none;
  user-select: text;
}

.capture-text::placeholder { color: #c0c9d5; }
</style>
