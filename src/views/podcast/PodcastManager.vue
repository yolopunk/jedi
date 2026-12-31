<template>
  <div class="podcast-manager">
    <div class="pod-shell">
      <!-- 页头：标题 + 视图动作（设计稿 .between.head） -->
      <div class="pod-head">
        <div class="pod-head-title">
          <button
            v-if="localView !== 'library'"
            type="button"
            class="pod-icon-btn"
            :aria-label="$t('common.back')"
            :title="$t('common.back')"
            @click="goBackFromView"
          >
            <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M10 5L3 12 10 19M3 12H21" /></svg>
          </button>
          <div class="pod-heading">
            <h1 class="page-heading">{{ headingTitle }}</h1>
            <small v-if="localView === 'library'">{{ $t('desktop.pod.subtitle') }} · {{ $t('desktop.pod.showCount', { n: subscriptions.length }) }}</small>
            <small v-else-if="localView === 'detail'">{{ currentSub?.author || currentSub?.owner_name || '' }}</small>
            <small v-else-if="localView === 'player'">{{ $t('desktop.pod.nowPlayingSub') }}</small>
            <small v-else>&nbsp;</small>
          </div>
        </div>

        <div v-if="localView === 'library'" class="pod-head-actions page-toolbar">
          <div class="input-wrapper search-box">
            <svg class="search-icon" aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M17 10A7 7 0 1 1 3 10A7 7 0 1 1 17 10M15 15L21 21" /></svg>
            <input
              v-model="searchQuery"
              type="text"
              class="console-input"
              :placeholder="$t('desktop.pod.searchPlaceholder')"
              :aria-label="$t('common.search')"
            />
          </div>
          <button
            type="button"
            class="pod-btn outline"
            :disabled="libraryRefreshLoading"
            :title="$t('common.refresh')"
            :aria-label="$t('common.refresh')"
            @click="refreshLibrary"
          >
            <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" :class="{ spinning: libraryRefreshLoading }"><path d="M20 11A8 8 0 1 0 19 16M20 4V11H13" /></svg>
          </button>
          <button
            type="button"
            class="pod-btn outline"
            :title="$t('podcast.historyTitle')"
            :aria-label="$t('podcast.historyTitle')"
            @click="openHistory"
          >
            <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12A9 9 0 1 1 3 12A9 9 0 1 1 21 12M12 7V12L16 14" /></svg>
          </button>
          <button type="button" class="pod-btn primary" @click="openAddDialog">
            <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M12 4V20M4 12H20" /></svg>
            <span>{{ $t('podcast.addSubscription') }}</span>
          </button>
        </div>
      </div>

      <!-- 内容区 -->
      <div class="pod-content">
        <!-- ===== 订阅库首页 ===== -->
        <template v-if="localView === 'library'">
          <!-- 继续收听（§3.5）：有在途收听才显示 -->
          <section v-if="continueEntries.length" class="resume-strip" :aria-label="$t('podcast.continueListening')">
            <div class="strip-head">
              <span class="strip-title">{{ $t('podcast.continueListening') }}</span>
            </div>
            <div class="strip-scroll">
              <button
                v-for="entry in continueEntries"
                :key="episodeDomKey(entry.episode)"
                type="button"
                class="resume-card"
                :title="$t('podcast.play')"
                @click="playFromList(entry.episode)"
              >
                <span class="card-cover">
                  <img v-if="entry.episode.image_url" :src="entry.episode.image_url" alt="" loading="lazy" />
                  <span v-else class="cover-fallback" aria-hidden="true">📻</span>
                </span>
                <span class="card-body">
                  <span class="card-episode-title">{{ entry.episode.title }}</span>
                  <span class="card-show-name">{{ entry.subscription_title }}</span>
                  <span class="card-progress">
                    <span class="mini-progress">
                      <span
                        class="mini-progress-fill"
                        :style="{ width: `${progressPercentOf(entry.episode) ?? 0}%` }"
                      />
                    </span>
                    <span class="card-remaining">{{ remainingTextOf(entry.episode) || '' }}</span>
                  </span>
                </span>
                <span class="card-play" aria-hidden="true">▶</span>
              </button>
            </div>
          </section>

          <!-- 订阅封面网格（Podcast.dc.html .podgrid） -->
          <PodcastLibrary
            :subscriptions="subscriptions"
            :search-query="searchQuery"
            :loading="loading"
            :current-playing="currentPlaying"
            :current-playing-sub-url="currentPlayingSubUrl"
            @clear="searchQuery = ''"
            @select="selectShow"
            @add="openAddDialog"
          />

          <!-- 区块错误横幅（迁移失败/数据库错误允许重试） -->
          <div v-if="homeErrorText" class="home-error" role="alert">
            <span class="home-error-text">{{ homeErrorText }}</span>
            <button type="button" class="pod-btn outline" @click="retryHomeLoad">
              {{ $t('podcast.retry') }}
            </button>
          </div>

          <!-- 单集 tab 区（设计稿 tabs：最新节目 / 稍后听 / 播放历史 + 今日摘要入口） -->
          <div class="list-zone">
            <div class="list-head">
              <div class="tabs" role="tablist" @keydown="navigateTabs" :aria-label="$t('desktop.pod.title')">
                <button
                  v-for="tabDef in HOME_TABS"
                  :key="tabDef.value"
                  type="button"
                  role="tab"
                  class="tab"
                  :class="{ selected: homeTab === tabDef.value }"
                  :aria-selected="homeTab === tabDef.value"
                  :tabindex="homeTab === tabDef.value ? 0 : -1"
                  @click="homeTab = tabDef.value"
                >
                  {{ $t(tabDef.label) }}
                </button>
              </div>
              <RouterLink to="/automation" class="digest-link">
                <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M5 3H14L19 8V21H5ZM14 3V8H19M9 12H15M9 16H14" /></svg>
                <span>{{ $t('desktop.pod.digestLink') }}</span>
              </RouterLink>
            </div>

            <!-- 播放历史：整块视图（搜索/清空/分页齐全） -->
            <div v-if="homeTab === 'history'" class="tab-history">
              <PodcastHistory @play="playFromList" />
            </div>

            <!-- 最新节目 / 稍后听：设计稿 .item 行 -->
            <div v-else class="episode-list">
              <div
                v-for="item in homeEpisodes"
                :key="item.key"
                class="episode-row"
                role="button"
                tabindex="0"
                :title="item.showName"
                @click="openHomeEpisode(item)"
                @keydown.enter="rowEnter($event, () => openHomeEpisode(item))"
                @keydown.space="rowEnter($event, () => openHomeEpisode(item))"
              >
                <span class="row-cover">
                  <img v-if="item.episode.image_url" :src="item.episode.image_url" alt="" loading="lazy" />
                  <span v-else class="cover-fallback" aria-hidden="true">📻</span>
                </span>
                <span class="row-body">
                  <b class="row-title">{{ item.episode.title }}</b>
                  <small class="row-sub">
                    {{ item.showName }}<template v-if="item.durationText"> · {{ item.durationText }}</template>
                  </small>
                </span>
                <button
                  type="button"
                  class="later-btn"
                  :class="{ on: item.later }"
                  :aria-pressed="item.later"
                  :disabled="!later.ready.value || !item.episode.audio_url"
                  :title="$t('desktop.pod.toggleLater')"
                  :aria-label="$t('desktop.pod.toggleLater')"
                  @click.stop="toggleLaterFor(item)"
                >
                  <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M8 3H16V9L19 14H5L8 9ZM12 14V22" /></svg>
                </button>
                <button
                  type="button"
                  class="play-btn"
                  :title="$t('desktop.pod.playEpisode')"
                  :aria-label="$t('desktop.pod.playEpisode')"
                  @click.stop="playFromList(item.episode)"
                >
                  <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M6 4L20 12 6 20Z" /></svg>
                </button>
              </div>
              <small v-if="!homeEpisodes.length" class="list-empty">
                {{ homeTab === 'later' ? $t('desktop.pod.laterEmpty') : $t('desktop.pod.latestEmpty') }}
              </small>
            </div>
          </div>
        </template>

        <!-- ===== 节目详情 ===== -->
        <PodcastDetail
          v-else-if="localView === 'detail' && currentSub"
          :current-sub="currentSub"
          :episodes="episodes"
          :visible-episodes="visibleEpisodes"
          :episodes-loading="episodesLoading"
          :refresh-loading="refreshLoading"
          :refresh-error="detailRefreshError"
          :current-playing="currentPlaying"
          :current-playing-sub-url="currentPlayingSubUrl"
          :is-playing-this-sub="!!(currentPlaying && currentPlayingSubUrl === currentSub.rss_url)"
          :episode-dom-key="episodeDomKey"
          :format-month="formatMonth"
          :format-day="formatDay"
          v-model:load-more-trigger="episodesLoadMoreTrigger"
          v-model:status-filter="statusFilter"
          @play-episode="playFromList"
          @play-latest="playLatestAndOpenPlayer"
          @show-notes="openShowNotes"
          @refresh="refreshSub(currentSub)"
          @retry-refresh="retryDetailRefresh"
          @unsubscribe="unsubscribe(currentSub)"
          @scroll-to-playing="scrollToPlaying"
        />

        <!-- ===== 收听历史（头部入口） ===== -->
        <PodcastHistory v-else-if="localView === 'history'" @play="playFromList" />

        <!-- ===== 播放器（Player.dc.html） ===== -->
        <PodcastPlayer v-else-if="localView === 'player'" @back="backFromPlayer" />
      </div>
    </div>

    <!-- Add Subscription Dialog (RSS 链接 / OPML) -->
    <AddSubscriptionDialog
      v-model="showAddDialog"
      :subscriptions="subscriptions"
      :initial-url="retryUrl"
      @resolved="confirmAddSubscription"
      @imported="handleImportResult"
    />

    <!-- OPML Import Report Dialog -->
    <ImportReportDialog
      v-model="showImportReport"
      :added-count="importAddedCount"
      :failures="importFailures"
      @retry="retryFailure"
    />

    <!-- Show Notes Dialog -->
    <v-dialog
      v-model="showShowNotesDialog"
      fullscreen
      :aria-label="$t('podcast.showNotes')"
      class="show-notes-dialog"
      transition="dialog-bottom-transition"
    >
      <div
        v-if="currentShowNotesEpisode"
        class="position-relative d-flex flex-column fill-height w-100 overflow-hidden show-notes-container"
      >
        <!-- Header Area -->
        <div class="notes-header flex-shrink-0 position-relative" style="z-index: 10;">
          <div class="notes-header-content">
            <div class="notes-cover mr-4 flex-shrink-0">
              <img
                v-if="currentShowNotesEpisode.image_url || currentSub?.image_url"
                :src="currentShowNotesEpisode.image_url || currentSub?.image_url"
                alt=""
                class="notes-cover-image"
              />
              <span v-else class="notes-cover-fallback" aria-hidden="true">📻</span>
            </div>

            <div class="notes-info">
              <h2 class="notes-title">{{ currentShowNotesEpisode.title }}</h2>

              <div class="notes-meta">
                <span class="meta-podcast">{{ currentShowNotesEpisode.podcast_name || currentSub?.title }}</span>
                <span class="meta-separator">|</span>
                <span class="meta-date">{{ formatMonth(currentShowNotesEpisode.pub_date) }} {{ formatDay(currentShowNotesEpisode.pub_date) }}</span>
                <span class="meta-separator">|</span>
                <span class="meta-duration mono">{{ currentShowNotesEpisode.duration }}</span>
              </div>

              <div class="notes-actions">
                <button type="button" class="pod-btn primary" @click="playFromList(currentShowNotesEpisode)">
                  <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M6 4L20 12 6 20Z" /></svg>
                  <span>{{ $t('podcast.play') }}</span>
                </button>
                <!-- 单集问答入口：用户明确点击才带走真实标题与简介；没有简介时不可用 -->
                <button
                  class="pod-btn outline"
                  :disabled="!notesDescription"
                  :title="notesDescription ? $t('desktop.pod.askEpisode') : $t('desktop.pod.askNoDescription')"
                  @click="askNotes"
                >
                  <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M5 3H14L19 8V21H5ZM14 3V8H19M9 12H15M9 16H14" /></svg>
                  <span>{{ $t('desktop.pod.askEpisode') }}</span>
                </button>
              </div>
            </div>
            <button type="button" class="pod-icon-btn notes-close" :aria-label="$t('common.close')" @click="showShowNotesDialog = false">
              <v-icon :icon="mdiClose" size="18" />
            </button>
          </div>
        </div>

        <div class="notes-body flex-grow-1 console-scroll" style="z-index: 10;">
          <div class="notes-content px-6 pt-4 pb-10">
            <EpisodeShowNotes v-if="currentShowNotesEpisode.show_notes?.trim()" :content="currentShowNotesEpisode.show_notes" />
            <p v-else-if="notesDescription" class="notes-summary">{{ notesDescription }}</p>
            <EmptyResult v-else :message="$t('podcast.emptyNotes')" :icon="mdiTextBoxOutline" />
          </div>
        </div>
      </div>
    </v-dialog>

    <AppNotification />
  </div>
</template>

<script setup lang="ts">
import { mdiClose, mdiTextBoxOutline } from '@mdi/js'
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { openAsk } from '@/agent/desktopAsk'
import type { PodcastEpisode } from '@/api/podcast'
import AppNotification from '@/components/common/AppNotification.vue'
import EmptyResult from '@/components/common/EmptyResult.vue'
import { navigateTabs } from '@/components/common/tabNavigation'
import AddSubscriptionDialog from '@/components/podcast/AddSubscriptionDialog.vue'
import EpisodeShowNotes from '@/components/podcast/EpisodeShowNotes.vue'
import ImportReportDialog from '@/components/podcast/ImportReportDialog.vue'
import { useAppNotification } from '@/composables/useAppNotification'
import { usePodcastLater } from '@/composables/usePodcastLater'
import { usePodcastLibrary } from '@/composables/usePodcastLibrary'
import { usePodcastManager } from '@/composables/usePodcastManager'
import PodcastDetail from './PodcastDetail.vue'
import PodcastHistory from './PodcastHistory.vue'
import PodcastLibrary from './PodcastLibrary.vue'
import PodcastPlayer from './PodcastPlayer.vue'

const { t } = useI18n()
const notify = useAppNotification().notify
const later = usePodcastLater()

const {
  subscriptions,
  currentSub,
  episodes,
  episodesLoading,
  detailRefreshError,
  loading,
  searchQuery,
  statusFilter,
  visibleEpisodes,
  episodesLoadMoreTrigger,
  currentView,
  showAddDialog,
  refreshLoading,
  libraryRefreshLoading,
  showShowNotesDialog,
  currentShowNotesEpisode,
  showImportReport,
  importFailures,
  importAddedCount,
  retryUrl,
  currentPlaying,
  currentPlayingSubUrl,
  selectSubscription,
  retryDetailRefresh,
  goBack,
  openHistory,
  playLatestEpisode,
  playEpisode,
  episodeDomKey,
  openRecentUpdate,
  scrollToPlaying,
  openShowNotes,
  refreshSub,
  refreshLibrary,
  openAddDialog,
  confirmAddSubscription,
  handleImportResult,
  retryFailure,
  unsubscribe,
  formatMonth,
  formatDay,
} = usePodcastManager()
const { continueEntries, recentUpdates, errorTexts, loadHome, progressPercentOf, remainingTextOf } =
  usePodcastLibrary()

const homeErrorText = computed(() => errorTexts.value.home)

function retryHomeLoad() {
  void loadHome()
}

// ===== 视图调度：manager 的三视图之上叠加播放器视图 =====
type LocalView = 'library' | 'detail' | 'history' | 'player'
const localView = ref<LocalView>('library')
let viewBeforePlayer: LocalView = 'library'

// manager 的 currentView 只会是三视图之一（'library'|'detail'|'history'），
// 直接镜像；播放器视图由本组件独占管理
watch(currentView, view => {
  localView.value = view
})

/** 打开播放器视图：记录来路，返回时还原（详情/历史里的播放上下文不丢） */
function openPlayerView() {
  if (localView.value !== 'player') viewBeforePlayer = localView.value
  localView.value = 'player'
}

function backFromPlayer() {
  localView.value = viewBeforePlayer === 'player' ? 'library' : viewBeforePlayer
}

/** 历史视图返回资料库首页时顺手刷新首页区块（继续收听顺序可能已变化） */
function goBackFromView() {
  if (localView.value === 'player') {
    backFromPlayer()
    return
  }
  if (localView.value === 'history') {
    currentView.value = 'library'
    void loadHome()
    return
  }
  goBack()
}

// ===== 选择节目：只进入详情。问答必须由用户在详情里明确点击才带入简介；
// 选中节目本身不带走用户，也不触碰正在播放的会话 =====
function selectShow(sub: Parameters<typeof selectSubscription>[0]) {
  void selectSubscription(sub)
}

/**
 * 简介转纯文本（与 PodcastDetail 同口径）：块级标签先断行、去掉其余标签，再用
 * textarea 解码实体——它按纯文本解析，不会为简介里的图片发起请求。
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

/** 简介弹层当前单集的纯文本简介；未提供简介为空串，问答入口随之不可用。 */
const notesDescription = computed(() =>
  descriptionText(currentShowNotesEpisode.value?.description ?? '')
)

/**
 * 单集问答：只在用户明确点击时把真实单集标题与简介带入首页问答（openAsk 只预填
 * 不发送）。未提供简介就不进入问答；不伪造音频转写，也不打断播放。
 */
function askNotes() {
  const episode = currentShowNotesEpisode.value
  const description = notesDescription.value
  if (!episode || !description) return
  const show = episode.podcast_name || currentSub.value?.title || ''
  openAsk({
    title: t('desktop.pod.askEpisodeTitle', { episode: episode.title }),
    text: t('desktop.pod.askEpisodeText', { show, episode: episode.title, description }),
  })
}

/** 行内按钮各自响应 Enter；只有焦点在行本身时，Enter 才触发行的主操作。 */
function rowEnter(event: KeyboardEvent, action: () => void) {
  if (event.target !== event.currentTarget) return
  event.preventDefault()
  action()
}

// ===== 播放入口：统一走 manager.playEpisode（稳定 ID 链路），并打开播放器视图 =====
function playFromList(ep: PodcastEpisode) {
  showShowNotesDialog.value = false
  playEpisode(ep)
  openPlayerView()
}

function playLatestAndOpenPlayer() {
  playLatestEpisode()
  openPlayerView()
}

// ===== 首页 tab：最新节目 / 稍后听 / 播放历史 =====
const HOME_TABS = [
  { value: 'latest', label: 'desktop.pod.tabs.latest' },
  { value: 'later', label: 'desktop.pod.tabs.later' },
  { value: 'history', label: 'desktop.pod.tabs.history' },
] as const

const homeTab = ref<'latest' | 'later' | 'history'>('latest')

interface HomeEpisodeItem {
  key: string
  episode: PodcastEpisode
  showName: string
  durationText: string
  later: boolean
}

/** tab 数据源：最新节目（跨订阅最近更新）与稍后听书签；统一为展示行 */
const homeEpisodes = computed<HomeEpisodeItem[]>(() => {
  if (homeTab.value === 'later') {
    return later.entries.value.map(entry => {
      const episode = later.toEpisode(entry)
      return {
        key: entry.key,
        episode,
        showName: entry.podcastName,
        durationText: entry.duration ? formatDurationText(entry.duration) : '',
        later: true,
      }
    })
  }
  return recentUpdates.value.map(ep => ({
    key: episodeDomKey(ep),
    episode: ep,
    showName: ep.podcast_name,
    durationText: ep.duration ? formatDurationText(ep.duration) : '',
    later: later.isLater(ep),
  }))
})

/** RSS 时长串转「约 N 分钟」展示；解析失败原样展示 */
function formatDurationText(raw: string): string {
  const trimmed = raw.trim()
  if (!trimmed) return ''
  if (/^\d+$/.test(trimmed)) {
    return t('desktop.pod.minutes', { n: Math.max(1, Math.round(Number(trimmed) / 60)) })
  }
  const parts = trimmed.split(':').map(part => Number.parseInt(part, 10))
  if (parts.length === 0 || parts.length > 3 || parts.some(Number.isNaN)) return trimmed
  const [seconds, minutes = 0, hours = 0] = parts.reverse()
  return t('desktop.pod.minutes', {
    n: Math.max(1, hours * 60 + minutes + Math.round(seconds / 60)),
  })
}

function toggleLaterFor(item: HomeEpisodeItem) {
  const added = later.toggle(item.episode)
  notify(t(added ? 'desktop.pod.laterAdded' : 'desktop.pod.laterRemoved'), 'success')
}

/**
 * 首页单集行的主点击：沿用「最近更新入口」语义——按稳定订阅 ID 打开所属
 * 节目详情；找不到活跃订阅（已退订/未入库）退回直接播放。播放由行内按钮承接。
 */
function openHomeEpisode(item: HomeEpisodeItem) {
  openRecentUpdate(item.episode)
}

// ===== 页头标题 =====
const headingTitle = computed(() => {
  if (localView.value === 'library') return t('desktop.pod.title')
  if (localView.value === 'detail') return currentSub.value?.title || t('desktop.pod.title')
  if (localView.value === 'player') return t('desktop.pod.nowPlaying')
  return t('podcast.historyTitle')
})

// 稍后听书签可能尚未从本地存储读取完成：进入页面确保已加载（幂等）
void later.load()
</script>

<style scoped>
.podcast-manager {
  position: relative;
  height: 100%;
  overflow: hidden;
}

.pod-shell {
  height: 100%;
  display: flex;
  flex-direction: column;
}

/* ===== 页头 ===== */
.pod-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-shrink: 0;
  min-height: 62px;
  padding: 12px var(--page-gutter);
  border-bottom: 1px solid var(--border);
  background: var(--bg);
  flex-wrap: wrap;
}

.pod-head-title {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
}

.pod-heading {
  min-width: 0;
}

.pod-heading h1 {
  margin: 0;
  font-size: 21px;
  font-weight: 600;
  letter-spacing: -0.4px;
  line-height: 1.3;
  color: var(--text);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.pod-heading small {
  display: block;
  margin-top: 1px;
  color: var(--text-muted);
}

.pod-icon-btn {
  display: grid;
  place-items: center;
  width: 34px;
  height: 34px;
  flex-shrink: 0;
  color: var(--text-muted);
  background: transparent;
  border: none;
  border-radius: 9px;
  cursor: pointer;
  transition: background var(--motion-fast), color var(--motion-fast);
}

.pod-icon-btn:hover {
  background: var(--bg-elevated-2);
  color: var(--text);
}

.pod-head-actions {
  display: flex;
  align-items: center;
  gap: 8px;
}

.pod-head .search-box {
  gap: 8px;
  height: var(--toolbar-height);
  padding: 0 10px;
  border-radius: var(--toolbar-radius);
  min-width: 150px;
  max-width: 220px;
}

.pod-head .search-box:focus-within {
  border-color: var(--accent);
  box-shadow: 0 0 0 3px rgb(var(--accent-rgb) / 0.16);
}

.pod-head .search-box .console-input:focus {
  outline: none;
  box-shadow: none;
}

.search-box .console-input {
  height: 100%;
  min-height: 0;
  padding: 0;
}

.search-icon {
  color: var(--text-subtle);
  flex-shrink: 0;
}

/* ===== 按钮 ===== */
.pod-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  min-height: 34px;
  padding: 0 13px;
  font: inherit;
  font-size: 13px;
  border: 0;
  border-radius: 10px;
  cursor: pointer;
  color: var(--text);
  background: transparent;
  transition: background var(--motion-fast), color var(--motion-fast), border-color var(--motion-fast), filter var(--motion-fast);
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
  background: var(--accent-hover, var(--accent));
  color: var(--on-accent);
  filter: brightness(0.95);
}

.pod-btn.outline {
  border: 1px solid var(--border);
  background: var(--bg);
}

.pod-btn:disabled {
  opacity: 0.5;
  cursor: default;
}

.pod-btn:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.55);
  outline-offset: 1px;
}

/* ===== 内容区 ===== */
.pod-content {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  padding: 12px var(--page-gutter) 0;
  gap: 12px;
  overflow: hidden;
}

/* ===== 继续收听条 ===== */
.resume-strip {
  flex-shrink: 0;
}

.strip-head {
  margin-bottom: 8px;
}

.strip-title {
  font-size: 13px;
  font-weight: 600;
  color: var(--text);
  letter-spacing: 0.3px;
}

.strip-scroll {
  display: flex;
  gap: 10px;
  overflow-x: auto;
  padding-bottom: 6px;
}

.resume-card {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 290px;
  flex-shrink: 0;
  padding: 10px;
  text-align: left;
  font: inherit;
  color: inherit;
  background: var(--bg-elevated);
  border: 1px solid var(--border);
  border-radius: 12px;
  cursor: pointer;
  transition: border-color var(--motion-fast), background var(--motion-fast);
}

.resume-card:hover {
  border-color: rgb(var(--accent-rgb) / 0.55);
  background: var(--bg-elevated-2);
}

.resume-card:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.55);
  outline-offset: 1px;
}

.card-cover {
  position: relative;
  display: grid;
  place-items: center;
  width: 46px;
  height: 46px;
  flex-shrink: 0;
  border-radius: 9px;
  overflow: hidden;
  background: var(--bg-elevated-2);
}

.card-cover img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.cover-fallback {
  font-size: 17px;
  opacity: 0.7;
}

.card-body {
  display: flex;
  flex-direction: column;
  gap: 3px;
  flex: 1;
  min-width: 0;
}

.card-episode-title {
  font-size: 12px;
  font-weight: 600;
  color: var(--text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.card-show-name {
  font-size: 11px;
  color: var(--text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.card-progress {
  display: flex;
  align-items: center;
  gap: 8px;
}

.mini-progress {
  position: relative;
  flex: 1;
  height: 3px;
  border-radius: 2px;
  background: rgb(var(--text-rgb) / 0.14);
  overflow: hidden;
}

.mini-progress-fill {
  position: absolute;
  inset: 0 auto 0 0;
  background: linear-gradient(90deg, var(--accent), var(--accent-hover, var(--accent)));
}

.card-remaining {
  flex-shrink: 0;
  font-size: 10px;
  font-family: var(--jedi-font-mono);
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

.card-play {
  flex-shrink: 0;
  width: 22px;
  height: 22px;
  display: grid;
  place-items: center;
  border-radius: 50%;
  font-size: 10px;
  color: var(--accent);
  background: rgb(var(--accent-rgb) / 0.12);
}

/* ===== 区块错误横幅 ===== */
.home-error {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-shrink: 0;
  padding: 8px 12px;
  border: 1px solid rgb(var(--danger-rgb, 219 59 75) / 0.5);
  border-radius: 10px;
  background: rgb(var(--danger-rgb, 219 59 75) / 0.08);
}

.home-error-text {
  flex: 1;
  min-width: 0;
  font-size: 12px;
  color: var(--text);
}

/* ===== tab 区（列表区：head + 列表占满剩余空间） ===== */
.list-zone {
  flex: 1 1 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.list-head {
  flex-shrink: 0;
  display: flex;
  align-items: flex-end;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
  border-bottom: 1px solid var(--border);
}

/* 今日摘要入口（设计稿 tabs 行右侧的链接）：文字底边与 tab 对齐 */
.digest-link {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  margin-bottom: 7px;
  padding: 4px 8px;
  border-radius: 8px;
  color: var(--accent);
  font-size: 13px;
  text-decoration: none;
  transition: background var(--motion-fast);
}

.digest-link:hover {
  background: rgb(var(--accent-rgb) / 0.08);
}

.digest-link:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.55);
  outline-offset: 2px;
}

.tabs {
  display: flex;
  gap: 22px;
}

.tab {
  padding: 0 2px 9px;
  font: inherit;
  font-size: 13px;
  font-weight: 500;
  color: var(--text-muted);
  background: transparent;
  border: 0;
  border-bottom: 2px solid transparent;
  border-radius: 0;
  cursor: pointer;
  transition: color var(--motion-fast), border-color var(--motion-fast);
}

.tab:hover {
  color: var(--accent);
  background: transparent;
}

.tab.selected {
  color: var(--accent);
  background: transparent;
  border-bottom-color: var(--accent);
  font-weight: 600;
}

.tab:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.55);
  outline-offset: 3px;
}

.tab-history {
  flex: 1;
  min-height: 0;
  overflow: hidden;
  margin: 0 -22px;
  padding: 0 22px;
}

/* ===== 最新节目 / 稍后听列表（设计稿 .item 行） ===== */
.episode-list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding-bottom: 14px;
}

.episode-row {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 12px 6px;
  min-height: 66px;
  border-bottom: 1px solid var(--border);
  cursor: pointer;
  transition: background var(--motion-fast);
}

.episode-row:last-child {
  border-bottom: 0;
}

.episode-row:hover {
  background: var(--bg-elevated);
}

.episode-row:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.55);
  outline-offset: -2px;
}

.row-cover {
  display: grid;
  place-items: center;
  width: 50px;
  height: 50px;
  flex-shrink: 0;
  border-radius: 10px;
  overflow: hidden;
  background: var(--bg-elevated-2);
  border: 1px solid var(--border);
}

.row-cover img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.row-body {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.row-title {
  font-size: 14px;
  font-weight: 600;
  color: var(--text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.row-sub {
  color: var(--text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.later-btn {
  width: 32px;
  height: 32px;
  display: grid;
  place-items: center;
  flex-shrink: 0;
  color: var(--text-muted);
  background: transparent;
  border: 0;
  border-radius: 9px;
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

.play-btn {
  width: 32px;
  height: 32px;
  display: grid;
  place-items: center;
  flex-shrink: 0;
  color: var(--accent);
  background: rgb(var(--accent-rgb) / 0.12);
  border: 0;
  border-radius: 9px;
  cursor: pointer;
  transition: background var(--motion-fast), color var(--motion-fast);
}

.play-btn:hover {
  background: rgb(var(--accent-rgb) / 0.2);
}

.play-btn:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.55);
}

.list-empty {
  display: block;
  padding: 16px 6px;
  color: var(--text-muted);
}

/* ===== 节目简介弹层 ===== */
.show-notes-container {
  background: var(--bg);
  color: var(--text);
  overflow-wrap: anywhere;
}

.notes-header {
  max-height: 46vh;
  overflow-y: auto;
  background: var(--bg-elevated);
  border-bottom: 1px solid var(--border);
}

.notes-header-content {
  display: flex;
  align-items: center;
  max-width: 960px;
  margin: 0 auto;
  padding: 22px 24px;
}
.notes-info { flex: 1; min-width: 0; }
.notes-actions { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 12px; }
.notes-close { align-self: flex-start; margin-left: 12px; }
.notes-summary { white-space: pre-wrap; line-height: 1.8; }

.notes-cover {
  width: 96px;
  height: 96px;
  border-radius: 12px;
  overflow: hidden;
  background: var(--bg-elevated-2);
  border: 1px solid var(--border);
  display: grid;
  place-items: center;
}

.notes-cover-image {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.notes-cover-fallback {
  font-size: 40px;
  opacity: 0.5;
}

.notes-title {
  margin: 0 0 10px;
  font-size: 20px;
  font-weight: 700;
  color: var(--text);
}

.notes-meta {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
  font-size: 11px;
  color: var(--text-muted);
}

.meta-podcast {
  color: var(--accent);
}

.meta-separator {
  color: var(--text-subtle);
}

.meta-date,
.meta-duration {
  color: var(--text-subtle);
}

.mono {
  font-family: var(--jedi-font-mono);
}

.notes-body {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
}

.notes-content {
  max-width: 960px;
  margin: 0 auto;
  width: 100%;
}

.spinning {
  animation: pod-spin 1s linear infinite;
  display: inline-block;
}

@keyframes pod-spin {
  to {
    transform: rotate(360deg);
  }
}

@media (prefers-reduced-motion: reduce) {
  .spinning {
    animation: none;
  }
}

/* ===== 小窗适配 ===== */
@media (max-width: 700px) {
  .pod-head {
    padding: 8px 12px;
  }

  .pod-content {
    padding: 10px 12px 0;
  }

  .search-box {
    max-width: none;
    flex: 1;
  }

  .pod-head-actions {
    width: 100%;
  }

  .tab-history {
    margin: 0 -12px;
    padding: 0 12px;
  }

  .episode-row {
    flex-wrap: wrap;
  }

  .row-body {
    flex: 1 1 140px;
  }
}
</style>
