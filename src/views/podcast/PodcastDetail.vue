<template>
  <div class="detail-view d-flex flex-column overflow-hidden h-100">
    <!-- 节目头部：封面 + 标题 + 作者 + 分类 + 简介 -->
    <div class="show-head flex-shrink-0">
      <div class="show-head-row">
        <div class="show-cover">
          <img
            v-if="currentSub.image_url"
            :src="currentSub.image_url"
            alt=""
            loading="lazy"
          />
          <span v-else class="show-cover-fallback" aria-hidden="true">📻</span>
        </div>

        <div class="show-info">
          <h1 class="show-title">{{ currentSub.title }}</h1>
          <small class="show-author">{{ currentSub.author || currentSub.owner_name }}</small>

          <div class="show-actions">
            <button type="button" class="pod-btn primary" @click="$emit('play-latest')">
              <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M6 4L20 12 6 20Z" /></svg>
              <span>{{ $t('podcast.playLatest') }}</span>
            </button>
            <button
              v-if="isPlayingThisSub"
              type="button"
              class="pod-btn outline"
              @click="$emit('scroll-to-playing')"
            >
              <span>{{ $t('podcast.locatePlaying') }}</span>
            </button>
            <button
              type="button"
              class="pod-btn outline"
              :disabled="refreshLoading"
              :title="$t('common.refresh')"
              :aria-label="$t('common.refresh')"
              @click="$emit('refresh')"
            >
              <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" :class="{ spinning: refreshLoading }"><path d="M20 11A8 8 0 1 0 19 16M20 4V11H13" /></svg>
            </button>
            <!-- 节目问答入口：用户明确点击才带走真实节目简介；没有简介时不可用 -->
            <button
              type="button"
              class="pod-btn outline"
              :disabled="!showDescription"
              :title="showDescription ? t('desktop.pod.askShow') : t('desktop.pod.askNoDescription')"
              @click="askShow"
            >
              <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M5 3H14L19 8V21H5ZM14 3V8H19M9 12H15M9 16H14" /></svg>
              <span class="ask-label">{{ t('desktop.pod.askShow') }}</span>
            </button>
          </div>

          <div v-if="currentSub.categories.length" class="show-categories">
            <span v-for="cat in currentSub.categories.slice(0, 3)" :key="cat" class="tag">
              {{ cat }}
            </span>
            <span v-if="isPaidPodcast" class="tag warn-tag">
              {{
                currentSub.paid_episode_count
                  ? $t('podcast.paidEpisodes', { count: currentSub.paid_episode_count })
                  : $t('podcast.paid')
              }}
            </span>
          </div>

          <p v-if="currentSub.description" class="show-desc">{{ currentSub.description }}</p>
        </div>

        <div class="show-side">
          <button
            type="button"
            class="unsubscribe-btn"
            :title="$t('podcast.unsubscribeHint')"
            :aria-label="$t('podcast.unsubscribeHint')"
            @click="$emit('unsubscribe')"
          >
            {{ $t('podcast.unsubscribe') }}
          </button>
          <div class="episodes-count">
            {{ $t('podcast.episodesCount', { count: episodes.length }) }}
          </div>
        </div>
      </div>
    </div>

    <!-- 刷新失败横幅：保留缓存可浏览，展示失败原因 + 最近成功刷新时间 + 重试（AC-10） -->
    <div v-if="refreshError" class="refresh-banner" role="alert">
      <div class="refresh-banner-text">
        <span>{{ refreshFailureText }}</span>
        <span v-if="lastRefreshText" class="banner-sub">{{ lastRefreshText }}</span>
      </div>
      <button type="button" class="pod-btn outline" :disabled="refreshLoading" @click="$emit('retry-refresh')">
        <svg aria-hidden="true" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" :class="{ spinning: refreshLoading }"><path d="M20 11A8 8 0 1 0 19 16M20 4V11H13" /></svg>
        <span>{{ $t('podcast.retry') }}</span>
      </button>
    </div>

    <!-- 状态筛选（§3.2）：全部 / 未听 / 收听中 / 已听完 -->
    <div class="filter-row flex-shrink-0" role="tablist" @keydown="navigateTabs" :aria-label="$t('podcast.filterLabel')">
      <button
        v-for="option in FILTER_OPTIONS"
        :key="option.value"
        type="button"
        class="filter-chip"
        role="tab"
        :aria-selected="statusFilter === option.value"
        :tabindex="statusFilter === option.value ? 0 : -1"
        :class="{ active: statusFilter === option.value }"
        @click="statusFilter = option.value"
      >
        {{ $t(option.label) }}
      </button>
    </div>

    <!-- 单集列表 -->
    <div class="episodes-container flex-grow-1 console-scroll">
      <div v-if="episodesLoading" class="loading-episodes">
        <div v-for="i in 5" :key="i" class="skeleton-episode">
          <div class="skeleton-cover"></div>
          <div class="skeleton-content">
            <div class="skeleton-line skeleton-line--title"></div>
            <div class="skeleton-line skeleton-line--desc"></div>
          </div>
        </div>
      </div>

      <div v-else-if="!visibleEpisodes.length" class="episodes-empty">
        <div class="empty-icon" aria-hidden="true">◇</div>
        <div class="empty-text">{{ $t('podcast.filterEmpty') }}</div>
      </div>

      <div v-else class="episodes-list">
        <div
          v-for="ep in visibleEpisodes"
          :key="episodeDomKey(ep)"
          :id="episodeDomKey(ep)"
          class="episode-row"
          :class="{ active: isActiveEpisode(ep) }"
          role="button"
          tabindex="0"
          @click="$emit('play-episode', ep)"
          @keydown.enter="rowEnter($event, ep)"
          @keydown.space="rowEnter($event, ep)"
        >
          <button
            type="button"
            class="episode-cover"
            :title="$t('podcast.showNotes')"
            :aria-label="`${$t('podcast.showNotes')} · ${ep.title}`"
            @click.stop="$emit('show-notes', ep)"
          >
            <img
              v-if="ep.image_url || currentSub?.image_url"
              :src="ep.image_url || currentSub?.image_url"
              alt=""
              loading="lazy"
            />
            <span v-else class="date-thumb">
              <span class="date-month">{{ formatMonth(ep.pub_date) }}</span>
              <span class="date-day">{{ formatDay(ep.pub_date) }}</span>
            </span>
            <span class="episode-overlay">
              <v-icon :icon="mdiTextBoxOutline" size="20" aria-hidden="true" />
            </span>
          </button>

          <span class="episode-body">
            <b class="episode-title">{{ ep.title }}</b>
            <small class="episode-desc">
              {{ ep.description.replace(/<[^>]*>/g, '').trim().slice(0, 120) }}
            </small>

            <span class="episode-meta">
              <span v-if="isActiveEpisode(ep)" class="playing-indicator-inline">
                <span class="playing-bar bar-1"></span>
                <span class="playing-bar bar-2"></span>
                <span class="playing-bar bar-3"></span>
              </span>
              <span class="meta-item mono">{{ ep.duration || $t('podcast.unknownDuration') }}</span>
              <span v-if="ep.episode_number" class="meta-item">EP {{ ep.episode_number }}</span>
              <span v-if="ep.is_paid" class="meta-item paid-inline">{{ $t('podcast.paid') }}</span>
              <span class="status-chip" :class="`status-${stateOf(ep)?.status ?? 'unplayed'}`">
                {{ statusLabel(ep) }}
              </span>
            </span>

            <!-- 进度条与剩余时长：未知总时长不计算百分比（§3.2） -->
            <span v-if="stateOf(ep)" class="episode-progress">
              <span class="episode-progress-track">
                <span class="episode-progress-fill" :style="{ width: `${progressPercent(ep)}%` }" />
              </span>
              <span class="episode-remaining">{{ remainingOrPlayed(ep) }}</span>
            </span>
          </span>

          <span class="episode-actions">
            <button
              v-for="action in actionsFor(ep)"
              :key="action.kind"
              type="button"
              class="mark-btn"
              :title="action.title"
              :aria-label="action.title"
              @click.stop="action.run(ep)"
            >
              <span aria-hidden="true">{{ action.icon }}</span>
            </button>
            <!-- 单集问答入口：明确点击才带走真实单集标题与简介；没有简介时不可用 -->
            <button
              type="button"
              class="ask-btn"
              :disabled="!episodeDescription(ep)"
              :title="episodeDescription(ep) ? t('desktop.pod.askEpisode') : t('desktop.pod.askNoDescription')"
              :aria-label="episodeDescription(ep) ? t('desktop.pod.askEpisode') : t('desktop.pod.askNoDescription')"
              @click.stop="askEpisode(ep)"
            >
              <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M5 3H14L19 8V21H5ZM14 3V8H19M9 12H15M9 16H14" /></svg>
            </button>
            <button
              type="button"
              class="later-btn"
              :class="{ on: isLater(ep) }"
              :aria-pressed="isLater(ep)"
              :disabled="!later.ready.value || !ep.audio_url"
              :title="t('desktop.pod.toggleLater')"
              :aria-label="t('desktop.pod.toggleLater')"
              @click.stop="toggleLater(ep)"
            >
              <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M8 3H16V9L19 14H5L8 9ZM12 14V22" /></svg>
            </button>
            <span class="play-icon" aria-hidden="true">{{ isActiveEpisode(ep) ? '❚❚' : '▶' }}</span>
          </span>
        </div>
      </div>
      <div ref="loadMoreTrigger" class="load-more-trigger"></div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { mdiTextBoxOutline } from '@mdi/js'
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { openAsk } from '@/agent/desktopAsk'
import type { PodcastEpisode, PodcastSubscription } from '@/api/podcast'
import { navigateTabs } from '@/components/common/tabNavigation'
import { usePodcastLater } from '@/composables/usePodcastLater'
import { usePodcastLibrary } from '@/composables/usePodcastLibrary'
import type { PodcastStatusFilter } from '@/composables/usePodcastManager'

const props = defineProps<{
  currentSub: PodcastSubscription
  episodes: PodcastEpisode[]
  visibleEpisodes: PodcastEpisode[]
  episodesLoading: boolean
  refreshLoading: boolean
  /** 最近一次内容刷新失败的脱敏错误；缓存仍可浏览（AC-10） */
  refreshError: string | null
  currentPlaying: { id?: string; audio_url: string } | null
  currentPlayingSubUrl: string | null
  isPlayingThisSub: boolean
  /** 稳定单集 ID → 列表 key / DOM 定位（§4.1） */
  episodeDomKey: (ep: Pick<PodcastEpisode, 'id' | 'audio_url'>) => string
  formatMonth: (dateStr?: string) => string
  formatDay: (dateStr?: string) => string
}>()

const emit = defineEmits<{
  (e: 'play-episode', ep: PodcastEpisode): void
  (e: 'play-latest'): void
  (e: 'show-notes', ep: PodcastEpisode): void
  (e: 'refresh'): void
  (e: 'retry-refresh'): void
  (e: 'unsubscribe'): void
  (e: 'scroll-to-playing'): void
}>()

const { t } = useI18n()
const refreshFailureText = computed(() => {
  let message = props.refreshError
  if (
    message === 'RSS access denied (403)' ||
    message === 'Failed to fetch RSS: HTTP 403 Forbidden'
  ) {
    message = t('podcast.rssAccessDenied')
  } else if (message === 'Received a web page instead of RSS') {
    message = t('podcast.rssWebPage')
  } else if (message === 'Invalid RSS document') {
    message = t('podcast.rssInvalid')
  }
  return t(props.episodes.length ? 'podcast.refreshFailedBanner' : 'podcast.refreshFailedNoCache', {
    message,
  })
})
const library = usePodcastLibrary()
const {
  episodeStateOf,
  progressPercentOf,
  remainingTextOf,
  refreshStates,
  formatDateTime,
  markEpisodeFinished,
  markEpisodeUnplayed,
  resetEpisodeProgress,
} = library
const later = usePodcastLater()

const loadMoreTrigger = defineModel<HTMLElement | null>('loadMoreTrigger')

/** 小宇宙付费播客（payType 非 FREE） */
const isPaidPodcast = computed(
  () => !!props.currentSub.pay_type && props.currentSub.pay_type !== 'FREE'
)

// ===== 状态筛选 =====
// 筛选值由 usePodcastManager 持有：过滤发生在分页之前（§3.2），
// 这里只展示与回写筛选选择；传入的 visibleEpisodes 已是筛选 + 分页后的结果。
const FILTER_OPTIONS = [
  { value: 'all', label: 'podcast.filterAll' },
  { value: 'unplayed', label: 'podcast.filterUnplayed' },
  { value: 'in_progress', label: 'podcast.filterInProgress' },
  { value: 'finished', label: 'podcast.filterFinished' },
] as const

const statusFilter = defineModel<PodcastStatusFilter>('statusFilter', { required: true })

function stateOf(ep: PodcastEpisode) {
  return episodeStateOf(ep)
}

function statusLabel(ep: PodcastEpisode): string {
  const status = stateOf(ep)?.status ?? 'unplayed'
  if (status === 'finished') return t('podcast.statusFinished')
  if (status === 'in_progress') return t('podcast.statusInProgress')
  return t('podcast.statusUnplayed')
}

function progressPercent(ep: PodcastEpisode): number {
  return progressPercentOf(ep) ?? 0
}

/** 剩余时长；未知总时长显示未知状态；无快照不显示 */
function remainingOrPlayed(ep: PodcastEpisode): string {
  return remainingTextOf(ep) ?? ''
}

// ===== 稍后听书签（usePodcastLater，稳定 ID 本地持久） =====
function isLater(ep: PodcastEpisode): boolean {
  return later.isLater(ep)
}

function toggleLater(ep: PodcastEpisode): boolean {
  return later.toggle(ep)
}

// ===== 手动标记（§3.2）：已听完 → 标记未听 / 重置进度；收听中/未听 → 标记已听 =====
function actionsFor(ep: PodcastEpisode) {
  const status = stateOf(ep)?.status ?? 'unplayed'
  const actions: Array<{
    kind: string
    icon: string
    title: string
    run: (ep: PodcastEpisode) => void
  }> = []
  if (status !== 'finished') {
    actions.push({
      kind: 'finish',
      icon: '✓',
      title: t('podcast.markFinished'),
      run: markEpisodeFinished,
    })
  }
  if (status !== 'unplayed') {
    actions.push({
      kind: 'unplay',
      icon: '↺',
      title: t('podcast.markUnplayed'),
      run: markEpisodeUnplayed,
    })
  }
  if (status === 'in_progress') {
    actions.push({
      kind: 'reset',
      icon: '⟲',
      title: t('podcast.resetProgress'),
      run: resetEpisodeProgress,
    })
  }
  return actions
}

// ===== 刷新失败横幅：最近成功刷新时间（§3.4） =====
const lastRefreshText = computed(() => {
  const state = refreshStates.value.find(s => s.rss_url === props.currentSub.rss_url)
  if (!state?.last_refresh_at) return ''
  return t('podcast.lastRefreshedAt', { time: formatDateTime(state.last_refresh_at) })
})

// ===== 播放中判定（稳定 ID 判同；仅未入库预览回退音频地址） =====
function isActiveEpisode(ep: PodcastEpisode): boolean {
  const playing = props.currentPlaying
  if (!playing) return false
  if (ep.id || playing.id) return !!ep.id && ep.id === playing.id
  return ep.audio_url !== '' && ep.audio_url === playing.audio_url
}

/**
 * 简介转纯文本：块级标签先断行、去掉其余标签，再用 textarea 解码实体——它按
 * 纯文本解析，不会为列表里每一集简介中的图片发起请求。
 */
function descriptionText(html: string): string {
  if (!html) return ''
  const blocks = html.replace(/<\/(?:p|div|li|h[1-6])>|<br\s*\/?>/gi, '\n')
  const el = document.createElement('textarea')
  el.innerHTML = blocks.replace(/<[^>]*>/g, '')
  return el.value
    .split('\n')
    .map(line => line.replace(/\s+/g, ' ').trim())
    .filter(Boolean)
    .join('\n')
    .trim()
}

const showDescription = computed(() => descriptionText(props.currentSub.description))

/** 当前可见单集的纯文本简介；未提供简介为空串，行内问答入口随之不可用。 */
const episodeTexts = computed(() => {
  const map = new Map<PodcastEpisode, string>()
  for (const ep of props.visibleEpisodes) map.set(ep, descriptionText(ep.description))
  return map
})

function episodeDescription(ep: PodcastEpisode): string {
  return episodeTexts.value.get(ep) ?? ''
}

/**
 * 节目问答：只在用户明确点击时把真实节目简介带入首页问答（openAsk 只预填
 * 不发送，是否发送由用户决定）。未提供简介就不进入问答；不伪造音频转写。
 */
function askShow() {
  const description = showDescription.value
  if (!description) return
  const show = props.currentSub.title
  openAsk({
    title: t('desktop.pod.askShowTitle', { show }),
    text: t('desktop.pod.askShowText', { show, description }),
  })
}

/** 单集问答：带入真实单集标题与简介，与节目问答分开标注；未提供简介时不进入问答。 */
function askEpisode(ep: PodcastEpisode) {
  const description = episodeDescription(ep)
  if (!description) return
  const show = ep.podcast_name || props.currentSub.title
  openAsk({
    title: t('desktop.pod.askEpisodeTitle', { episode: ep.title }),
    text: t('desktop.pod.askEpisodeText', { show, episode: ep.title, description }),
  })
}

/** 行内按钮各自响应 Enter；只有焦点在行本身时，Enter 才播放。 */
function rowEnter(event: KeyboardEvent, ep: PodcastEpisode) {
  if (event.target !== event.currentTarget) return
  event.preventDefault()
  emit('play-episode', ep)
}
</script>

<style scoped>
.detail-view {
  height: 100%;
}

/* ===== 节目头部 ===== */
.show-head {
  padding: 18px 20px 4px;
}

.show-head-row {
  display: flex;
  gap: 20px;
  align-items: flex-start;
  flex-wrap: wrap;
}

.show-cover {
  position: relative;
  width: 132px;
  height: 132px;
  flex-shrink: 0;
  border-radius: 14px;
  overflow: hidden;
  background: var(--bg-elevated-2);
  border: 1px solid var(--border);
}

.show-cover img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.show-cover-fallback {
  position: absolute;
  inset: 0;
  display: grid;
  place-items: center;
  font-size: 44px;
  opacity: 0.5;
}

.show-info {
  flex: 999 1 320px;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.show-title {
  margin: 0;
  font-size: 24px;
  font-weight: 600;
  letter-spacing: -0.5px;
  line-height: 1.35;
  color: var(--text);
}

.show-author {
  color: var(--text-muted);
}

.show-actions {
  display: flex;
  align-items: center;
  gap: 9px;
  flex-wrap: wrap;
  margin-top: 2px;
}

.pod-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  min-height: 36px;
  padding: 0 14px;
  font: inherit;
  font-size: 13px;
  border: 0;
  border-radius: 10px;
  cursor: pointer;
  color: var(--text);
  background: transparent;
  transition: background var(--motion-fast), color var(--motion-fast), border-color var(--motion-fast);
}

.pod-btn:hover {
  background: rgb(var(--accent-rgb) / 0.1);
  color: var(--accent);
}

.pod-btn.primary {
  background: var(--accent);
  color: var(--on-accent);
  font-weight: 600;
}

.pod-btn.primary:hover {
  background: var(--accent-hover);
  color: var(--on-accent);
}

.pod-btn.outline {
  border: 1px solid var(--border);
  background: var(--bg);
}

.pod-btn:disabled {
  opacity: 0.55;
  cursor: default;
}

.pod-btn:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.55);
  outline-offset: 1px;
}

/* 不可用的描边按钮（如没有简介的问答入口）不响应悬停高亮 */
.pod-btn.outline:disabled:hover {
  background: var(--bg);
  color: var(--text);
}

.show-categories {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}

.tag {
  padding: 3px 9px;
  background: var(--bg-elevated);
  border: 1px solid var(--border);
  border-radius: 7px;
  font-size: 12px;
  color: var(--text-muted);
}

.warn-tag {
  color: var(--warning);
  border-color: rgb(var(--warning-rgb, 164 103 4) / 0.4);
  background: rgb(var(--warning-rgb, 164 103 4) / 0.1);
}

.show-desc {
  margin: 0;
  font-size: 13px;
  line-height: 1.7;
  color: var(--text-muted);
  display: -webkit-box;
  -webkit-line-clamp: 3;
  -webkit-box-orient: vertical;
  overflow: hidden;
}

.show-side {
  margin-left: auto;
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 8px;
}

.unsubscribe-btn {
  display: inline-flex;
  align-items: center;
  height: 30px;
  padding: 0 12px;
  font-size: 12px;
  font-weight: 500;
  color: var(--danger);
  background: transparent;
  border: 1px solid rgb(var(--danger-rgb, 219 59 75) / 0.45);
  border-radius: 9px;
  cursor: pointer;
  transition: background var(--motion-fast), border-color var(--motion-fast);
}

.unsubscribe-btn:hover {
  background: rgb(var(--danger-rgb, 219 59 75) / 0.08);
  border-color: rgb(var(--danger-rgb, 219 59 75) / 0.7);
}

.episodes-count {
  font-size: 12px;
  color: var(--text-subtle);
}

/* ===== 刷新失败横幅 ===== */
.refresh-banner {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-shrink: 0;
  margin: 10px 20px 0;
  padding: 8px 12px;
  border: 1px solid rgb(var(--danger-rgb, 219 59 75) / 0.5);
  border-radius: 10px;
  background: rgb(var(--danger-rgb, 219 59 75) / 0.08);
}

.refresh-banner-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
  flex: 1;
  min-width: 0;
  font-size: 12px;
  color: var(--text);
}

.banner-sub {
  font-size: 11px;
  color: var(--text-muted);
}

/* ===== 状态筛选 ===== */
.filter-row {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 12px 20px 0;
}

.filter-chip {
  min-height: 28px;
  padding: 0 12px;
  font-size: 12px;
  font-weight: 500;
  color: var(--text-muted);
  background: transparent;
  border: 1px solid var(--border);
  border-radius: 14px;
  cursor: pointer;
  transition:
    color var(--motion-fast),
    border-color var(--motion-fast),
    background var(--motion-fast);
}

.filter-chip:hover {
  color: var(--text);
  border-color: var(--border-strong, var(--border));
}

.filter-chip.active {
  color: var(--accent);
  background: rgb(var(--accent-rgb) / 0.12);
  border-color: rgb(var(--accent-rgb) / 0.5);
}

.filter-chip:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.55);
  outline-offset: 1px;
}

/* ===== 单集列表（设计稿 .item 行式布局） ===== */
.episodes-container {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 6px 20px 16px;
}

.episodes-list {
  display: flex;
  flex-direction: column;
}

.episode-row {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 13px 6px;
  min-height: 72px;
  border-bottom: 1px solid var(--border);
  cursor: pointer;
  border-radius: 0;
  transition: background var(--motion-fast);
}

.episode-row:last-child {
  border-bottom: 0;
}

.episode-row:hover {
  background: var(--bg-elevated);
}

.episode-row.active {
  background: rgb(var(--accent-rgb) / 0.08);
}

.episode-row:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.55);
  outline-offset: -2px;
}

.episode-cover {
  display: block;
  padding: 0;
  position: relative;
  width: 54px;
  height: 54px;
  flex-shrink: 0;
  border-radius: 10px;
  overflow: hidden;
  background: var(--bg-elevated-2);
  border: 1px solid var(--border);
  cursor: pointer;
}

.episode-cover img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.date-thumb {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  height: 100%;
  gap: 1px;
}

.date-month {
  font-size: 9px;
  font-family: var(--jedi-font-mono);
  color: var(--text-subtle);
  letter-spacing: 1px;
}

.date-day {
  font-size: 17px;
  font-weight: 700;
  font-family: var(--jedi-font-mono);
  color: var(--accent);
}

.episode-overlay {
  position: absolute;
  inset: 0;
  display: grid;
  place-items: center;
  background: rgb(var(--ink-rgb) / 0.6);
  color: #fff;
  opacity: 0;
  transition: opacity var(--motion-fast);
}

.episode-cover:hover .episode-overlay,
.episode-cover:focus-visible .episode-overlay {
  opacity: 1;
}

.episode-body {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 3px;
}

.episode-title {
  font-size: 14px;
  font-weight: 600;
  color: var(--text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.episode-row.active .episode-title {
  color: var(--accent);
}

.episode-desc {
  color: var(--text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.episode-meta {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}

.playing-indicator-inline {
  display: flex;
  align-items: flex-end;
  gap: 2px;
  height: 14px;
}

.playing-indicator-inline .playing-bar {
  width: 3px;
  height: 6px;
  border-radius: 2px;
  background: var(--success);
  animation: pod-equalize 1s infinite ease-in-out;
}

.playing-indicator-inline .bar-2 {
  animation-delay: 0.2s;
}

.playing-indicator-inline .bar-3 {
  animation-delay: 0.4s;
}

@keyframes pod-equalize {
  0% {
    height: 6px;
  }
  50% {
    height: 13px;
  }
  100% {
    height: 6px;
  }
}

.meta-item {
  font-size: 11px;
  color: var(--text-subtle);
}

.mono {
  font-family: var(--jedi-font-mono);
  font-variant-numeric: tabular-nums;
}

.paid-inline {
  color: var(--warning);
}

/* 单集状态徽标（样式与全局 podcast.css 保持一致语义） */
.status-chip {
  flex-shrink: 0;
  padding: 1px 7px;
  font-size: 10px;
  font-weight: 600;
  border-radius: 6px;
  color: var(--text-muted);
  background: rgb(var(--text-rgb) / 0.1);
}

.status-chip.status-in_progress {
  color: var(--accent);
  background: rgb(var(--accent-rgb) / 0.14);
}

.status-chip.status-finished {
  color: var(--success, #2f9e44);
  background: rgb(var(--success-rgb, 32 138 60) / 0.14);
}

.episode-progress {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-top: 2px;
}

.episode-progress-track {
  position: relative;
  width: 200px;
  max-width: 40%;
  height: 3px;
  border-radius: 2px;
  background: rgb(var(--text-rgb) / 0.14);
  overflow: hidden;
}

.episode-progress-fill {
  position: absolute;
  inset: 0 auto 0 0;
  background: linear-gradient(90deg, var(--accent), var(--accent-hover, var(--accent)));
}

.episode-remaining {
  font-size: 10px;
  font-family: var(--jedi-font-mono);
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

/* 行内动作 */
.episode-actions {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-shrink: 0;
}

.mark-btn {
  width: 26px;
  height: 26px;
  display: grid;
  place-items: center;
  font-size: 12px;
  color: var(--text-muted);
  background: transparent;
  border: 1px solid var(--border);
  border-radius: 7px;
  cursor: pointer;
  opacity: 0;
  transition:
    opacity 0.15s ease,
    color var(--motion-fast),
    border-color var(--motion-fast);
}

.episode-row:hover .mark-btn,
.mark-btn:focus-visible {
  opacity: 1;
}

.mark-btn:hover {
  color: var(--accent);
  border-color: var(--accent);
}

.mark-btn:focus-visible {
  outline: none;
  border-color: var(--accent);
}

/* 行内单集问答入口：与稍后听按钮同尺寸；没有简介时置灰不可用 */
.ask-btn {
  width: 30px;
  height: 30px;
  display: grid;
  place-items: center;
  color: var(--text-muted);
  background: transparent;
  border: 0;
  border-radius: 8px;
  cursor: pointer;
  transition: color var(--motion-fast), background var(--motion-fast);
}

.ask-btn:hover:not(:disabled) {
  color: var(--accent);
  background: rgb(var(--accent-rgb) / 0.1);
}

.ask-btn:disabled {
  opacity: 0.35;
  cursor: default;
}

.ask-btn:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.55);
}

.later-btn {
  width: 30px;
  height: 30px;
  display: grid;
  place-items: center;
  color: var(--text-muted);
  background: transparent;
  border: 0;
  border-radius: 8px;
  cursor: pointer;
  transition: color var(--motion-fast), background var(--motion-fast);
}

.later-btn:hover {
  color: var(--accent);
  background: rgb(var(--accent-rgb) / 0.1);
}

.later-btn.on {
  color: var(--accent);
  background: rgb(var(--accent-rgb) / 0.14);
}

.later-btn:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.55);
}

.play-icon {
  width: 30px;
  text-align: center;
  font-size: 12px;
  color: var(--success, #2f9e44);
}

.highlight-flash {
  animation: flash-highlight 2s ease-out;
}

@keyframes flash-highlight {
  0% {
    background-color: rgb(var(--accent-rgb) / 0.2);
  }
  100% {
    background-color: transparent;
  }
}

/* 骨架屏 */
.loading-episodes {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding-top: 6px;
}

.skeleton-episode {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 12px 6px;
}

.skeleton-cover {
  width: 54px;
  height: 54px;
  border-radius: 10px;
  flex-shrink: 0;
  background: linear-gradient(90deg, var(--border) 25%, var(--bg-elevated-2) 50%, var(--border) 75%);
  background-size: 200% 100%;
  animation: pod-shimmer 1.5s infinite;
}

.skeleton-content {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 8px;
  overflow: hidden;
}

.skeleton-line {
  height: 10px;
  border-radius: 2px;
  background: linear-gradient(90deg, var(--border) 25%, var(--bg-elevated-2) 50%, var(--border) 75%);
  background-size: 200% 100%;
  animation: pod-shimmer 1.5s infinite;
}

.skeleton-line--title {
  width: 55%;
}

.skeleton-line--desc {
  width: 85%;
  animation-delay: 0.1s;
}

@keyframes pod-shimmer {
  0% {
    background-position: 200% 0;
  }
  100% {
    background-position: -200% 0;
  }
}

.episodes-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 40px 0;
}

.episodes-empty .empty-icon {
  font-size: 24px;
  color: var(--text-subtle);
}

.episodes-empty .empty-text {
  font-size: 13px;
  color: var(--text-muted);
}

.load-more-trigger {
  height: 16px;
}

.spinning {
  animation: pod-spin 1s linear infinite;
}

@keyframes pod-spin {
  to {
    transform: rotate(360deg);
  }
}

@media (prefers-reduced-motion: reduce) {
  .skeleton-cover,
  .skeleton-line,
  .spinning,
  .playing-indicator-inline .playing-bar,
  .highlight-flash {
    animation: none;
  }
}

/* 窄容器（小窗）：动作列收紧 */
@media (max-width: 560px) {
  .episode-row {
    flex-wrap: wrap;
  }

  .episode-body {
    flex: 1 1 150px;
  }

  .show-side {
    margin-left: 0;
    flex-direction: row;
    align-items: center;
  }
}
</style>
