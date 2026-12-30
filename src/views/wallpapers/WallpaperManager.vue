<template>
  <div class="wallpaper-manager scifi-page">
    <!-- ============ 图库（Walls.dc.html） ============ -->
    <div v-if="activeView === 'gallery'" ref="gallery" class="studio console-scroll">
      <div class="page-head">
        <div class="page-title">
          <h1>{{ t('desktop.wall.title') }}</h1>
          <small>{{ t('desktop.wall.subtitle') }}</small>
        </div>
        <div class="head-actions">
          <button
            class="btn outline"
            :disabled="checkingCurrent"
            :aria-label="t('desktop.wall.openFolder')"
            @click="openWallpaperFolder"
          >
            <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M2 6V20H22V7H11L9 4H2Z" /></svg>
            <span>{{ t('desktop.wall.openFolder') }}</span>
          </button>
          <button
            class="btn outline"
            :disabled="loading"
            :aria-label="t('desktop.wall.refresh')"
            @click="loadWallpapers"
          >
            <svg aria-hidden="true" class="spin-on-loading" :class="{ spinning: loading }" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M20 11A8 8 0 1 0 19 16M20 4V11H13" /></svg>
            <span>{{ t('desktop.wall.refresh') }}</span>
          </button>
        </div>
      </div>

      <!-- 当前桌面横幅 -->
      <section class="hero-stage">
        <div class="hero-info">
          <span class="hero-label">{{ t('desktop.wall.heroLabel') }}</span>
          <h2 v-if="heroWallpaper" class="hero-title">{{ heroWallpaper.title }}</h2>
          <h2 v-else class="hero-title hero-unknown">
            {{ heroState === 'unmatched' ? t('desktop.wall.heroUnmatched') : t('desktop.wall.heroUnknown') }}
          </h2>
          <small v-if="heroWallpaper" class="hero-meta">{{ currentModeLabel }} · {{ heroWallpaper.category }}</small>
          <div class="hero-actions">
            <button
              class="btn hero-btn"
              :disabled="checkingCurrent"
              :aria-label="heroWallpaper ? t('desktop.wall.heroView') : t('desktop.wall.heroDetect')"
              @click="viewCurrentWallpaper"
            >
              <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M3 4H21V20H3ZM3 17L9 11 15 17 18 14 21 17M16 9H17" /></svg>
              <span>{{ heroWallpaper ? t('desktop.wall.heroView') : t('desktop.wall.heroDetect') }}</span>
            </button>
          </div>
        </div>
        <img
          v-if="heroWallpaper && imageStatus[heroWallpaper.id] !== 'error'"
          :key="`hero:${heroWallpaper.id}:${imageRetries[heroWallpaper.id] || 0}`"
          :src="heroWallpaper.url"
          :alt="heroWallpaper.title"
          class="hero-img"
          @load="markImage(heroWallpaper.id, 'loaded')"
          @error="markImage(heroWallpaper.id, 'error')"
        />
      </section>

      <!-- 分类页签 + 搜索 -->
      <div class="filter-row">
        <div class="tabs">
          <button
            v-for="cat in categoryTabs"
            :key="cat"
            type="button"
            class="tab"
            :class="{ selected: selectedCategory === cat }"
            @click="selectedCategory = cat"
          >
            {{ cat === ALL_CATEGORY ? t('desktop.wall.tabAll') : cat }}
          </button>
        </div>
        <span class="filter-count">{{ t('desktop.wall.totalCount', { n: filteredWallpapers.length }) }}</span>
        <input
          v-model="searchQuery"
          type="text"
          class="search-input"
          :placeholder="t('desktop.wall.searchPlaceholder')"
          :aria-label="t('desktop.wall.searchPlaceholder')"
        />
      </div>

      <!-- 壁纸网格 -->
      <div v-if="loading && !wallpapers.length" class="gallery-grid">
        <div v-for="i in 8" :key="i" class="skeleton-thumb">
          <div class="skeleton-frame"></div>
          <div class="skeleton-line skeleton-line--title"></div>
          <div class="skeleton-line skeleton-line--meta"></div>
        </div>
      </div>

      <div v-else-if="filteredWallpapers.length" class="gallery-grid">
        <div
          v-for="wp in filteredWallpapers"
          :key="wp.id"
          class="thumb"
          :data-wallpaper-id="wp.id"
          role="button"
          :aria-label="wp.title"
          tabindex="0"
          @click="openDetail(wp)"
          @keydown.enter.self.prevent="openDetail(wp)"
          @keydown.space.self.prevent="openDetail(wp)"
        >
          <span class="thumb-frame">
            <span v-if="imageStatus[wp.id] !== 'loaded'" class="thumb-placeholder"></span>
            <img
              v-if="imageStatus[wp.id] !== 'error'"
              :key="`${wp.id}:${imageRetries[wp.id] || 0}`"
              :src="wp.url"
              :alt="wp.title"
              class="thumb-img"
              @load="markImage(wp.id, 'loaded')"
              @error="markImage(wp.id, 'error')"
            />
            <span v-else class="image-error">
              <span class="image-error-text">{{ t('desktop.wall.imageFailed') }}</span>
              <button
                type="button"
                class="image-retry-btn"
                @click.stop="retryImage(wp.id)"
              >
                {{ t('desktop.wall.retryImage') }}
              </button>
            </span>
          </span>
          <span class="thumb-caption">
            <b>{{ wp.title }}</b>
            <span v-if="wp.id === currentWallpaperId" class="thumb-current">{{ t('desktop.wall.thumbCurrent') }}</span>
            <span v-else class="thumb-category">{{ wp.category }}</span>
          </span>
        </div>
      </div>

      <div v-else class="empty-state">
        <div class="empty-icon" aria-hidden="true">◇</div>
        <p class="empty-title">{{ t('desktop.wall.emptyTitle') }}</p>
        <p class="empty-hint">{{ t('desktop.wall.emptyHint') }}</p>
        <button class="btn outline" :disabled="loading" @click="loadWallpapers">
          <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M20 11A8 8 0 1 0 19 16M20 4V11H13" /></svg>
          <span>{{ loading ? t('desktop.wall.loading') : t('desktop.wall.refresh') }}</span>
        </button>
      </div>
    </div>

    <!-- ============ 详情预览（Wall.dc.html） ============ -->
    <div v-else-if="currentPreview" class="studio console-scroll">
      <div class="page-head">
        <div class="page-title">
          <h1>{{ currentPreview.title }}</h1>
          <small>{{ currentPreview.category }} · {{ t('desktop.wall.detailNamespace') }}</small>
        </div>
        <button ref="detailBack" class="btn outline" :aria-label="t('desktop.wall.detailBack')" @click="closeDetail">
          <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M10 5L3 12 10 19M3 12H21" /></svg>
          <span>{{ t('desktop.wall.detailBack') }}</span>
        </button>
      </div>

      <!-- 六种布局的全宽预览舞台；点击查看大图 -->
      <div
        ref="stage"
        class="wall-stage"
        role="button"
        :aria-label="t('desktop.wall.zoomIn')"
        tabindex="0"
        @click="openViewer"
        @keydown.enter.self.prevent="openViewer"
        @keydown.space.self.prevent="openViewer"
      >
        <span
          v-if="stageStatus !== 'loaded'"
          class="stage-placeholder"
          :class="{ 'is-error': stageStatus === 'error' }"
        ></span>
        <span
          v-if="stageStatus !== 'error'"
          :key="stageGeneration"
          v-show="stageStatus === 'loaded'"
          class="stage-grid"
          :style="stageGridStyle"
        >
          <img
            v-for="i in stageLayout.tiles"
            :key="i"
            :src="currentPreview.url"
            :alt="currentPreview.title"
            class="stage-img"
            :data-generation="stageGeneration"
            @load="finishStage($event, 'loaded')"
            @error="finishStage($event, 'error')"
            :style="stageLayout.imageStyle"
          />
        </span>
        <span v-if="stageStatus === 'error'" class="image-error stage-error">
          <span class="image-error-text">{{ t('desktop.wall.imageFailed') }}</span>
          <button type="button" class="image-retry-btn" @click.stop="retryStage">
            {{ t('desktop.wall.retryImage') }}
          </button>
        </span>
      </div>

      <!-- 前后切换 -->
      <div class="stage-nav">
        <button class="btn outline" :disabled="detailList.length < 2" @click="stepPreview(-1)">
          <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M10 5L3 12 10 19M3 12H21" /></svg>
          <span>{{ t('desktop.wall.prevImage') }}</span>
        </button>
        <span class="stage-pos">{{ t('desktop.wall.position', { pos: detailPosition, total: detailList.length }) }}</span>
        <button class="btn outline" :disabled="detailList.length < 2" @click="stepPreview(1)">
          <span>{{ t('desktop.wall.nextImage') }}</span>
          <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M9 5L16 12 9 19" /></svg>
        </button>
      </div>

      <!-- 桌面显示方式 + 设为桌面 -->
      <div class="apply-row">
        <div class="apply-info">
          <h2>{{ t('desktop.wall.displayTitle') }}</h2>
          <small>{{ currentModeHint }}</small>
        </div>
        <label class="layout-select">
          <span class="select-label">{{ t('desktop.wall.layoutLabel') }}</span>
          <select v-model="selectedMode" :aria-label="t('desktop.wall.layoutLabel')">
            <option v-for="mode in modeOptions" :key="mode.value" :value="mode.value">{{ mode.label }}</option>
          </select>
        </label>
        <button
          v-if="isCurrentPreview"
          class="btn outline"
          :aria-label="t('desktop.wall.openLocation')"
          @click="openWallpaperFolder"
        >
          <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M2 6V20H22V7H11L9 4H2Z" /></svg>
          <span>{{ t('desktop.wall.openLocation') }}</span>
        </button>
        <button
          class="btn primary"
          :disabled="settingId !== null || stageStatus !== 'loaded'"
          @click="setWallpaper(currentPreview)"
        >
          <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M4 12L10 18 20 6" /></svg>
          <span>{{ isApplied ? t('desktop.wall.appliedLabel') : t('desktop.wall.setDesktop') }}</span>
        </button>
      </div>

      <!-- 简介 / 标签 / Markdown 内容 -->
      <div v-if="currentPreview.description || currentPreview.tags.length || currentPreview.content" class="detail-content">
        <div v-if="currentPreview.description" class="detail-desc">
          <span class="desc-prefix" aria-hidden="true">›</span>
          <p class="desc-text">{{ currentPreview.description }}</p>
        </div>
        <div v-if="currentPreview.tags.length" class="detail-tags">
          <span v-for="tag in currentPreview.tags" :key="tag" class="tag-chip">#{{ tag }}</span>
        </div>
        <!-- 内容经 markdown-it 渲染，与 AiChat 页同一安全处理 -->
        <div v-if="currentPreview.content" class="markdown-body" v-html="renderMarkdown(currentPreview.content)"></div>
      </div>
    </div>

    <!-- 全屏查看大图 -->
    <dialog v-if="viewerOpen" ref="viewer" class="image-viewer" :aria-label="t('desktop.wall.detailAlt')" @cancel.prevent="closeViewer" @click.self="closeViewer" @wheel.prevent>
      <button
        autofocus
        type="button"
        class="viewer-close"
        :aria-label="t('desktop.wall.close')"
        @click="closeViewer"
        @keydown.tab.prevent
      >
        <svg aria-hidden="true" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M5 5L19 19M5 19L19 5" /></svg>
      </button>
      <img v-if="currentPreview" :src="currentPreview.url" :alt="currentPreview.title" class="viewer-image" />
    </dialog>

    <!-- 底部反馈胶囊 -->
    <div v-if="feedback.show" class="feedback" role="status">
      <span class="feedback-icon" :class="`feedback-icon--${feedback.color}`" aria-hidden="true">{{ feedbackIcon }}</span>
      <span class="feedback-text">{{ feedback.text }}</span>
      <button type="button" class="feedback-close" :aria-label="t('desktop.wall.dismiss')" @click="dismissFeedback">
        <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M5 5L19 19M5 19L19 5" /></svg>
      </button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import MarkdownIt from 'markdown-it'
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  getCurrentWallpaper,
  getWallpapers,
  setDesktopWallpaper,
  showInFolder,
  syncWallpapers,
  type WallpaperItem,
  WallpaperMode,
} from '@/api/wallpaper'

const ALL_CATEGORY = 'All'

const md = new MarkdownIt({
  html: true,
  linkify: true,
  typographer: true,
})

function renderMarkdown(content: string) {
  if (!content) return ''
  let processedContent = content.trim()
  const mdImageRegex = /^!\[.*?\]\(.*?\)/
  if (mdImageRegex.test(processedContent)) {
    processedContent = processedContent.replace(mdImageRegex, '').trim()
  }
  return md.render(processedContent)
}

const { t } = useI18n()

const loading = ref(false)
const settingId = ref<string | null>(null)
const wallpapers = ref<WallpaperItem[]>([])
const selectedCategory = ref<string>(ALL_CATEGORY)
const searchQuery = ref('')
const activeView = ref<'gallery' | 'detail'>('gallery')
const currentPreview = ref<WallpaperItem | null>(null)
const selectedMode = ref<WallpaperMode>(WallpaperMode.Crop)
const applied = ref<{ id: string; mode: WallpaperMode } | null>(null)
const checkingCurrent = ref(false)
const currentSystemWallpaperPath = ref<string | null>(null)
const currentWallpaperId = ref<string | null>(null)

// 图片按 id 记录加载状态，失败后可通过重试计数强制重挂载 <img>
type ImageStatus = 'loading' | 'loaded' | 'error'
const imageStatus = ref<Record<string, ImageStatus>>({})
const imageRetries = ref<Record<string, number>>({})
const stageStatus = ref<ImageStatus>('loading')
const stageGeneration = ref(0)
function finishStage(event: Event, status: ImageStatus) {
  const image = event.currentTarget as HTMLImageElement
  if (image.dataset.generation === String(stageGeneration.value)) stageStatus.value = status
}

const viewerOpen = ref(false)
const viewer = ref<HTMLDialogElement | null>(null)
const gallery = ref<HTMLElement | null>(null)
const detailBack = ref<HTMLButtonElement | null>(null)
const stage = ref<HTMLElement | null>(null)
let galleryOffset = 0

const feedback = ref({ show: false, text: '', color: 'success' })
let feedbackTimer: ReturnType<typeof setTimeout> | null = null

let unlistenBatch: UnlistenFn | null = null
let disposed = false
let previewTrigger = '.hero-btn'

// ---------- 模式与舞台 ----------
const modeOptions = computed(() => [
  {
    value: WallpaperMode.Crop,
    label: t('desktop.wall.modeFill'),
    hint: t('desktop.wall.hintFill'),
  },
  { value: WallpaperMode.Fit, label: t('desktop.wall.modeFit'), hint: t('desktop.wall.hintFit') },
  {
    value: WallpaperMode.Center,
    label: t('desktop.wall.modeCenter'),
    hint: t('desktop.wall.hintCenter'),
  },
  {
    value: WallpaperMode.Span,
    label: t('desktop.wall.modeSpan'),
    hint: t('desktop.wall.hintSpan'),
  },
  {
    value: WallpaperMode.Stretch,
    label: t('desktop.wall.modeStretch'),
    hint: t('desktop.wall.hintStretch'),
  },
  {
    value: WallpaperMode.Tile,
    label: t('desktop.wall.modeTile'),
    hint: t('desktop.wall.hintTile'),
  },
])

const currentModeLabel = computed(
  () => modeOptions.value.find(m => m.value === selectedMode.value)?.label ?? ''
)
const currentModeHint = computed(
  () => modeOptions.value.find(m => m.value === selectedMode.value)?.hint ?? ''
)

interface StageLayout {
  tiles: number
  imageStyle: { width: string; height: string; objectFit: 'cover' | 'contain' | 'fill' }
}

// 与设计稿一致的六种布局模拟：填充/适应/居中/跨屏/拉伸/平铺
const stageLayout = computed<StageLayout>(() => {
  switch (selectedMode.value) {
    case WallpaperMode.Center:
      return { tiles: 1, imageStyle: { width: '75%', height: '100%', objectFit: 'contain' } }
    case WallpaperMode.Fit:
      return { tiles: 1, imageStyle: { width: '100%', height: '100%', objectFit: 'contain' } }
    case WallpaperMode.Span:
      return { tiles: 1, imageStyle: { width: '125%', height: '100%', objectFit: 'cover' } }
    case WallpaperMode.Stretch:
      return { tiles: 1, imageStyle: { width: '100%', height: '100%', objectFit: 'fill' } }
    case WallpaperMode.Tile:
      return { tiles: 9, imageStyle: { width: '100%', height: '100%', objectFit: 'cover' } }
    case WallpaperMode.Crop:
    default:
      return { tiles: 1, imageStyle: { width: '100%', height: '100%', objectFit: 'cover' } }
  }
})

const stageGridStyle = computed(() =>
  selectedMode.value === WallpaperMode.Tile
    ? {
        gridTemplateColumns: 'repeat(3, minmax(0, 1fr))',
        gridTemplateRows: 'repeat(3, minmax(0, 1fr))',
      }
    : { gridTemplateColumns: 'minmax(0, 1fr)', gridTemplateRows: 'minmax(0, 1fr)' }
)

// ---------- 列表与筛选 ----------
const categories = computed(() => {
  const cats = new Set(wallpapers.value.map(w => w.category))
  return Array.from(cats)
})

const categoryTabs = computed(() => [ALL_CATEGORY, ...categories.value])

const filteredWallpapers = computed(() => {
  let result = wallpapers.value

  if (selectedCategory.value !== ALL_CATEGORY) {
    result = result.filter(w => w.category === selectedCategory.value)
  }

  const query = searchQuery.value.trim().toLowerCase()
  if (query) {
    result = result.filter(
      w =>
        w.title.toLowerCase().includes(query) ||
        w.description.toLowerCase().includes(query) ||
        w.tags.some(tag => tag.toLowerCase().includes(query))
    )
  }

  return result
})

// ---------- 当前桌面壁纸 ----------
const heroWallpaper = computed(
  () => wallpapers.value.find(w => w.id === currentWallpaperId.value) ?? null
)

const heroState = computed<'ready' | 'unmatched' | 'unknown'>(() => {
  if (heroWallpaper.value) return 'ready'
  return currentSystemWallpaperPath.value ? 'unmatched' : 'unknown'
})

function rematchCurrent() {
  const path = currentSystemWallpaperPath.value
  const filename = path?.split(/[\\/]/).pop()
  const matched = filename
    ? wallpapers.value.find(w => w.url.split(/[?#]/)[0]?.split('/').pop() === filename)
    : null
  currentWallpaperId.value = matched?.id ?? null
}

async function refreshCurrentWallpaper(explicit = false) {
  checkingCurrent.value = true
  try {
    const path = await getCurrentWallpaper()
    currentSystemWallpaperPath.value = path
    rematchCurrent()
    if (!explicit) return
    if (!path) {
      showFeedback(t('desktop.wall.getCurrentError'), 'warning')
      return
    }
    const matched = heroWallpaper.value
    if (matched) {
      showFeedback(`${t('desktop.wall.currentWallpaper')}: ${matched.title}`, 'success')
      openDetail(matched)
    } else {
      showFeedback(`${t('desktop.wall.currentWallpaper')}: ${path}`, 'info')
    }
  } finally {
    checkingCurrent.value = false
  }
}

function viewCurrentWallpaper() {
  const matched = heroWallpaper.value
  if (matched) {
    openDetail(matched)
    return
  }
  refreshCurrentWallpaper(true)
}

// ---------- 数据加载 ----------
async function loadWallpapers() {
  if (loading.value || disposed) return
  loading.value = true
  try {
    const cachedData = await getWallpapers()
    if (disposed) return
    // 读取缓存期间可能已收到其他窗口发起的同步批次。
    const known = new Set(wallpapers.value.map(item => item.id))
    mergeWallpapers(cachedData.filter(item => !known.has(item.id)))
    await syncWallpapers()
    if (!disposed && !unlistenBatch) {
      const latest = await getWallpapers()
      if (!disposed) mergeWallpapers(latest)
    }
  } catch (error) {
    console.error(error)
    showFeedback(t('desktop.wall.loadError'), 'error')
  } finally {
    loading.value = false
  }
}

// ---------- 设为桌面 ----------
const isApplied = computed(
  () => applied.value?.id === currentPreview.value?.id && applied.value?.mode === selectedMode.value
)

const isCurrentPreview = computed(
  () => !!currentPreview.value && currentPreview.value.id === currentWallpaperId.value
)

async function setWallpaper(wp: WallpaperItem) {
  if (settingId.value !== null) return
  const mode = selectedMode.value
  settingId.value = wp.id
  try {
    await setDesktopWallpaper(wp.url, mode)
    applied.value = { id: wp.id, mode }
    currentWallpaperId.value = wp.id
    showFeedback(t('desktop.wall.setSuccess'), 'success')
    // 静默刷新真实落盘路径，供“打开文件位置”使用
    currentSystemWallpaperPath.value = (await getCurrentWallpaper().catch(() => null)) ?? ''
  } catch (error) {
    console.error(error)
    showFeedback(t('desktop.wall.setError'), 'error')
  } finally {
    settingId.value = null
  }
}

async function openWallpaperFolder() {
  if (!currentSystemWallpaperPath.value) {
    await refreshCurrentWallpaper(false)
  }
  if (!currentSystemWallpaperPath.value) {
    showFeedback(t('desktop.wall.getCurrentError'), 'warning')
    return
  }
  try {
    await showInFolder(currentSystemWallpaperPath.value)
  } catch (error) {
    console.error(error)
    showFeedback(t('desktop.wall.openFolderError'), 'error')
  }
}

// ---------- 详情预览 ----------
const detailList = computed<WallpaperItem[]>(() => {
  const list = filteredWallpapers.value
  if (currentPreview.value && list.some(w => w.id === currentPreview.value?.id)) return list
  return wallpapers.value
})

const detailPosition = computed(() => {
  const index = detailList.value.findIndex(w => w.id === currentPreview.value?.id)
  return index + 1
})

function openDetail(wp: WallpaperItem) {
  const entering = activeView.value === 'gallery'
  if (entering) {
    galleryOffset = gallery.value?.scrollTop ?? 0
    previewTrigger = document.activeElement?.matches('.hero-btn')
      ? '.hero-btn'
      : `[data-wallpaper-id="${CSS.escape(wp.id)}"]`
  }
  currentPreview.value = wp
  activeView.value = 'detail'
  if (entering) nextTick(() => detailBack.value?.focus({ preventScroll: true }))
  stageGeneration.value++
  stageStatus.value = 'loading'
}

function closeDetail() {
  activeView.value = 'gallery'
  nextTick(() => {
    if (gallery.value) gallery.value.scrollTop = galleryOffset
    const target = gallery.value?.querySelector<HTMLElement>(previewTrigger)
    const fallback = gallery.value?.querySelector<HTMLElement>('.hero-btn')
    ;(target ?? fallback)?.focus({ preventScroll: true })
  })
}

function stepPreview(delta: number) {
  const list = detailList.value
  if (!list.length || !currentPreview.value) return
  const index = list.findIndex(w => w.id === currentPreview.value?.id)
  const nextIndex = (index + delta + list.length) % list.length
  openDetail(list[nextIndex])
}

function openViewer() {
  if (stageStatus.value !== 'loaded') return
  viewerOpen.value = true
  nextTick(() => {
    viewer.value?.showModal()
  })
}

function closeViewer() {
  viewer.value?.close()
  viewerOpen.value = false
  stage.value?.focus({ preventScroll: true })
}

// ---------- 图片加载与重试 ----------
function markImage(id: string, status: ImageStatus) {
  imageStatus.value = { ...imageStatus.value, [id]: status }
}

function retryImage(id: string) {
  imageRetries.value = { ...imageRetries.value, [id]: (imageRetries.value[id] || 0) + 1 }
  markImage(id, 'loading')
}

function retryStage() {
  // 网格在 error 态已被 v-if 卸载，置回 loading 即可触发整组 <img> 重新加载
  stageGeneration.value++
  stageStatus.value = 'loading'
}

// ---------- 反馈胶囊 ----------
const feedbackIcon = computed(() => {
  switch (feedback.value.color) {
    case 'success':
      return '✓'
    case 'error':
      return '✕'
    case 'warning':
      return '!'
    default:
      return '›'
  }
})

function showFeedback(text: string, color: string) {
  if (disposed) return
  feedback.value = { show: true, text, color }
  if (feedbackTimer) clearTimeout(feedbackTimer)
  feedbackTimer = setTimeout(dismissFeedback, 3500)
}

function dismissFeedback() {
  feedback.value = { ...feedback.value, show: false }
  if (feedbackTimer) {
    clearTimeout(feedbackTimer)
    feedbackTimer = null
  }
}

// ---------- 生命周期 ----------
function mergeWallpapers(items: WallpaperItem[]) {
  const byId = new Map(wallpapers.value.map(item => [item.id, item]))
  for (const item of items) {
    const previous = byId.get(item.id)
    const changed = previous && previous.url !== item.url
    if (changed) {
      retryImage(item.id)
      if (applied.value?.id === item.id) applied.value = null
    }
    if (currentPreview.value?.id === item.id) {
      currentPreview.value = item
      if (changed) retryStage()
    }
    byId.set(item.id, item)
  }
  wallpapers.value = [...byId.values()]
  rematchCurrent()
}

onMounted(async () => {
  try {
    const stop = await listen<WallpaperItem[]>('wallpaper-batch', event => {
      if (!disposed) mergeWallpapers(event.payload)
    })
    if (disposed) return stop()
    unlistenBatch = stop
  } catch (error) {
    console.error(error)
    showFeedback(t('desktop.wall.loadError'), 'error')
  }
  if (disposed) return
  void loadWallpapers()
  void refreshCurrentWallpaper(false)
})

onUnmounted(() => {
  disposed = true
  if (unlistenBatch) unlistenBatch()
  if (feedbackTimer) clearTimeout(feedbackTimer)
})
</script>

<style scoped>
.wallpaper-manager {
  position: relative;
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  overflow: hidden;
  background: var(--bg-terminal);
  font-family: var(--jedi-font-ui);
}

/* 页面画布：沿用设计稿 .studio 的居中窄栏画布 */
.studio {
  display: flex;
  flex-direction: column;
  gap: 21px;
  width: 100%;
  max-width: 1170px;
  min-width: 0;
  min-height: 0;
  height: 100%;
  margin: 0 auto;
  padding: 10px clamp(18px, 3.4vw, 54px) 28px;
  overflow-y: auto;
}

.console-scroll::-webkit-scrollbar {
  width: 8px;
  height: 8px;
}

.console-scroll::-webkit-scrollbar-track {
  background: var(--bg-terminal);
}

.console-scroll::-webkit-scrollbar-thumb {
  background: rgb(var(--accent-rgb) / 0.2);
  border-radius: 4px;
}

.console-scroll::-webkit-scrollbar-thumb:hover {
  background: rgb(var(--accent-rgb) / 0.33);
}

/* ---------- 页头 ---------- */
.page-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
  padding-top: 8px;
}

.page-title {
  min-width: 0;
}

.page-title h1 {
  margin: 0;
  font-size: 26px;
  font-weight: 600;
  letter-spacing: -0.6px;
  line-height: 1.4;
  color: var(--text);
}

.page-title small {
  display: block;
  margin-top: 5px;
  font-size: 13px;
  color: var(--text-muted);
}

.head-actions {
  display: flex;
  align-items: center;
  gap: 9px;
  flex-wrap: wrap;
}

/* ---------- 按钮（设计稿 .outline / .primary） ---------- */
.btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 9px;
  min-height: 38px;
  padding: 0 14px;
  font: inherit;
  font-size: 13px;
  border: 0;
  border-radius: 10px;
  cursor: pointer;
  color: var(--text);
  background: transparent;
  transition: background-color 0.14s ease, color 0.14s ease, box-shadow 0.16s ease;
}

.btn:hover {
  background: rgb(var(--accent-rgb) / 0.1);
  color: var(--accent);
}

.btn:active {
  transform: scale(0.985);
}

.btn:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

.btn:disabled {
  opacity: 0.45;
  cursor: default;
  transform: none;
}

.btn.outline {
  border: 1px solid var(--border);
  background: var(--bg);
}

.btn.primary {
  background: var(--accent);
  color: var(--on-accent);
  font-weight: 600;
}

.btn.primary:hover {
  background: var(--accent);
  color: var(--on-accent);
  filter: brightness(0.91);
}

.btn.primary:disabled {
  filter: none;
}

.spin-on-loading.spinning {
  animation: wall-spin 0.9s linear infinite;
}

@keyframes wall-spin {
  to {
    transform: rotate(360deg);
  }
}

/* ---------- 当前桌面横幅（设计稿 .heroArt） ---------- */
.hero-stage {
  flex-shrink: 0;
  position: relative;
  display: flex;
  align-items: center;
  gap: 15px;
  min-height: 220px;
  padding: 26px;
  border-radius: 17px;
  background: #10192a;
  color: #ffffff;
  overflow: hidden;
}

.hero-info {
  flex: 1;
  min-width: 196px;
}

.hero-label {
  font-size: 13px;
  color: #9cbfff;
}

.hero-title {
  margin: 10px 0 0;
  font-size: 24px;
  font-weight: 600;
  line-height: 1.3;
  color: #ffffff;
  overflow-wrap: anywhere;
}

.hero-title.hero-unknown {
  font-size: 18px;
  font-weight: 500;
  color: #d2d9e8;
}

.hero-meta {
  display: block;
  margin-top: 6px;
  font-size: 13px;
  color: #d2d9e8;
}

.hero-actions {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
  margin-top: 18px;
}

.hero-btn {
  background: #ffffff;
  color: #202531;
}

.hero-btn:hover {
  background: #ffffff;
  color: #202531;
  filter: brightness(0.93);
}

.hero-btn:disabled {
  background: #ffffff;
  color: #202531;
}

.hero-img {
  display: block;
  width: 51%;
  max-height: 205px;
  border-radius: 10px;
  object-fit: contain;
  flex-shrink: 0;
}

/* ---------- 分类页签 + 搜索（设计稿 .tabs） ---------- */
.filter-row {
  display: flex;
  align-items: center;
  gap: 16px;
  flex-wrap: wrap;
}

.tabs {
  display: flex;
  align-items: center;
  gap: 22px;
  border-bottom: 1px solid var(--border);
  flex: 1;
  min-width: 0;
  flex-wrap: wrap;
  margin-bottom: 3px;
}

.tab {
  padding: 8px 0;
  font: inherit;
  font-size: 14px;
  font-weight: 500;
  color: var(--text-muted);
  background: transparent;
  border: 0;
  border-bottom: 2px solid transparent;
  border-radius: 0;
  cursor: pointer;
  transition: color 0.14s ease;
  white-space: nowrap;
}

.tab:hover {
  color: var(--accent);
  background: transparent;
}

.tab.selected {
  color: var(--accent);
  font-weight: 600;
  border-color: var(--accent);
  background: transparent;
}

.tab:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 3px;
}

.filter-count {
  font-size: 12px;
  color: var(--text-muted);
  white-space: nowrap;
}

.search-input {
  width: 240px;
  max-width: 100%;
  min-width: 0;
  min-height: 36px;
  padding: 6px 12px;
  font: inherit;
  font-size: 13px;
  color: var(--text);
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  border-radius: 9px;
  transition: border-color 0.14s ease, box-shadow 0.14s ease;
}

.search-input::placeholder {
  color: var(--text-subtle);
}

.search-input:focus {
  outline: none;
  border-color: var(--accent);
  box-shadow: 0 0 0 3px rgb(var(--accent-rgb) / 0.14);
}

/* ---------- 壁纸网格（设计稿 .gallery / .thumb） ---------- */
.gallery-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(234px, 100%), 1fr));
  gap: 20px 16px;
}

.thumb {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: 8px;
  min-width: 0;
  padding: 0;
  font: inherit;
  text-align: left;
  color: inherit;
  background: transparent;
  border: 0;
  border-radius: 12px;
  cursor: pointer;
}

.thumb:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

.thumb:hover .thumb-img {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

.thumb-frame {
  position: relative;
  display: block;
  aspect-ratio: 1.79;
  border: 1px solid var(--border);
  border-radius: 12px;
  background: var(--bg-elevated);
  overflow: hidden;
}

.thumb-img {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.thumb-placeholder {
  position: absolute;
  inset: 0;
  background: rgb(var(--ink-rgb) / 0.06);
}

.thumb-caption {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  min-width: 0;
}

.thumb-caption b {
  font-size: 13px;
  font-weight: 600;
  color: var(--text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.thumb-category {
  flex-shrink: 0;
  font-size: 12px;
  color: var(--text-subtle);
}

.thumb-current {
  flex-shrink: 0;
  font-size: 12px;
  font-weight: 600;
  color: var(--accent);
}

/* 图片加载失败：占位块 + 重试 */
.image-error {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 12px;
  background: rgb(var(--ink-rgb) / 0.06);
}

.image-error-text {
  font-size: 11px;
  color: var(--text-subtle);
  text-align: center;
}

.image-retry-btn {
  padding: 3px 10px;
  font: inherit;
  font-size: 11px;
  color: var(--accent);
  background: rgb(var(--accent-rgb) / 0.1);
  border: 1px solid rgb(var(--accent-rgb) / 0.3);
  border-radius: 5px;
  cursor: pointer;
  transition: background 0.2s ease;
}

.image-retry-btn:hover {
  background: rgb(var(--accent-rgb) / 0.2);
}

.image-retry-btn:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.6);
  outline-offset: 2px;
}

/* ---------- 骨架屏 ---------- */
.skeleton-thumb {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.skeleton-frame {
  aspect-ratio: 1.79;
  border: 1px solid var(--border);
  border-radius: 12px;
  background: linear-gradient(90deg, var(--border) 25%, var(--border) 50%, var(--border) 75%);
  background-size: 200% 100%;
  animation: wall-shimmer 1.5s infinite;
}

.skeleton-line {
  height: 12px;
  border-radius: 3px;
  background: linear-gradient(90deg, var(--border) 25%, var(--border) 50%, var(--border) 75%);
  background-size: 200% 100%;
  animation: wall-shimmer 1.5s infinite;
}

.skeleton-line--title {
  width: 70%;
}

.skeleton-line--meta {
  width: 40%;
  animation-delay: 0.15s;
}

@keyframes wall-shimmer {
  0% {
    background-position: 200% 0;
  }
  100% {
    background-position: -200% 0;
  }
}

/* ---------- 空状态 ---------- */
.empty-state {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  padding: 64px 20px;
  text-align: center;
}

.empty-icon {
  font-size: 28px;
  color: var(--text-subtle);
}

.empty-title {
  margin: 4px 0 0;
  font-size: 14px;
  font-weight: 600;
  color: var(--text);
}

.empty-hint {
  margin: 0 0 14px;
  font-size: 13px;
  color: var(--text-muted);
}

/* ---------- 详情：全宽预览舞台（设计稿 .panel 预览区） ---------- */
.wall-stage {
  flex-shrink: 0;
  position: relative;
  display: block;
  width: 100%;
  height: clamp(230px, 43vh, 440px);
  padding: 0;
  font: inherit;
  background: #131926;
  border: 0;
  border-radius: 16px;
  cursor: zoom-in;
  overflow: hidden;
}

.wall-stage:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

.stage-placeholder {
  position: absolute;
  inset: 0;
  background: rgb(var(--ink-rgb) / 0.1);
}

.stage-placeholder.is-error {
  background: transparent;
}

.stage-grid {
  position: absolute;
  inset: 0;
  display: grid;
  place-items: center;
  overflow: hidden;
}

.stage-img {
  min-width: 0;
  min-height: 0;
}

.stage-error {
  border-radius: 16px;
}

.stage-nav {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}

.stage-pos {
  font-family: var(--jedi-font-mono);
  font-size: 13px;
  color: var(--text-muted);
}

/* ---------- 桌面显示方式（设计稿 .between.keyline） ---------- */
.apply-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 16px;
  flex-wrap: wrap;
  border-top: 1px solid var(--border);
  padding-top: 14px;
}

.apply-info {
  min-width: 200px;
}

.apply-info h2 {
  margin: 0;
  font-size: 16px;
  font-weight: 600;
  color: var(--text);
}

.apply-info small {
  display: block;
  margin-top: 3px;
  font-size: 13px;
  color: var(--text-muted);
}

.layout-select {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}

.select-label {
  font-size: 12px;
  color: var(--text-muted);
}

.layout-select select {
  min-height: 38px;
  padding: 6px 12px;
  font: inherit;
  font-size: 13px;
  color: var(--text);
  background: var(--bg-input);
  border: 1px solid var(--border-strong);
  border-radius: 9px;
  cursor: pointer;
}

.layout-select select:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 1px;
}

/* ---------- 详情内容 ---------- */
.detail-content {
  display: flex;
  flex-direction: column;
  gap: 16px;
  min-width: 0;
}

.detail-desc {
  display: flex;
  gap: 8px;
  padding: 12px;
  background: rgb(var(--accent-rgb) / 0.05);
  border-left: 2px solid var(--accent);
  border-radius: 0 4px 4px 0;
}

.desc-prefix {
  color: var(--accent);
  font-weight: 700;
}

.desc-text {
  margin: 0;
  color: var(--text-muted);
  line-height: 1.7;
}

.detail-tags {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.tag-chip {
  padding: 4px 9px;
  font-size: 12px;
  color: var(--text-muted);
  background: var(--bg-elevated);
  border-radius: 7px;
}

.markdown-body {
  min-width: 0;
  color: var(--text-muted);
  font-size: 13px;
  line-height: 1.7;
  overflow-wrap: anywhere;
}

.markdown-body :deep(img) {
  max-width: 100%;
  margin: 16px 0;
  border: 1px solid var(--border);
  border-radius: 4px;
}

.markdown-body :deep(h1),
.markdown-body :deep(h2),
.markdown-body :deep(h3) {
  margin: 20px 0 10px;
  font-weight: 700;
  color: var(--text);
  font-family: inherit;
}

.markdown-body :deep(p) {
  margin-bottom: 12px;
  line-height: 1.6;
  color: var(--text-muted);
  font-family: inherit;
}

.markdown-body :deep(ul),
.markdown-body :deep(ol) {
  margin: 0 0 12px;
  padding-left: 22px;
}

.markdown-body :deep(li) {
  margin: 5px 0;
  line-height: 1.65;
  color: var(--text-muted);
}

.markdown-body :deep(li)::marker {
  color: var(--accent);
}

.markdown-body :deep(strong) {
  font-weight: 700;
  color: var(--text);
}

.markdown-body :deep(a) {
  color: var(--accent);
  text-decoration: none;
  border-bottom: 1px solid rgb(var(--accent-rgb) / 0.35);
}

.markdown-body :deep(blockquote) {
  margin: 0 0 12px;
  padding: 10px 12px;
  background: rgb(var(--accent-rgb) / 0.05);
  border-left: 2px solid var(--accent);
  border-radius: 0 4px 4px 0;
  color: var(--text-muted);
}

.markdown-body :deep(blockquote p) {
  margin-bottom: 0;
}

.markdown-body :deep(pre) {
  margin-bottom: 12px;
  padding: 12px;
  background: rgb(var(--ink-rgb) / 0.06);
  border: 1px solid var(--border);
  border-radius: 4px;
  overflow-x: auto;
}

.markdown-body :deep(code) {
  font-family: var(--jedi-font-mono);
  color: var(--success);
}

/* ---------- 全屏查看大图 ---------- */
.image-viewer {
  position: fixed;
  inset: 0;
  margin: 0;
  padding: 0;
  border: 0;
  width: 100%;
  height: 100%;
  max-width: none;
  max-height: none;
  z-index: 3000;
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgb(var(--ink-rgb) / 0.92);
}

.viewer-close {
  position: absolute;
  top: 20px;
  right: 20px;
  display: flex;
  align-items: center;
  justify-content: center;
  width: 40px;
  height: 40px;
  color: #f3f4fa;
  background: rgb(var(--ink-rgb) / 0.4);
  border: 1px solid rgb(255 255 255 / 0.25);
  border-radius: 8px;
  cursor: pointer;
  transition: background 0.2s ease;
}

.viewer-close:hover {
  background: rgb(var(--ink-rgb) / 0.6);
}

.viewer-close:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

.viewer-image {
  max-width: 95vw;
  max-height: 95vh;
  object-fit: contain;
}

/* ---------- 底部反馈胶囊（设计稿 .feedback） ---------- */
.feedback {
  position: fixed;
  bottom: 24px;
  left: 50%;
  z-index: 60;
  display: flex;
  align-items: center;
  gap: 10px;
  width: max-content;
  max-width: 94vw;
  padding: 4px 8px 4px 18px;
  background: rgb(var(--ink-rgb));
  color: var(--bg);
  border-radius: 14px;
  box-shadow: 0 5px 22px rgb(var(--ink-rgb) / 0.3);
  transform: translateX(-50%);
}

.feedback-icon {
  font-size: 14px;
  font-weight: 700;
}

.feedback-icon--success {
  color: var(--success);
}

.feedback-icon--error {
  color: var(--danger);
}

.feedback-icon--warning {
  color: var(--warning);
}

.feedback-icon--info {
  color: var(--accent);
}

.feedback-text {
  font-size: 13px;
  overflow-wrap: anywhere;
}

.feedback-close {
  display: flex;
  align-items: center;
  justify-content: center;
  min-width: 32px;
  min-height: 32px;
  padding: 0;
  color: inherit;
  background: transparent;
  border: 0;
  border-radius: 8px;
  cursor: pointer;
  opacity: 0.7;
  transition: opacity 0.14s ease;
}

.feedback-close:hover {
  opacity: 1;
}

.feedback-close:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 1px;
}

/* ---------- 响应式：小窗与窄屏 ---------- */
@media (max-width: 1080px) {
  .hero-stage {
    min-height: 176px;
    padding: 18px;
  }

  .hero-img {
    width: 46%;
    max-height: 160px;
  }
}

@media (max-width: 820px) {
  .studio {
    padding: 6px 16px 20px;
    gap: 16px;
  }

  .page-title h1 {
    font-size: 22px;
  }

  .tabs {
    gap: 14px;
  }

  .search-input {
    flex: 1;
    width: auto;
    min-width: 160px;
  }

  .hero-stage {
    flex-wrap: wrap;
    min-height: 190px;
    padding: 17px;
  }

  .wall-stage {
    height: clamp(190px, 38vh, 380px);
  }
}

@media (max-width: 560px) {
  .gallery-grid {
    gap: 14px 9px;
  }

  .thumb-caption b {
    font-size: 12px;
  }

  .apply-row {
    align-items: stretch;
    flex-direction: column;
  }

  .layout-select {
    justify-content: space-between;
  }

  .layout-select select {
    flex: 1;
  }
}

@media (prefers-reduced-motion: reduce) {
  .wallpaper-manager *,
  .wallpaper-manager *::before,
  .wallpaper-manager *::after {
    animation: none !important;
    transition: none !important;
  }
}
</style>
