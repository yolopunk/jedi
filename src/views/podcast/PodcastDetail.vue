<template>
  <div class="detail-view-container d-flex flex-column overflow-hidden h-100">
    <!-- Podcast Header -->
    <div class="podcast-header flex-shrink-0">
      <div class="d-flex flex-column flex-md-row align-start">
        <div class="podcast-cover mr-md-4 mb-4 mb-md-0 flex-shrink-0">
          <v-img
            :src="currentSub.image_url"
            width="140"
            height="140"
            cover
            class="cover-image"
          >
            <template v-slot:placeholder>
              <div class="d-flex align-center justify-center fill-height">
                <span class="placeholder-icon large">📻</span>
              </div>
            </template>
          </v-img>
        </div>

        <div class="flex-grow-1 pt-1 overflow-hidden mr-4">
          <h1 class="podcast-title">{{ currentSub.title }}</h1>
          <div class="podcast-author">&gt; {{ currentSub.author || currentSub.owner_name }}</div>

          <div class="d-flex align-center mb-3 mt-3">
            <button class="console-btn primary" @click="$emit('play-latest')">
              <span class="btn-icon">▶</span>
              <span class="btn-text">{{ $t('podcast.playLatest') }}</span>
            </button>
            <button
              v-if="isPlayingThisSub"
              class="console-btn ml-2"
              @click="$emit('scroll-to-playing')"
            >
              <span class="btn-icon">◎</span>
              <span class="btn-text">{{ $t('podcast.locatePlaying') }}</span>
            </button>
          </div>

          <div class="podcast-categories">
            <span
              v-for="cat in currentSub.categories.slice(0, 3)"
              :key="cat"
              class="tag-chip"
            >
              {{ cat }}
            </span>
            <span v-if="isPaidPodcast" class="paid-badge-inline">
              {{
                currentSub.paid_episode_count
                  ? $t('podcast.paidEpisodes', { count: currentSub.paid_episode_count })
                  : $t('podcast.paid')
              }}
            </span>
          </div>
        </div>

        <!-- Right Side Stats & Actions -->
        <div class="d-flex flex-column align-end justify-space-between pl-4 ml-auto stats-panel">
          <div class="d-flex align-center">
            <button
              class="console-btn icon-only small"
              @click="$emit('refresh')"
              :disabled="refreshLoading"
              :title="$t('common.refresh')"
              :aria-label="$t('common.refresh')"
            >
              <span class="btn-icon" :class="{ spinning: refreshLoading }">↻</span>
            </button>
          </div>

          <div class="stats-footer">
            <button
              type="button"
              class="unsubscribe-btn"
              @click="$emit('unsubscribe')"
              :title="$t('podcast.unsubscribeHint')"
              :aria-label="$t('podcast.unsubscribeHint')"
            >
              {{ $t('podcast.unsubscribe') }}
            </button>
            <div class="episodes-count">{{ $t('podcast.episodesCount', { count: episodes.length }) }}</div>
          </div>
        </div>
      </div>

      <div class="podcast-description mt-3">
        <span class="desc-prefix">&gt;</span>
        <span class="desc-text">{{ currentSub.description }}</span>
      </div>
    </div>

    <!-- 刷新失败横幅：保留缓存可浏览，展示失败原因 + 最近成功刷新时间 + 重试（AC-10） -->
    <div v-if="refreshError" class="refresh-banner" role="alert">
      <div class="refresh-banner-text">
        <span>{{ refreshFailureText }}</span>
        <span v-if="lastRefreshText" class="banner-sub">{{ lastRefreshText }}</span>
      </div>
      <button type="button" class="console-btn" :disabled="refreshLoading" @click="$emit('retry-refresh')">
        <span class="btn-icon" :class="{ spinning: refreshLoading }">↻</span>
        <span class="btn-text">{{ $t('podcast.retry') }}</span>
      </button>
    </div>

    <!-- 状态筛选（§3.2）：全部 / 未听 / 收听中 / 已听完 -->
    <div class="filter-row flex-shrink-0" role="tablist" :aria-label="$t('podcast.filterLabel')">
      <button
        v-for="option in FILTER_OPTIONS"
        :key="option.value"
        type="button"
        class="filter-chip"
        role="tab"
        :aria-selected="statusFilter === option.value"
        :class="{ active: statusFilter === option.value }"
        @click="statusFilter = option.value"
      >
        {{ $t(option.label) }}
      </button>
    </div>

    <!-- Episodes List -->
    <div class="episodes-container flex-grow-1 console-scroll">
      <div class="episodes-header">[ {{ $t('podcast.episodes') }} ]</div>

      <div v-if="episodesLoading" class="loading-episodes">
        <div v-for="i in 5" :key="i" class="skeleton-episode">
          <div class="skeleton-cover"></div>
          <div class="skeleton-content">
            <div class="skeleton-line skeleton-line--title"></div>
            <div class="skeleton-line skeleton-line--desc"></div>
            <div class="skeleton-line skeleton-line--meta"></div>
          </div>
          <div class="skeleton-action"></div>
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
          class="episode-item"
          :class="{ active: isActiveEpisode(ep) }"
          @click="$emit('play-episode', ep)"
        >
          <!-- Image with Hover Overlay -->
          <div class="episode-cover mr-3 flex-shrink-0" @click.stop="$emit('show-notes', ep)">
            <v-img
              v-if="ep.image_url || currentSub?.image_url"
              :src="ep.image_url || currentSub?.image_url"
              cover
              class="cover-thumb"
            >
              <template v-slot:error>
                <div class="d-flex flex-column align-center justify-center fill-height date-thumb">
                  <span class="date-month">{{ formatMonth(ep.pub_date) }}</span>
                  <span class="date-day">{{ formatDay(ep.pub_date) }}</span>
                </div>
              </template>
            </v-img>
            <div v-else class="d-flex flex-column align-center justify-center fill-height date-thumb">
              <span class="date-month">{{ formatMonth(ep.pub_date) }}</span>
              <span class="date-day">{{ formatDay(ep.pub_date) }}</span>
            </div>

            <div class="episode-overlay">
              <span class="overlay-icon">ℹ</span>
            </div>
          </div>

          <div class="episode-content flex-grow-1 overflow-hidden">
            <div class="episode-title">{{ ep.title }}</div>
            <div class="episode-desc">
              {{ ep.description.replace(/<[^>]*>/g, '').substring(0, 120) }}
            </div>

            <div class="episode-meta">
              <div v-if="isActiveEpisode(ep)" class="playing-indicator-inline">
                <div class="playing-bar bar-1"></div>
                <div class="playing-bar bar-2"></div>
                <div class="playing-bar bar-3"></div>
              </div>
              <span class="meta-item">
                <span class="meta-icon">⏱</span>
                <span class="meta-text">{{ ep.duration || $t('podcast.unknownDuration') }}</span>
              </span>
              <span v-if="ep.episode_number" class="meta-item">
                <span class="meta-tag">EP {{ ep.episode_number }}</span>
              </span>
              <span v-if="ep.is_paid" class="paid-badge-inline meta-item">{{ $t('podcast.paid') }}</span>
              <span
                class="meta-item status-chip"
                :class="`status-${stateOf(ep)?.status ?? 'unplayed'}`"
              >{{ statusLabel(ep) }}</span>
            </div>

            <!-- 进度条与剩余时长：未知总时长不计算百分比（§3.2） -->
            <div v-if="stateOf(ep)" class="episode-progress">
              <span class="episode-progress-track">
                <span class="episode-progress-fill" :style="{ width: `${progressPercent(ep)}%` }" />
              </span>
              <span class="episode-remaining">{{ remainingOrPlayed(ep) }}</span>
            </div>
          </div>

          <div class="episode-action" @click.stop>
            <button
              v-for="action in actionsFor(ep)"
              :key="action.kind"
              type="button"
              class="mark-btn"
              :title="action.title"
              :aria-label="action.title"
              @click="action.run(ep)"
            >
              <span aria-hidden="true">{{ action.icon }}</span>
            </button>
            <span class="play-icon">{{ isActiveEpisode(ep) ? '❚❚' : '▶' }}</span>
          </div>
        </div>
      </div>
      <div ref="loadMoreTrigger" class="load-more-trigger"></div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { PodcastEpisode, PodcastSubscription } from '@/api/podcast'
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

defineEmits<{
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
</script>
