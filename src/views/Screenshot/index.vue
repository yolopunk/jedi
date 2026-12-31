<template>
  <main class="capture-page">
    <div class="studio">
      <!-- 页头：标题 + 导入 / 录屏 / 区域截图 -->
      <header class="between capture-head">
        <div class="heading">
          <h1 class="page-heading">{{ t('desktop.capture.title') }}</h1>
          <small>{{ t('desktop.capture.subtitle') }}</small>
        </div>
        <div class="row head-actions page-toolbar">
          <button class="btn outline" type="button" :disabled="importing" @click="importImage">
            <v-progress-circular v-if="importing" indeterminate size="15" width="2" />
            <v-icon v-else :icon="mdiFolderOpenOutline" size="17" aria-hidden="true" />
            {{ t('screenshot.import') }}
          </button>
          <button class="btn outline" type="button" :disabled="capturing" @click="startRecordFlow">
            <v-icon :icon="mdiVideoOutline" size="17" aria-hidden="true" />
            {{ t('desktop.capture.recordNav') }}
          </button>
          <button class="btn primary" type="button" :disabled="capturing" @click="startCapture">
            <v-progress-circular v-if="capturing" indeterminate size="15" width="2" />
            <v-icon v-else :icon="mdiCropFree" size="17" aria-hidden="true" />
            {{ t('desktop.capture.regionCapture') }}
            <span v-for="part in hotkeyParts" :key="part" class="kbd-chip">{{ part }}</span>
          </button>
          <button
            class="btn ghost"
            type="button"
            :disabled="settingKeys"
            :aria-pressed="pinKeys"
            :title="t('screenshot.pinKeys')"
            @click="togglePinKeys"
          >
            {{ pinKeys ? '✓ ' : '' }}F3 · {{ t('screenshot.pinPreview') }}
          </button>
        </div>
      </header>

      <v-alert v-if="error" class="gallery-alert" type="error" variant="tonal" closable @click:close="error = ''">{{ error }}</v-alert>

      <!-- 工具条：类型页签 + 搜索 / 缩略图 / 批量选择 -->
      <div class="between list-toolbar">
        <div class="row tabs" role="group" :aria-label="t('screenshot.filter.label')">
          <button
            v-for="option in filterOptions"
            :key="option.kind"
            type="button"
            class="tab"
            :class="{ selected: filterKind === option.kind }"
            :aria-pressed="filterKind === option.kind"
            @click="filterKind = option.kind"
          >
            {{ option.label }}
            <span class="tab-count">{{ option.count }}</span>
          </button>
        </div>
        <div class="row toolbar-controls">
          <input v-model="searchName" type="search" class="shot-search" :aria-label="t('screenshot.searchName')" :placeholder="t('screenshot.searchName')" />
          <label class="density-control">
            <v-icon :icon="mdiImageSizeSelectLarge" size="15" aria-hidden="true" />
            <input v-model.number="thumbnailSize" type="range" min="220" max="380" step="20" :aria-label="t('desktop.capture.thumbSize')" :title="t('desktop.capture.thumbSize')" />
          </label>
          <button class="btn" type="button" :class="{ selected: selectMode }" :aria-pressed="selectMode" @click="toggleSelectMode">
            <v-icon :icon="mdiCheckCircleOutline" size="15" aria-hidden="true" />
            {{ selectMode ? t('desktop.capture.deselect') : t('screenshot.select') }}
          </button>
          <button class="btn icon-only" type="button" :aria-label="t('common.refresh')" @click="loadRecent">
            <v-progress-circular v-if="loading" indeterminate size="15" width="2" />
            <v-icon v-else :icon="mdiRefresh" size="17" aria-hidden="true" />
          </button>
        </div>
      </div>

      <!-- 批量选择条：已选计数 + 移除所选 -->
      <div v-if="selectMode && selectedPaths.size" class="between quiet select-quiet" role="toolbar" :aria-label="t('screenshot.select')">
        <span class="quiet-text">
          {{ t('screenshot.selectedCount', { count: selectedPaths.size }) }}
          <small>{{ formatSize(selectedSize) }}</small>
        </span>
        <div class="row">
          <button class="btn outline danger" type="button" :disabled="deleteBusy" @click="deleteSelected">
            <v-icon :icon="mdiTrashCanOutline" size="15" aria-hidden="true" />
            {{ t('desktop.capture.removeSelected') }}
          </button>
          <button class="btn ghost" type="button" @click="clearSelection">{{ t('desktop.capture.deselect') }}</button>
          <span class="kbd-hint">Del</span>
        </div>
      </div>

      <!-- 画廊 -->
      <section class="gallery" :aria-label="t('screenshot.recent')" :aria-busy="loading">
        <div v-if="visibleGroups.length" class="shot-grid" :style="{ '--thumbnail-size': `${thumbnailSize}px` }">
          <article
            v-for="item in flatItems"
            :key="item.path"
            class="capture-card"
            :class="{
              selected: selectedPaths.has(item.path),
              fresh: isFresh(item),
              developing: developing.has(item.path),
            }"
          >
            <button class="capture-open" type="button" :aria-label="item.name" @click="onCardClick(item)" @pointerenter="hoverPath = item.path" @pointerleave="hoverPath = hoverPath === item.path ? '' : hoverPath">
              <span class="thumb-frame">
                <template v-if="item.kind === 'video'">
                  <span class="thumb-video">
                    <v-icon :icon="mdiFileVideoOutline" size="30" aria-hidden="true" />
                    <span>{{ t('desktop.capture.kindBadge.video') }}</span>
                  </span>
                </template>
                <img v-else-if="!brokenImages.has(item.path)" :key="`${item.path}:${imageRetries[item.path] || 0}`" :src="thumbSrc(item.path)" :alt="item.name" loading="lazy" draggable="false" @error="onThumbError(item.path)" />
                <span v-else class="thumb-broken">
                  <v-icon :icon="mdiImageOffOutline" size="22" aria-hidden="true" />
                  <span class="thumb-broken-text">{{ t('screenshot.imageMissing') }}</span>
                </span>
                <span class="kind-badge" aria-hidden="true">{{ kindLabel(item) }}</span>
                <span v-if="isFresh(item)" class="fresh-banner">
                  <span class="fresh-dot" aria-hidden="true"></span>{{ t('screenshot.freshBadge') }}
                </span>
              </span>
              <span class="between card-info">
                <b>{{ item.name }}</b>
                <small><time>{{ formatDate(item.modifiedMs) }}</time></small>
              </span>
            </button>
            <button v-if="brokenImages.has(item.path)" type="button" class="thumb-retry" @click="retryThumb(item.path)">{{ t('screenshot.retryImage') }}</button>
            <button
              v-if="selectMode"
              type="button"
              class="card-check"
              :class="{ checked: selectedPaths.has(item.path) }"
              :aria-label="t('screenshot.select')"
              :aria-pressed="selectedPaths.has(item.path)"
              @click.stop="toggleSelect(item.path)"
            >
              <v-icon v-if="selectedPaths.has(item.path)" :icon="mdiCheck" size="12" aria-hidden="true" />
            </button>
            <button
              v-else
              type="button"
              class="card-delete"
              :aria-label="`${t('screenshot.delete')} ${item.name}`"
              :title="t('screenshot.delete')"
              @click.stop="askDelete(item)"
            >
              <v-icon :icon="mdiTrashCanOutline" size="14" aria-hidden="true" />
            </button>
          </article>
        </div>
        <div v-else-if="loading" class="gallery-skeleton" :aria-label="t('common.refresh')"><div v-for="i in 6" :key="i" class="skeleton-frame"></div></div>
        <EmptyResult
          v-else-if="recent.length"
          :message="t('desktop.capture.emptyFiltered')"
          :action="t('common.clearFilters')"
          @reset="resetFilters"
        />
        <div v-else-if="!error" class="empty-state">
          <div class="empty-frames" aria-hidden="true"><span></span><span><v-icon :icon="mdiCropFree" size="32" /></span><span></span></div>
          <h3>{{ t('screenshot.recentEmpty') }}</h3><p>{{ t('screenshot.galleryDescription') }}</p>
          <button class="btn primary" type="button" :disabled="capturing" @click="startCapture">
            <v-icon :icon="mdiCrop" size="17" aria-hidden="true" />
            {{ t('screenshot.start') }}
          </button>
        </div>
      </section>

      <!-- 底部快捷入口 -->
      <div class="between keyline">
        <button class="btn ghost" type="button" :disabled="!latestImage" @click="openLatest('ocr')">
          <v-icon :icon="mdiTextRecognition" size="17" aria-hidden="true" />
          {{ t('desktop.capture.quickLinks.ocr') }}
        </button>
        <button class="btn ghost" type="button" :disabled="!latestImage" @click="openLatest('annotate')">
          <v-icon :icon="mdiPencilOutline" size="17" aria-hidden="true" />
          {{ t('desktop.capture.quickLinks.annotate') }}
        </button>
        <button class="btn ghost" type="button" :disabled="!latestImage" @click="openLatest('beautify')">
          <v-icon :icon="mdiImageEditOutline" size="17" aria-hidden="true" />
          {{ t('desktop.capture.quickLinks.beauty') }}
        </button>
        <button class="btn ghost" type="button" :disabled="capturing" @click="startLongShot">
          <v-icon :icon="mdiArrowCollapseDown" size="17" aria-hidden="true" />
          {{ t('desktop.capture.quickLinks.longShot') }}
        </button>
        <button class="btn selected" type="button" :disabled="!latestImage" @click="askAbout(latestImage)">
          <v-icon :icon="mdiRobotOutline" size="17" aria-hidden="true" />
          {{ t('desktop.capture.quickLinks.ask') }}
        </button>
      </div>
    </div>

    <!-- 快速预览：标注 / 美化 / 识别文字 / 截图问答的宿主 -->
    <v-dialog :model-value="!!selected" max-width="1440" transition="dialog-bottom-transition" @update:model-value="selected = null">
      <div v-if="selected" class="quicklook">
        <header class="between ql-topbar">
          <div class="row">
            <button class="btn outline" type="button" @click="closePreview">
              <v-icon :icon="mdiChevronLeft" size="15" aria-hidden="true" />
              {{ t('desktop.capture.mark.library') }}
            </button>
            <span class="ql-divider" aria-hidden="true"></span>
            <div class="ql-title">
              <strong>{{ selected.name }}</strong>
              <small>
                <template v-if="editorMode !== 'beautify'">{{ t('desktop.capture.mark.previewTag') }} · </template>
                <template v-if="previewPixelLabel">{{ previewPixelLabel }} · </template>{{ formatSize(selected.size) }} · {{ formatDate(selected.modifiedMs) }}
              </small>
            </div>
          </div>
          <div class="row ql-actions">
            <template v-if="selected.kind === 'video'">
              <button class="btn primary" type="button" @click="openVideo(selected.path)">
                <v-icon :icon="mdiPlayCircleOutline" size="16" aria-hidden="true" />
                {{ t('screenshot.openFile') }}
              </button>
            </template>
            <template v-else-if="!editorMode">
              <button class="btn primary" type="button" :disabled="copyingImage" @click="copyImage">
                {{ copyDone ? t('screenshot.copied') : t('screenshot.copyImage') }}
              </button>
              <button class="btn outline" type="button" @click="pinCurrent">{{ t('screenshot.pin.action') }}</button>
              <button class="btn outline" type="button" :class="{ selected: showOcr }" :aria-pressed="showOcr" @click="toggleOcr">
                <v-icon :icon="mdiTextRecognition" size="16" aria-hidden="true" />
                {{ t('screenshot.ocr.shortcut') }}
              </button>
              <button class="btn selected" type="button" @click="askAbout(selected)">
                <v-icon :icon="mdiRobotOutline" size="16" aria-hidden="true" />
                {{ t('desktop.capture.quickLinks.ask') }}
              </button>
            </template>
            <!-- 标注模式沿用 Mark 页的底栏：识别文字与问答仍可用；复制 / 保存副本在编辑器自己的动作条里 -->
            <template v-else-if="editorMode === 'annotate'">
              <button class="btn outline" type="button" @click="toggleOcr">
                <v-icon :icon="mdiTextRecognition" size="16" aria-hidden="true" />
                {{ t('screenshot.ocr.shortcut') }}
              </button>
              <button class="btn selected" type="button" @click="askAbout(selected)">
                <v-icon :icon="mdiRobotOutline" size="16" aria-hidden="true" />
                {{ t('desktop.capture.quickLinks.ask') }}
              </button>
            </template>
            <!-- 查看模式：预览 / 标注 / 美化。标注与美化之间只切换模式，同一编辑器实例不重建，标注不丢 -->
            <div v-if="selected.kind !== 'video'" class="mode-switch" role="group" :aria-label="t('desktop.capture.editor.switchLabel')">
              <button type="button" class="btn mode-btn" :class="{ selected: editorMode === null }" :aria-pressed="editorMode === null" @click="editorMode = null">
                <v-icon :icon="mdiEyeOutline" size="15" aria-hidden="true" />
                {{ t('desktop.capture.editor.preview') }}
              </button>
              <button type="button" class="btn mode-btn" :class="{ selected: editorMode === 'annotate' }" :aria-pressed="editorMode === 'annotate'" :title="t('desktop.capture.mark.annotateHint')" @click="editorMode = 'annotate'">
                <v-icon :icon="mdiPencilOutline" size="15" aria-hidden="true" />
                {{ t('desktop.capture.editor.annotate') }}
              </button>
              <button type="button" class="btn mode-btn" :class="{ selected: editorMode === 'beautify' }" :aria-pressed="editorMode === 'beautify'" @click="editorMode = 'beautify'">
                <v-icon :icon="mdiImageEditOutline" size="15" aria-hidden="true" />
                {{ t('desktop.capture.editor.beauty') }}
              </button>
            </div>
            <button class="btn outline danger" type="button" @click="askDelete(selected)">{{ t('screenshot.delete') }}</button>
          </div>
        </header>

        <div class="ql-body">
          <BeautifyEditor v-if="editorMode && selected.kind !== 'video'" class="ql-editor" :path="selected.path" :mode="editorMode ?? 'beautify'" @saved="onStyledSaved" @notice="showNote" />
          <template v-else>
            <!-- 日期时间轴 -->
            <aside class="ql-rail" aria-label="Dates">
              <span class="rail-year">{{ railYear }}</span>
              <button
                v-for="group in groups"
                :key="group.key"
                type="button"
                class="rail-day"
                :class="{ active: group.items.some(gi => gi.path === selected?.path) }"
                @click="jumpToGroup(group)"
              >
                <span class="rail-label">{{ railLabel(group) }}</span>
                <span class="rail-dot" aria-hidden="true"></span>
              </button>
            </aside>

            <!-- 画面 + 胶片条 -->
            <div class="ql-stage" :class="{ 'has-ocr': showOcr }">
              <div
                class="stage-canvas"
                :class="{ 'is-actual': previewZoom === 'actual', 'is-panning': panning }"
                tabindex="0"
                :aria-label="t('screenshot.preview')"
                @pointerdown="onPanStart"
                @pointermove="onPanMove"
                @pointerup="onPanEnd"
                @pointercancel="onPanEnd"
                @lostpointercapture="onPanEnd"
              >
                <div v-if="previewFailed" role="alert" class="thumb-broken"><span>{{ t('screenshot.imageMissing') }}</span><button class="btn outline" type="button" @click="retryThumb(selected.path); previewFailed = false">{{ t('screenshot.retryImage') }}</button></div>
                <div v-else-if="selected.kind === 'video'" class="stage-video">
                  <video class="preview-video" :src="thumbSrc(selected.path)" controls playsinline></video>
                </div>
                <div v-else class="stage-card">
                  <img :src="thumbSrc(selected.path)" :alt="selected.name" draggable="false" :style="previewStyle" @load="onPreviewLoad" @error="previewFailed = true" />
                </div>
              </div>

              <div class="ql-strip">
                <span class="strip-keys" aria-hidden="true">← →</span>
                <div v-if="selected.kind !== 'video'" class="zoom-toggle">
                  <button type="button" class="zoom-chip" :class="{ active: previewZoom === 'fit' }" @click="previewZoom = 'fit'">{{ t('screenshot.fitWindow') }}</button>
                  <button type="button" class="zoom-chip" :class="{ active: previewZoom === 'actual' }" :disabled="!previewPixels" @click="previewZoom = 'actual'">{{ t('screenshot.actualSize') }}</button>
                </div>
                <div class="strip-thumbs">
                  <button
                    v-for="(item, index) in recent"
                    :key="item.path"
                    type="button"
                    class="strip-thumb"
                    :class="{ current: item.path === selected.path }"
                    :aria-label="item.name"
                    @click="selectByIndex(index)"
                  >
                    <img v-if="item.kind !== 'video'" :src="thumbSrc(item.path)" alt="" loading="lazy" draggable="false" />
                    <v-icon v-else :icon="mdiFileVideoOutline" size="18" aria-hidden="true" />
                    <span v-if="item.path === selected.path" class="strip-underline" aria-hidden="true"></span>
                  </button>
                </div>
                <span class="strip-count">{{ (stripIndex + 1).toString().padStart(2, '0') }} / {{ recent.length }}</span>
              </div>
            </div>

            <!-- 识别文字：面板里的「标注」直接进入标注模式，不再绕道美化 -->
            <OcrPanel v-if="showOcr && selected.kind !== 'video'" :key="selected.path" v-model="ocrDraft" :path="selected.path" @annotate="editorMode = 'annotate'" />
          </template>
        </div>
      </div>
    </v-dialog>

    <!-- 删除确认 -->
    <v-dialog :model-value="!!deleting" max-width="400" @update:model-value="v => { if (!v) deleting = null }">
      <div v-if="deleting" class="delete-panel" role="alertdialog" :aria-label="t('screenshot.deleteTitle')">
        <h3 class="delete-title">{{ deleting.name ? t('screenshot.deleteTitle') : t('screenshot.deleteBatchTitle', { count: selectedPaths.size }) }}</h3>
        <p class="delete-text">{{ deleting.name ? t('screenshot.deleteConfirm', { name: deleting.name }) : t('screenshot.deleteBatchConfirm', { count: selectedPaths.size }) }}</p>
        <div class="delete-actions">
          <button class="btn outline" type="button" @click="deleting = null">{{ t('common.cancel') }}</button>
          <button class="btn solid-danger" type="button" :disabled="deleteBusy" @click="confirmDelete">
            {{ deleteBusy ? '…' : t('screenshot.delete') }}
          </button>
        </div>
      </div>
    </v-dialog>

    <!-- 操作提示（设计稿的 feedback 浮条） -->
    <transition name="bar-rise">
      <div v-if="note" class="feedback" role="status">
        <span class="feedback-text">{{ note }}</span>
        <button class="feedback-dismiss" type="button" :aria-label="t('common.close')" @click="dismissNote">
          <v-icon :icon="mdiClose" size="15" aria-hidden="true" />
        </button>
      </div>
    </transition>

    <!-- 存入提示（捕捉反馈） -->
    <transition name="bar-rise">
      <div v-if="savedToast" class="feedback saved-feedback" role="status">
        <span class="st-check" aria-hidden="true">
          <v-icon :icon="mdiCheck" size="9" aria-hidden="true" />
        </span>
        <span class="feedback-text">{{ t('screenshot.savedToast') }}</span>
        <button v-if="savedVideo" class="feedback-action open-video" type="button" @click="openVideo(savedToastPath)">{{ t('screenshot.openFile') }}</button>
        <button v-else-if="savedToastPath" class="feedback-action" type="button" @click="pinFresh(savedToastPath)">{{ t('screenshot.pin.action') }}</button>
        <button class="feedback-dismiss" type="button" :aria-label="t('common.close')" @click="savedToastPath = ''">
          <v-icon :icon="mdiClose" size="15" aria-hidden="true" />
        </button>
      </div>
    </transition>
  </main>
</template>

<script setup lang="ts">
import {
  mdiArrowCollapseDown,
  mdiCheck,
  mdiCheckCircleOutline,
  mdiChevronLeft,
  mdiClose,
  mdiCrop,
  mdiCropFree,
  mdiEyeOutline,
  mdiFileVideoOutline,
  mdiFolderOpenOutline,
  mdiImageEditOutline,
  mdiImageOffOutline,
  mdiImageSizeSelectLarge,
  mdiPencilOutline,
  mdiPlayCircleOutline,
  mdiRefresh,
  mdiRobotOutline,
  mdiTextRecognition,
  mdiTrashCanOutline,
  mdiVideoOutline,
} from '@mdi/js'
import { convertFileSrc } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { openAsk, pendingAsk } from '@/agent/desktopAsk'
import {
  copyScreenshotFile,
  deleteScreenshot,
  importScreenshot,
  listScreenshots,
  openScreenshotFile,
  pinScreenshotFile,
  type recognizeScreenshot,
  type ScreenshotItem,
  screenshotBegin,
  setPinKeys,
} from '@/api/screenshot'
import EmptyResult from '@/components/common/EmptyResult.vue'
import { useScreenshotHotkey } from '@/composables/useScreenshotHotkey'
import BeautifyEditor from './BeautifyEditor.vue'
import OcrPanel from './OcrPanel.vue'

type FilterKind = 'all' | 'image' | 'long' | 'video'

const { t, locale } = useI18n()
const { hotkey } = useScreenshotHotkey()
/** F1 / Ctrl + Alt + S 的分段展示 */
const hotkeyParts = computed(() =>
  hotkey.value
    .split('+')
    .map(p => p.trim())
    .filter(Boolean)
)
const recent = ref<ScreenshotItem[]>([])
const thumbnailSize = ref(280)
const groups = computed(() => {
  const result: { key: string; title: string; items: ScreenshotItem[] }[] = []
  for (const item of recent.value) {
    const date = new Date(item.modifiedMs)
    const key = `${date.getFullYear()}-${date.getMonth()}-${date.getDate()}`
    let group = result.find(group => group.key === key)
    if (!group) {
      group = {
        key,
        title: new Intl.DateTimeFormat(locale.value, {
          year: 'numeric',
          month: 'long',
          day: 'numeric',
        }).format(date),
        items: [],
      }
      result.push(group)
    }
    group.items.push(item)
  }
  return result
})

// ---- 类型与筛选 ----

/** 条目类型：长图按文件名前缀（兼容旧版 Scroll_）识别 */
function kindOf(item: ScreenshotItem): Exclude<FilterKind, 'all'> {
  if (item.kind === 'video') return 'video'
  if (/^(?:Jedi_)?Scroll_/.test(item.name)) return 'long'
  return 'image'
}

/** 角标文案：设计稿措辞（截图 / 长截图 / 录屏） */
function kindLabel(item: ScreenshotItem): string {
  return t(`desktop.capture.kindBadge.${kindOf(item)}`)
}

const filterKind = ref<FilterKind>('all')
const filterOptions = computed(() => [
  { kind: 'all' as FilterKind, label: t('desktop.capture.tabs.all'), count: recent.value.length },
  {
    kind: 'image' as FilterKind,
    label: t('desktop.capture.tabs.image'),
    count: recent.value.filter(item => kindOf(item) === 'image').length,
  },
  {
    kind: 'long' as FilterKind,
    label: t('desktop.capture.tabs.long'),
    count: recent.value.filter(item => kindOf(item) === 'long').length,
  },
  {
    kind: 'video' as FilterKind,
    label: t('desktop.capture.tabs.video'),
    count: recent.value.filter(item => kindOf(item) === 'video').length,
  },
])

const searchName = ref('')
function resetFilters() {
  filterKind.value = 'all'
  searchName.value = ''
}

const visibleGroups = computed(() =>
  groups.value
    .map(group => ({
      ...group,
      items: group.items.filter(
        item =>
          (filterKind.value === 'all' || kindOf(item) === filterKind.value) &&
          item.name.toLowerCase().includes(searchName.value.trim().toLowerCase())
      ),
    }))
    .filter(group => group.items.length > 0)
)

/** 设计稿为平铺网格：分组仅用于筛选与日期轴，画廊展示用扁平列表 */
const flatItems = computed(() => visibleGroups.value.flatMap(group => group.items))

/** 最新一张图片：底部快捷入口（识别 / 美化 / 问答）的默认对象 */
const latestImage = computed(() => recent.value.find(item => item.kind !== 'video') ?? null)

// ---- 操作提示（feedback 浮条）----

const note = ref('')
let noteTimer: number | null = null

function showNote(message: string) {
  note.value = message
  if (noteTimer) window.clearTimeout(noteTimer)
  noteTimer = window.setTimeout(dismissNote, 8000)
}

function dismissNote() {
  note.value = ''
  if (noteTimer) window.clearTimeout(noteTimer)
  noteTimer = null
}

// ---- 多选 ----

const selectMode = ref(false)
const selectedPaths = ref(new Set<string>())
const selectedSize = computed(() =>
  recent.value
    .filter(item => selectedPaths.value.has(item.path))
    .reduce((sum, item) => sum + item.size, 0)
)

function toggleSelectMode() {
  selectMode.value = !selectMode.value
  if (!selectMode.value) selectedPaths.value = new Set()
}

function toggleSelect(path: string) {
  const next = new Set(selectedPaths.value)
  if (next.has(path)) next.delete(path)
  else next.add(path)
  selectedPaths.value = next
}

function clearSelection() {
  selectedPaths.value = new Set()
}

function deleteSelected() {
  if (!selectedPaths.value.size) return
  deleting.value = { name: '', path: '', size: 0, modifiedMs: 0, kind: 'image' }
}

// ---- 快取新片（捕捉反馈）----

const FRESH_WINDOW_MS = 5 * 60 * 1000
/** 本会话内新入库的路径：播放显影动画 */
const developing = ref(new Set<string>())
const savedToastPath = ref('')
const savedVideo = computed(() => /\.mp4$/i.test(savedToastPath.value))
let savedToastTimer: number | null = null
const savedToast = computed(() => !!savedToastPath.value)

function isFresh(item: ScreenshotItem): boolean {
  return Date.now() - item.modifiedMs < FRESH_WINDOW_MS
}

function onScreenshotSaved(path: string) {
  if (!path) return
  developing.value = new Set([...developing.value, path])
  savedToastPath.value = path
  if (savedToastTimer) window.clearTimeout(savedToastTimer)
  savedToastTimer = window.setTimeout(() => {
    savedToastPath.value = ''
  }, 4200)
}

async function pinFresh(path: string) {
  savedToastPath.value = ''
  try {
    await pinScreenshotFile(path)
  } catch (err) {
    error.value = t('screenshot.pin.failed', { message: String(err) })
  }
}

// ---- 预览（快速预览）----
/**
 * 编辑器模式：annotate = 标注（Mark），beautify = 美化（Beauty），null = 纯预览。
 * 两种编辑模式共用同一个 BeautifyEditor 实例，只切换 mode，标注不会因切换而丢失。
 */
type EditorMode = 'annotate' | 'beautify'
const selected = ref<ScreenshotItem | null>(null)
const editorMode = ref<EditorMode | null>(null)
const showOcr = ref(false)
// 仅在本次预览内保留校对内容，切换图片或退出预览即清空。
const ocrDraft = ref<Awaited<ReturnType<typeof recognizeScreenshot>> | null>(null)
let copyTimer: number | undefined
let previewVersion = 0
const copyingImage = ref(false)
const copyDone = ref(false)
const previewZoom = ref<'fit' | 'actual'>('fit')
const previewPixels = ref<{ w: number; h: number } | null>(null)
const panning = ref(false)
const previewFailed = ref(false)
let panOrigin = { x: 0, y: 0, left: 0, top: 0 }
const imageRetries = ref<Record<string, number>>({})
const brokenImages = ref(new Set<string>())

const stripIndex = computed(() =>
  selected.value
    ? Math.max(
        0,
        recent.value.findIndex(item => item.path === selected.value!.path)
      )
    : 0
)

const railYear = computed(() =>
  selected.value ? new Date(selected.value.modifiedMs).getFullYear().toString() : ''
)

function railLabel(group: { items: ScreenshotItem[] }): string {
  const date = new Date(group.items[0]?.modifiedMs ?? Date.now())
  return `${(date.getMonth() + 1).toString().padStart(2, '0')}·${date.getDate().toString().padStart(2, '0')}`
}

function jumpToGroup(group: { items: ScreenshotItem[] }) {
  const [first] = group.items
  if (first) selectItem(first)
}

function selectItem(item: ScreenshotItem) {
  selected.value = item
  editorMode.value = null
}

function onCardClick(item: ScreenshotItem) {
  if (selectMode.value) {
    toggleSelect(item.path)
    return
  }
  selectItem(item)
}

function selectByIndex(index: number) {
  const item = recent.value[index]
  if (item) selected.value = item
}

function closePreview() {
  selected.value = null
}

/** 预览里的按键：Esc 收起、← → 切换、空格收起。编辑器与文字输入各自处理按键，不在这里抢。 */
function onPreviewKeyDown(event: KeyboardEvent) {
  if (!selected.value || editorMode.value) return
  const target = event.target as HTMLElement | null
  const typing =
    !!target &&
    (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.isContentEditable)
  if (event.key === 'Escape') {
    event.preventDefault()
    closePreview()
    return
  }
  // 正在输入文字（如识别结果）时不切换、不收起
  if (typing) return
  // 焦点在按钮等控件上时空格交给控件自己触发
  if (event.key === ' ' && target?.closest('button, a, [role="button"]')) return
  if (event.key === 'ArrowLeft') {
    event.preventDefault()
    const prev = (stripIndex.value - 1 + recent.value.length) % recent.value.length
    selectByIndex(prev)
  } else if (event.key === 'ArrowRight') {
    event.preventDefault()
    selectByIndex((stripIndex.value + 1) % recent.value.length)
  } else if (event.key === ' ') {
    // 空格：收回快速预览（Finder 式开关）
    event.preventDefault()
    closePreview()
  }
}

/** 识别文字面板开关：从标注 / 美化模式进入时先回到预览（编辑器卸载前会把标注写入草稿） */
function toggleOcr() {
  if (editorMode.value) editorMode.value = null
  showOcr.value = !showOcr.value
}

async function copyImage() {
  const target = selected.value
  if (!target || copyingImage.value) return
  const version = previewVersion
  window.clearTimeout(copyTimer)
  copyDone.value = false
  copyingImage.value = true
  try {
    await copyScreenshotFile(target.path)
    if (version !== previewVersion) return
    error.value = ''
    copyDone.value = true
    copyTimer = window.setTimeout(() => {
      copyDone.value = false
    }, 2200)
  } catch (err) {
    if (version === previewVersion)
      error.value = t('screenshot.copyImageFailed', { message: String(err) })
  } finally {
    copyingImage.value = false
  }
}

async function pinCurrent() {
  const target = selected.value
  if (!target) return
  try {
    await pinScreenshotFile(target.path)
  } catch (err) {
    error.value = t('screenshot.pin.failed', { message: String(err) })
  }
}

/** 截图问答：用户主动点击才附加这张图片，问答面板可预览，不自动发送 */
function askAbout(item: ScreenshotItem | null) {
  if (!item) {
    showNote(t('desktop.capture.ask.needImage'))
    return
  }
  try {
    openAsk({
      title: t('desktop.capture.ask.title'),
      text: '',
      imagePath: item.path,
    })
  } catch (err) {
    showNote(t('desktop.capture.ask.failed', { message: String(err) }))
  }
}

/** 底部快捷入口：识别文字 / 标注 / 图片美化（作用于最新一张图片） */
async function openLatest(target: 'ocr' | EditorMode) {
  const item = latestImage.value
  if (!item) {
    showNote(t('screenshot.recentEmpty'))
    return
  }
  selected.value = item
  await nextTick()
  editorMode.value = target === 'ocr' ? null : target
  showOcr.value = target === 'ocr'
}

const previewPixelLabel = computed(() =>
  previewPixels.value ? t('screenshot.pixelSize', previewPixels.value) : ''
)
const previewStyle = computed(() => {
  if (previewZoom.value === 'actual' && previewPixels.value) {
    return { width: `${previewPixels.value.w}px`, maxWidth: 'none' }
  }
  return undefined
})

watch(
  () => selected.value?.path,
  () => {
    previewVersion++
    window.clearTimeout(copyTimer)
    copyDone.value = false
    ocrDraft.value = null
    showOcr.value = false
    previewFailed.value = false
    previewZoom.value = 'fit'
    previewPixels.value = null
    panning.value = false
    editorMode.value = null
  }
)

function onPreviewLoad(event: Event) {
  const img = event.target as HTMLImageElement
  previewPixels.value = { w: img.naturalWidth, h: img.naturalHeight }
}

function onPanStart(event: PointerEvent) {
  if (previewZoom.value !== 'actual' || event.button !== 0) return
  const el = event.currentTarget as HTMLElement
  if (el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight) return
  panOrigin = { x: event.clientX, y: event.clientY, left: el.scrollLeft, top: el.scrollTop }
  panning.value = true
  el.setPointerCapture(event.pointerId)
  el.focus({ preventScroll: true })
  event.preventDefault()
}

function onPanMove(event: PointerEvent) {
  if (!panning.value) return
  const el = event.currentTarget as HTMLElement
  el.scrollLeft = panOrigin.left - (event.clientX - panOrigin.x)
  el.scrollTop = panOrigin.top - (event.clientY - panOrigin.y)
}

function onPanEnd(event: PointerEvent) {
  panning.value = false
  const el = event.currentTarget as HTMLElement
  if (el.hasPointerCapture(event.pointerId)) el.releasePointerCapture(event.pointerId)
}

function thumbSrc(path: string): string {
  const retry = imageRetries.value[path]
  return retry ? `${convertFileSrc(path)}?retry=${retry}` : convertFileSrc(path)
}

function onThumbError(path: string) {
  brokenImages.value.add(path)
}

function retryThumb(path: string) {
  imageRetries.value = { ...imageRetries.value, [path]: (imageRetries.value[path] || 0) + 1 }
  brokenImages.value.delete(path)
}

async function onStyledSaved() {
  selected.value = null
  await loadRecent()
}

const capturing = ref(false)
const importing = ref(false)
const loading = ref(false)
const error = ref('')
const pinKeys = ref(localStorage.getItem('jedi.pinKeys') === 'on')
const settingKeys = ref(false)
async function togglePinKeys() {
  settingKeys.value = true
  try {
    await setPinKeys(!pinKeys.value)
    pinKeys.value = !pinKeys.value
    localStorage.setItem('jedi.pinKeys', pinKeys.value ? 'on' : 'off')
  } catch (err) {
    error.value = String(err)
  } finally {
    settingKeys.value = false
  }
}

/** 后端警告码（拼接降级、录屏失败等）映射为可见提示 */
function showNoticeCodes(codes: unknown) {
  if (!Array.isArray(codes) || codes.length === 0) return
  const messages = codes
    .map(code => t(`screenshot.warnings.${String(code)}`))
    .filter(message => !message.startsWith('screenshot.warnings.'))
  if (messages.length > 0) error.value = messages.join(' ')
}

async function openCapturedOcr(event: Event) {
  const path = (event as CustomEvent<string>).detail
  if (!path) return
  await loadRecent()
  const item = recent.value.find(entry => entry.path === path)
  if (!item) return
  selected.value = item
  await nextTick()
  // 覆盖层来的「编辑」即标注：进入标注模式，而不是美化
  editorMode.value = event.type === 'jedi-screenshot-edit' ? 'annotate' : null
  showOcr.value = !editorMode.value
}

async function startCapture() {
  if (capturing.value) return
  capturing.value = true
  error.value = ''
  try {
    await screenshotBegin()
  } catch (err) {
    error.value = t('screenshot.captureFailed', { message: String(err) })
  } finally {
    capturing.value = false
  }
}

/** 录屏与长截图都要先经覆盖窗框选区域；这里触发框选并提示后续入口 */
async function startRecordFlow() {
  await startCapture()
  if (!error.value) showNote(t('desktop.capture.recordHint'))
}

async function startLongShot() {
  await startCapture()
  if (!error.value) showNote(t('desktop.capture.longShotHint'))
}

/** 导入本地图片到截图库 */
async function importImage() {
  if (importing.value) return
  importing.value = true
  error.value = ''
  try {
    const path = await importScreenshot()
    if (path) {
      await loadRecent()
      const item = recent.value.find(entry => entry.path === path)
      if (item) onScreenshotSaved(item.path)
    }
  } catch (err) {
    error.value = t('screenshot.importFailed', { message: String(err) })
  } finally {
    importing.value = false
  }
}

let refreshInFlight: Promise<void> | null = null
let refreshRequested = false

function loadRecent(): Promise<void> {
  if (disposed) return Promise.resolve()
  refreshRequested = true
  refreshInFlight ??= Promise.resolve().then(refreshRecent)
  return refreshInFlight
}

async function refreshRecent() {
  loading.value = true
  error.value = ''
  try {
    // 读取期间的保存和焦点事件合并为下一次读取，丢弃过期快照。
    while (refreshRequested && !disposed) {
      refreshRequested = false
      try {
        const items = await listScreenshots()
        if (!disposed && !refreshRequested) recent.value = items
      } catch (err) {
        if (!disposed && !refreshRequested) {
          error.value = t('screenshot.loadFailed', { message: String(err) })
        }
      }
    }
  } finally {
    refreshInFlight = null
    loading.value = false
  }
}

// ---- 删除 ----
const deleting = ref<ScreenshotItem | null>(null)
const deleteBusy = ref(false)

function askDelete(item: ScreenshotItem) {
  if (!item) return
  deleting.value = item
}

async function confirmDelete() {
  const target = deleting.value
  if (!target || deleteBusy.value) return
  deleteBusy.value = true
  try {
    if (target.name) {
      // 单条删除
      await deleteScreenshot(target.path)
      recent.value = recent.value.filter(i => i.path !== target.path)
      brokenImages.value.delete(target.path)
      selectedPaths.value = new Set([...selectedPaths.value].filter(p => p !== target.path))
      if (selected.value?.path === target.path) selected.value = null
    } else {
      // 批量删除
      const paths = [...selectedPaths.value]
      const failures: string[] = []
      for (const path of paths) {
        try {
          await deleteScreenshot(path)
          brokenImages.value.delete(path)
        } catch {
          failures.push(path)
        }
      }
      const removed = new Set(paths.filter(p => !failures.includes(p)))
      recent.value = recent.value.filter(i => !removed.has(i.path))
      selectedPaths.value = new Set(failures)
      if (selected.value && removed.has(selected.value.path)) selected.value = null
      if (!failures.length) selectMode.value = false
    }
    if (refreshInFlight) refreshRequested = true
    deleting.value = null
  } catch (err) {
    error.value = t('screenshot.deleteFailed', { message: String(err) })
    deleting.value = null
  } finally {
    deleteBusy.value = false
  }
}

/** 用系统默认播放器打开录屏 MP4 */
async function openVideo(path: string) {
  try {
    await openScreenshotFile(path)
  } catch (err) {
    error.value = t('screenshot.openFileFailed', { message: String(err) })
  }
}

function formatSize(bytes: number): string {
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`
}
function formatDate(ms: number): string {
  return new Intl.DateTimeFormat(locale.value, {
    month: 'short',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  }).format(ms)
}

let unlisten: UnlistenFn | undefined
let unlistenNotice: UnlistenFn | undefined
let disposed = false

/** 悬停中的卡片：空格快速预览的目标 */
const hoverPath = ref('')

function onGlobalKeyDown(event: KeyboardEvent) {
  if (pendingAsk.value) return
  // 预览打开时整块键盘归预览：批选删除键不能越过对话框去删图库里的所选
  if (selected.value) {
    onPreviewKeyDown(event)
    return
  }
  if (selectMode.value && (event.key === 'Delete' || event.key === 'Backspace')) {
    if (selectedPaths.value.size && !deleting.value) {
      event.preventDefault()
      deleteSelected()
    }
    return
  }
  // 快速预览：空格打开悬停项（Finder 式），再按一次收回
  if (event.key === ' ' && !selectMode.value) {
    const item = recent.value.find(entry => entry.path === hoverPath.value)
    if (item) {
      event.preventDefault()
      selectItem(item)
    }
  }
}

onMounted(async () => {
  window.addEventListener('focus', loadRecent)
  window.addEventListener('keydown', onGlobalKeyDown)
  window.addEventListener('jedi-screenshot-ocr', openCapturedOcr)
  window.addEventListener('jedi-screenshot-edit', openCapturedOcr)
  try {
    const stop = await listen<string>('screenshot-saved', event => {
      if (disposed) return
      onScreenshotSaved(event.payload)
      void loadRecent()
    })
    if (disposed) return stop()
    unlisten = stop
    const stopNotice = await listen<string[]>('screenshot-notice', event =>
      showNoticeCodes(event.payload)
    )
    if (disposed) stopNotice()
    else unlistenNotice = stopNotice
  } catch (err) {
    console.error('Screenshot listener failed:', err)
  }
  if (!disposed) await loadRecent()
})
onUnmounted(() => {
  disposed = true
  previewVersion++
  window.clearTimeout(copyTimer)
  unlisten?.()
  unlistenNotice?.()
  if (savedToastTimer) window.clearTimeout(savedToastTimer)
  if (noteTimer) window.clearTimeout(noteTimer)
  window.removeEventListener('focus', loadRecent)
  window.removeEventListener('keydown', onGlobalKeyDown)
  window.removeEventListener('jedi-screenshot-ocr', openCapturedOcr)
  window.removeEventListener('jedi-screenshot-edit', openCapturedOcr)
})
</script>

<style scoped>
/* ===== 设计令牌（Capture / Mark / Beauty / Ocr / Record / ShotAI 设计稿） ===== */
h1, h2, h3, p { margin: 0; }

.capture-page {
  position: relative;
  height: 100%;
  overflow: auto;
  color: var(--text);
  background: var(--bg);
}

/* 设计稿 .studio：居中列布局 */
.studio {
  width: 100%;
  max-width: 1170px;
  margin: 0 auto;
  padding: 10px var(--page-gutter) 96px;
  display: flex;
  flex-direction: column;
  gap: 18px;
  min-width: 0;
}

/* 设计稿的 row / between 布局原语 */
.row { display: flex; align-items: center; gap: 9px; flex-wrap: wrap; min-width: 0; }
.between { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; }

/* ---- 按钮：tint 悬停 / outline / primary / selected / ghost ---- */
.btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  height: 36px;
  padding: 0 14px;
  border: 0;
  border-radius: 10px;
  background: transparent;
  color: var(--text);
  font: 500 13px/1.4 var(--jedi-font-ui);
  cursor: pointer;
  white-space: nowrap;
  transition: background-color var(--motion-fast), color var(--motion-fast), box-shadow var(--motion-fast), filter var(--motion-fast);
}
.btn:hover:not(:disabled) { background: rgb(var(--accent-rgb) / 0.1); color: var(--accent); }
.btn:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
.btn:active:not(:disabled) { transform: scale(0.985); }
.btn:disabled { opacity: 0.45; cursor: default; }
.btn.outline { border: 1px solid var(--border); background: var(--bg); }
.btn.outline:hover:not(:disabled) { border-color: rgb(var(--accent-rgb) / 0.45); }
.btn.primary { background: var(--accent); color: var(--on-accent); font-weight: 600; }
.btn.primary:hover:not(:disabled) { background: var(--accent); color: var(--on-accent); filter: brightness(0.91); }
.btn.solid-danger { background: var(--danger); color: #fff; font-weight: 600; }
.btn.solid-danger:hover:not(:disabled) { background: var(--danger); color: #fff; filter: brightness(0.92); }
.btn.selected { color: var(--accent); background: rgb(var(--accent-rgb) / 0.1); font-weight: 600; }
.btn.selected:hover:not(:disabled) { color: var(--accent); background: rgb(var(--accent-rgb) / 0.16); }
.btn.ghost { color: var(--text-muted); }
.btn.danger { color: var(--danger); }
.btn.danger:hover:not(:disabled) { background: rgb(var(--danger-rgb) / 0.1); color: var(--danger); }
.btn.icon-only { width: 36px; padding: 0; }

.kbd-chip {
  padding: 2px 6px;
  border-radius: 5px;
  /* 压暗而非提亮：按键提示沿用按钮文字色，亮色下白字在提亮的小片上不足 4.5:1 */
  background: rgb(0 0 0 / 0.16);
  font: 700 11px var(--jedi-font-mono);
  letter-spacing: 0.04em;
}
.kbd-hint { font: 400 11px var(--jedi-font-mono); color: var(--text-muted); }

/* ---- 页头 ---- */
.capture-head { padding-top: 8px; }
.heading { min-width: 0; }
h1 { font-size: 27px; font-weight: 600; letter-spacing: -0.6px; line-height: 1.3; }
.heading small { display: block; margin-top: 6px; color: var(--text-muted); font-size: 13px; line-height: 1.6; }
.head-actions { flex-shrink: 0; }
.gallery-alert { margin: 0; }

/* ---- 工具条：页签 + 搜索 / 缩略图 / 批选 ---- */
.list-toolbar { gap: 12px; }
.tabs { border-bottom: 1px solid var(--border); gap: 20px; }
.tab {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 8px 2px;
  border: 0;
  border-bottom: 2px solid transparent;
  border-radius: 0;
  background: transparent;
  color: var(--text-muted);
  font: 500 13px var(--jedi-font-ui);
  cursor: pointer;
  transition: color var(--motion-fast), border-color var(--motion-fast);
  white-space: nowrap;
}
.tab:hover { color: var(--accent); background: transparent; }
.tab:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
.tab.selected { color: var(--accent); border-bottom-color: var(--accent); font-weight: 600; }
.tab-count { font: 400 10px var(--jedi-font-mono); opacity: 0.75; }
.toolbar-controls { margin-left: auto; }
.shot-search {
  width: 160px;
  min-width: 120px;
  height: 36px;
  padding: 0 12px;
  border: 1px solid var(--border);
  border-radius: 10px;
  background: var(--bg);
  color: var(--text);
  font-size: 12.5px;
}
.shot-search:focus { outline: 2px solid var(--accent); outline-offset: -1px; }
.density-control { display: inline-flex; align-items: center; gap: 7px; color: var(--text-muted); }
.density-control input { width: 92px; margin: 0; padding: 0; accent-color: var(--accent); cursor: pointer; }

/* ---- 批量选择条（设计稿 .quiet） ---- */
.quiet {
  background: var(--bg-elevated);
  border-radius: 13px;
  padding: 10px 16px;
}
.quiet-text { display: inline-flex; align-items: baseline; gap: 10px; font-size: 13px; font-weight: 600; }
.quiet-text small { color: var(--text-muted); font: 400 11px var(--jedi-font-mono); }

/* ---- 画廊（设计稿 .shotgrid） ---- */
.gallery { min-height: 200px; }
.shot-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(var(--thumbnail-size, 280px), 100%), 1fr));
  gap: 20px 16px;
}
.capture-card {
  position: relative;
  min-width: 0;
  display: flex;
  flex-direction: column;
  animation: photo-reveal var(--motion-enter) var(--ease-out) backwards;
}
.capture-card.selected .thumb-frame { outline: 3px solid var(--accent); outline-offset: 3px; }
.capture-open {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: 8px;
  min-width: 0;
  padding: 0;
  border: 0;
  background: transparent;
  color: inherit;
  text-align: left;
  cursor: pointer;
}
.capture-open:focus-visible { outline: 2px solid var(--accent); outline-offset: 3px; border-radius: 14px; }
.thumb-frame {
  position: relative;
  display: block;
  aspect-ratio: 1.79;
  border: 1px solid var(--border);
  border-radius: 12px;
  background: var(--bg-elevated);
  overflow: hidden;
  transition: outline-color var(--motion-fast), box-shadow var(--motion-fast);
}
.capture-open:hover .thumb-frame { outline: 2px solid var(--accent); outline-offset: 2px; }
.thumb-frame img { display: block; width: 100%; height: 100%; object-fit: cover; object-position: top; }
.capture-card.developing .thumb-frame img,
.capture-card.developing .thumb-video { animation: card-develop 420ms var(--ease-out) backwards; }
.capture-card.developing .thumb-frame::after {
  content: '';
  position: absolute;
  left: 0;
  right: 0;
  top: 0;
  height: 38px;
  background: linear-gradient(180deg, rgb(var(--accent-rgb) / 0.22), rgb(var(--accent-rgb) / 0));
  animation: card-sweep 320ms ease-out 120ms backwards;
  pointer-events: none;
  z-index: 2;
}
.thumb-video { position: absolute; inset: 0; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 10px; color: var(--accent); }
.thumb-video span { font: 600 11px/1.4 var(--jedi-font-mono); letter-spacing: 1px; text-transform: uppercase; color: var(--text-muted); }
.thumb-broken { position: absolute; inset: 0; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 8px; padding: 16px; text-align: center; color: var(--text-muted); }
.thumb-broken-text { font-size: 11.5px; line-height: 1.6; }
.thumb-retry { position: absolute; top: 8px; right: 8px; z-index: 3; cursor: pointer; padding: 5px 10px; border: 1px solid var(--border); border-radius: 7px; background: var(--bg); color: var(--text-muted); font-size: 11px; }
.thumb-retry:hover { border-color: var(--accent); color: var(--text); }
.thumb-retry:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }

/* 角标：设计稿的深色小签 */
.kind-badge {
  position: absolute;
  bottom: 9px;
  left: 9px;
  z-index: 2;
  padding: 3px 7px;
  border-radius: 6px;
  background: rgb(17 24 39 / 0.85);
  color: #fff;
  font-size: 11px;
  line-height: 1.4;
  pointer-events: none;
}
.fresh-banner {
  position: absolute;
  left: 0;
  top: 0;
  right: 0;
  z-index: 2;
  display: flex;
  align-items: center;
  gap: 5px;
  height: 20px;
  padding: 0 7px;
  background: var(--accent);
  color: #fff;
  font: 600 9.5px var(--jedi-font-ui);
  pointer-events: none;
}
.fresh-dot { width: 4px; height: 4px; border-radius: 999px; background: #fff; }

.card-info { gap: 8px; padding: 0 2px; }
.card-info b { overflow: hidden; min-width: 0; text-overflow: ellipsis; white-space: nowrap; font-size: 13.5px; font-weight: 600; }
.card-info small { flex: none; color: var(--text-muted); font-size: 11px; font-weight: 400; }

/* 删除 / 多选圆点 */
.card-delete {
  position: absolute;
  top: 8px;
  right: 8px;
  z-index: 3;
  display: grid;
  width: 24px;
  height: 24px;
  place-items: center;
  border: 1px solid rgb(var(--ink-rgb) / 0.12);
  border-radius: 7px;
  background: rgb(var(--bg-rgb) / 0.94);
  color: var(--danger);
  cursor: pointer;
  box-shadow: 0 2px 6px rgb(var(--ink-rgb) / 0.12);
  opacity: 0;
  transition: background var(--motion-fast), border-color var(--motion-fast), opacity var(--motion-fast);
}
.capture-card:hover .card-delete, .card-delete:focus-visible { opacity: 1; }
.card-delete:hover { background: rgb(var(--danger-rgb) / 0.1); border-color: rgb(var(--danger-rgb) / 0.5); }
.card-delete:focus-visible { outline: 2px solid var(--danger); outline-offset: 2px; }
.card-check {
  position: absolute;
  left: 8px;
  top: 8px;
  z-index: 3;
  display: grid;
  width: 20px;
  height: 20px;
  place-items: center;
  border: 1.5px solid rgb(var(--ink-rgb) / 0.3);
  border-radius: 999px;
  background: rgb(var(--bg-rgb) / 0.92);
  color: transparent;
  cursor: pointer;
  transition: background var(--motion-fast), border-color var(--motion-fast), color var(--motion-fast);
}
.card-check.checked { border-color: var(--accent); background: var(--accent); color: var(--on-accent); }
.card-check:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }

/* 空态与骨架 */
.empty-state { min-height: 400px; display: flex; flex-direction: column; align-items: center; justify-content: center; text-align: center; }
.empty-frames { display: flex; align-items: center; height: 120px; margin-bottom: 30px; }
.empty-frames span { display: grid; width: 94px; height: 110px; place-items: center; border: 1px solid var(--border-strong); border-radius: 14px; background: var(--bg-elevated); color: var(--accent); box-shadow: var(--shadow-md); }
.empty-frames span:first-child { transform: rotate(-10deg) translateX(18px); background: var(--bg); }
.empty-frames span:last-child { transform: rotate(10deg) translateX(-18px); background: var(--bg); }
.empty-frames span:nth-child(2) { z-index: 1; background: var(--surface-raised); }
.empty-state h3 { font-size: 17px; font-weight: 650; }
.empty-state p { max-width: 400px; margin-top: 8px; color: var(--text-muted); font-size: 12px; line-height: 1.7; }
.empty-state .btn { margin-top: 22px; }
.gallery-skeleton { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(var(--thumbnail-size, 280px), 100%), 1fr)); gap: 20px 16px; }
.skeleton-frame { aspect-ratio: 1.79; border: 1px solid var(--border); border-radius: 12px; background: linear-gradient(105deg, var(--bg-elevated) 25%, rgb(var(--ink-rgb) / 0.05) 40%, var(--bg-elevated) 58%); background-size: 220% 100%; animation: gallery-pulse 1.6s ease-in-out infinite; }

/* ---- 底部快捷入口（设计稿 .keyline） ---- */
.keyline { border-top: 1px solid var(--border); padding-top: 14px; }

/* ---- feedback 浮条（设计稿 .feedback） ---- */
.feedback {
  position: fixed;
  left: 50%;
  bottom: 24px;
  transform: translateX(-50%);
  z-index: 31;
  display: flex;
  align-items: center;
  gap: 10px;
  max-width: min(94vw, 560px);
  padding: 4px 8px 4px 18px;
  border-radius: 14px;
  background: rgb(var(--ink-rgb) / 0.96);
  color: var(--bg);
  box-shadow: 0 5px 22px rgb(var(--ink-rgb) / 0.33);
}
.feedback-text { font-size: 12px; line-height: 1.6; }
.feedback-dismiss {
  display: grid;
  place-items: center;
  width: 28px;
  height: 28px;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: inherit;
  opacity: 0.72;
  cursor: pointer;
}
.saved-feedback { bottom: 74px; }
.feedback-dismiss:hover { background: rgb(255 255 255 / 0.12); opacity: 1; }
.feedback-dismiss:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
.feedback-action {
  flex: none;
  padding: 4px 8px;
  border: 0;
  border-radius: 7px;
  background: transparent;
  color: #9cc2ff;
  font: 600 11.5px var(--jedi-font-ui);
  cursor: pointer;
}
.feedback-action:hover { background: rgb(255 255 255 / 0.08); }
.feedback-action:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
.st-check {
  display: grid;
  place-items: center;
  width: 15px;
  height: 15px;
  border-radius: 999px;
  background: var(--accent);
  color: #fff;
  flex: none;
}

/* ===== 快速预览（Mark / Beauty / Ocr / ShotAI 宿主） ===== */
.quicklook {
  display: grid;
  grid-template-rows: auto minmax(0, 1fr);
  width: min(1440px, 96vw);
  height: min(900px, 94vh);
  overflow: hidden;
  border: 1px solid var(--border);
  border-radius: 14px;
  background: var(--bg);
  color: var(--text);
  box-shadow: var(--shadow-dialog, 0 30px 90px rgb(var(--ink-rgb) / 0.42));
}
.ql-topbar {
  flex-wrap: wrap;
  gap: 10px;
  min-height: 56px;
  padding: 10px 16px;
  border-bottom: 1px solid var(--border);
  background: var(--bg);
  flex: none;
}
.ql-divider { width: 1px; height: 24px; background: var(--border); flex: none; }
.ql-title { display: flex; flex-direction: column; gap: 2px; min-width: 0; flex: 1; }
.ql-title strong { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 13px; font-weight: 600; }
.ql-title small { color: var(--text-muted); font-size: 11px; }
.ql-actions { gap: 6px; flex: none; }
/* 查看模式切换：预览 / 标注 / 美化（标注与美化之间切换不丢标注） */
.mode-switch { display: inline-flex; gap: 2px; padding: 2px; border: 1px solid var(--border); border-radius: 10px; background: var(--bg-elevated); }
.mode-btn { height: 30px; padding: 0 10px; font-size: 12px; }

.ql-body { display: flex; min-height: 0; min-width: 0; }
.ql-editor { flex: 1; min-width: 0; }

/* 日期时间轴 */
.ql-rail {
  width: 56px;
  flex: none;
  border-right: 1px solid var(--border);
  background: var(--bg-elevated);
  display: flex;
  flex-direction: column;
  align-items: stretch;
  padding: 14px 0;
  overflow-y: auto;
  overflow-x: hidden;
}
.rail-year { align-self: center; margin-bottom: 8px; font: 400 10px var(--jedi-font-mono); color: var(--text-muted); }
.rail-day {
  width: 100%;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 3px;
  padding: 4px 0;
  border: 0;
  border-left: 2px solid transparent;
  background: transparent;
  cursor: pointer;
}
.rail-day:hover { background: rgb(var(--ink-rgb) / 0.04); }
.rail-day.active { background: rgb(var(--accent-rgb) / 0.1); border-left-color: var(--accent); }
.rail-label { font: 400 10px var(--jedi-font-mono); color: var(--text-muted); }
.rail-day.active .rail-label { color: var(--accent); font-weight: 700; }
.rail-dot { width: 4px; height: 4px; border-radius: 999px; background: var(--border-strong); }
.rail-day.active .rail-dot { background: var(--accent); }

/* 画面与胶片条（设计稿 .stage：soft 底 + 圆角舞台） */
.ql-stage { flex: 1; min-width: 0; display: flex; flex-direction: column; background: var(--bg-elevated); }
.stage-canvas {
  flex: 1;
  min-height: 0;
  display: grid;
  place-items: center;
  padding: 26px 30px;
  overflow: auto;
}
.stage-canvas.is-actual { display: block; cursor: grab; user-select: none; touch-action: none; }
.stage-canvas.is-actual .stage-card { display: inline-block; }
.stage-canvas.is-actual.is-panning { cursor: grabbing; }
.stage-card {
  width: fit-content;
  max-width: 100%;
  padding: 0;
  border-radius: 12px;
  background: var(--surface-raised);
  box-shadow: 0 18px 44px rgb(var(--ink-rgb) / 0.16);
  overflow: hidden;
  line-height: 0;
}
.stage-card img { max-width: 100%; max-height: 58vh; object-fit: contain; line-height: initial; }
.stage-canvas.is-actual .stage-card img { max-width: none; max-height: none; }
.stage-video { display: grid; place-items: center; width: 100%; }
.preview-video { max-width: 100%; max-height: 56vh; border-radius: 10px; background: #000; box-shadow: 0 24px 64px rgb(var(--ink-rgb) / 0.24), 0 0 0 1px rgb(var(--ink-rgb) / 0.1); }

.ql-strip {
  flex: none;
  height: 86px;
  border-top: 1px solid var(--border);
  background: var(--bg);
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 0 18px;
}
.strip-keys { font: 400 9.5px var(--jedi-font-mono); color: var(--text-muted); white-space: nowrap; }
.zoom-toggle { display: flex; gap: 4px; flex: none; }
.zoom-chip {
  height: 26px;
  padding: 0 9px;
  border: 1px solid var(--border);
  border-radius: 8px;
  background: var(--bg);
  color: var(--text-muted);
  font: 500 10.5px var(--jedi-font-ui);
  cursor: pointer;
  white-space: nowrap;
}
.zoom-chip:hover:not(:disabled) { color: var(--accent); }
.zoom-chip.active { border-color: rgb(var(--accent-rgb) / 0.5); background: rgb(var(--accent-rgb) / 0.1); color: var(--accent); }
.zoom-chip:disabled { opacity: 0.5; cursor: default; }
.zoom-chip:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
.strip-thumbs { flex: 1; display: flex; align-items: center; gap: 8px; min-width: 0; overflow-x: auto; padding: 4px 0; }
.strip-thumb {
  position: relative;
  width: 104px;
  height: 58px;
  flex: none;
  border: 1px solid var(--border);
  border-radius: 8px;
  background: var(--bg-elevated);
  overflow: hidden;
  cursor: pointer;
  padding: 0;
}
.strip-thumb img { width: 100%; height: 100%; object-fit: cover; display: block; }
.strip-thumb:hover { border-color: var(--border-strong); }
.strip-thumb.current { border-color: var(--accent); box-shadow: 0 0 0 2px rgb(var(--accent-rgb) / 0.18); }
.strip-thumb:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
.strip-underline { position: absolute; left: 0; right: 0; bottom: 0; height: 2px; background: var(--accent); }
.strip-count { font: 400 9.5px var(--jedi-font-mono); color: var(--text-muted); white-space: nowrap; }

/* 删除确认 */
.delete-panel {
  padding: 22px 22px 18px;
  border: 1px solid var(--border-strong);
  border-radius: 14px;
  background: var(--surface-raised);
  color: var(--text);
  box-shadow: var(--shadow-dialog, 0 24px 60px rgb(var(--ink-rgb) / 0.32));
}
.delete-title { margin: 0 0 8px; font-size: 15px; font-weight: 650; letter-spacing: -0.2px; }
.delete-text { margin: 0 0 18px; color: var(--text-muted); font-size: 12px; line-height: 1.6; }
.delete-actions { display: flex; justify-content: flex-end; gap: 8px; }

/* 过渡 */
.bar-rise-enter-active, .bar-rise-leave-active { transition: opacity var(--motion-normal), transform var(--motion-enter) var(--ease-out); }
.bar-rise-enter-from, .bar-rise-leave-to { opacity: 0; transform: translateX(-50%) translateY(14px); }

@keyframes photo-reveal { from { opacity: 0; transform: translateY(10px) scale(0.985); } to { opacity: 1; transform: none; } }
@keyframes card-develop { from { filter: blur(1.2px); opacity: 0.86; transform: scale(0.985); } to { filter: none; opacity: 1; transform: none; } }
@keyframes card-sweep { from { transform: translateY(-38px); } to { transform: translateY(0); } }
@keyframes gallery-pulse { from { background-position: 100% 0; } to { background-position: -120% 0; } }

@media (max-width: 1040px) {
  .toolbar-controls { margin-left: 0; }
}
@media (max-width: 720px) {
  .studio { padding: 6px 16px 84px; gap: 14px; }
  h1 { font-size: 23px; }
  .capture-head, .list-toolbar { flex-direction: column; align-items: stretch; }
  .head-actions .btn, .toolbar-controls .btn { flex: 1 1 auto; }
  .tabs { gap: 14px; overflow-x: auto; }
  .shot-grid, .gallery-skeleton { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .card-info b { font-size: 12px; }
}
@media (max-width: 560px) {
  .shot-grid, .gallery-skeleton { grid-template-columns: 1fr; }
}
@media (max-width: 880px) {
  .quicklook { width: 98vw; height: 96vh; }
  .ql-topbar { flex-wrap: wrap; height: auto; min-height: 56px; padding: 8px 12px; }
  .ql-actions { width: 100%; justify-content: flex-end; }
  .ql-rail { display: none; }
  .ql-stage.has-ocr { flex-direction: column; overflow: auto; }
  .ql-strip { height: 70px; }
  .strip-thumb { width: 84px; height: 46px; }
}
@media (prefers-reduced-motion: reduce) {
  .capture-card, .skeleton-frame { animation: none; }
  .capture-card.developing .thumb-frame img { animation: none; }
  .capture-card.developing .thumb-frame::after { display: none; }
  .btn:active:not(:disabled) { transform: none; }
}
</style>
