<template>
  <div class="podcast-manager scifi-page">
    <div class="content-wrapper">
      <!-- Main Content -->
      <div class="main-content d-flex flex-column h-100 overflow-hidden">

        <!-- Page Header: aligned with chat/hosts page header tokens -->
        <div class="podcast-header">
          <div class="header-logo">
            <template v-if="currentView === 'detail'">
              <button
                type="button"
                class="header-back-btn"
                :aria-label="$t('common.back')"
                :title="$t('common.back')"
                @click="goBack"
              >
                <v-icon :icon="mdiArrowLeft" size="18" aria-hidden="true" />
              </button>
              <span class="header-title">{{ currentSub?.title || $t('common.back') }}</span>
            </template>
            <template v-else-if="currentView === 'history'">
              <button
                type="button"
                class="header-back-btn"
                :aria-label="$t('common.back')"
                :title="$t('common.back')"
                @click="goBackFromHistory"
              >
                <v-icon :icon="mdiArrowLeft" size="18" aria-hidden="true" />
              </button>
              <span class="header-title">{{ $t('podcast.historyTitle') }}</span>
            </template>
            <template v-else>
              <v-icon :icon="mdiPodcast" size="18" aria-hidden="true" />
              <span class="header-title">{{ $t('sidebar.podcast') }}</span>
            </template>
          </div>

          <div v-if="currentView === 'library'" class="header-actions">
            <div class="input-wrapper">
              <v-icon :icon="mdiMagnify" size="16" class="search-icon" aria-hidden="true" />
              <input
                v-model="searchQuery"
                type="text"
                class="console-input"
                :placeholder="$t('common.search')"
                :aria-label="$t('common.search')"
              />
            </div>
            <button
              type="button"
              class="console-btn icon-only"
              :disabled="libraryRefreshLoading"
              :title="$t('common.refresh')"
              :aria-label="$t('common.refresh')"
              @click="refreshLibrary"
            >
              <span class="btn-icon" :class="{ spinning: libraryRefreshLoading }">↻</span>
            </button>
            <button
              type="button"
              class="console-btn icon-only"
              :title="$t('podcast.historyTitle')"
              :aria-label="$t('podcast.historyTitle')"
              @click="openHistory"
            >
              <v-icon :icon="mdiHistory" size="16" aria-hidden="true" />
            </button>
            <button type="button" class="header-primary-btn" @click="openAddDialog">
              <v-icon :icon="mdiPlus" size="16" aria-hidden="true" />
              <span>{{ $t('podcast.addSubscription') }}</span>
            </button>
          </div>
        </div>

        <!-- Content Area -->
        <div class="main-content-area">
          <template v-if="currentView === 'library'">
            <!-- 首页：继续收听 + 最近更新（§3.5）；空态由区块自身隐藏 -->
            <div v-if="continueEntries.length || recentUpdates.length" class="home-sections console-scroll">
              <section
                v-if="continueEntries.length"
                class="home-section"
                :aria-label="$t('podcast.continueListening')"
              >
                <div class="section-head">
                  <span class="section-title">{{ $t('podcast.continueListening') }}</span>
                </div>
                <div class="section-scroll">
                  <button
                    v-for="entry in continueEntries"
                    :key="episodeDomKey(entry.episode)"
                    type="button"
                    class="continue-card"
                    :title="$t('podcast.play')"
                    @click="playEpisode(entry.episode)"
                  >
                    <span class="card-cover">
                      <img
                        v-if="entry.episode.image_url"
                        :src="entry.episode.image_url"
                        alt=""
                        loading="lazy"
                      />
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

              <section
                v-if="recentUpdates.length"
                class="home-section"
                :aria-label="$t('podcast.recentUpdates')"
              >
                <div class="section-head">
                  <span class="section-title">{{ $t('podcast.recentUpdates') }}</span>
                </div>
                <div class="section-scroll">
                  <button
                    v-for="ep in recentUpdates"
                    :key="episodeDomKey(ep)"
                    type="button"
                    class="continue-card recent-card"
                    :title="ep.podcast_name"
                    @click="openRecentUpdate(ep)"
                  >
                    <span class="card-cover">
                      <img v-if="ep.image_url" :src="ep.image_url" alt="" loading="lazy" />
                      <span v-else class="cover-fallback" aria-hidden="true">📻</span>
                      <span class="new-badge">{{ $t('podcast.newBadge') }}</span>
                    </span>
                    <span class="card-body">
                      <span class="card-episode-title">{{ ep.title }}</span>
                      <span class="card-show-name">{{ ep.podcast_name }}</span>
                      <span class="card-remaining">{{ ep.duration || '' }}</span>
                    </span>
                    <span class="card-play" aria-hidden="true">›</span>
                  </button>
                </div>
              </section>
            </div>

            <!-- 资料库加载 / 数据库错误反馈（迁移失败明确提示，允许重试） -->
            <div v-if="homeErrorText" class="home-error" role="alert">
              <span class="home-error-text">{{ homeErrorText }}</span>
              <button type="button" class="console-btn" @click="retryHomeLoad">
                <span class="btn-text">{{ $t('podcast.retry') }}</span>
              </button>
            </div>

            <PodcastLibrary
              :subscriptions="subscriptions"
              :search-query="searchQuery"
              :loading="loading"
              :current-playing="currentPlaying"
              :current-playing-sub-url="currentPlayingSubUrl"
              @select="selectSubscription"
              @add="openAddDialog"
            />
          </template>

          <PodcastDetail
            v-else-if="currentView === 'detail' && currentSub"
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
            @play-episode="playEpisode"
            @play-latest="playLatestEpisode"
            @show-notes="openShowNotes"
            @refresh="refreshSub(currentSub)"
            @retry-refresh="retryDetailRefresh"
            @unsubscribe="unsubscribe(currentSub)"
            @scroll-to-playing="scrollToPlaying"
          />

          <PodcastHistory v-else-if="currentView === 'history'" @play="playEpisode" />
        </div>
      </div>
    </div>

    <!-- Add Subscription Dialog (paste link / OPML) -->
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
      persistent
      class="show-notes-dialog"
      transition="dialog-bottom-transition"
    >
      <div
        v-if="currentShowNotesEpisode"
        class="position-relative d-flex flex-column fill-height w-100 overflow-hidden show-notes-container"
      >
        <!-- Fixed Top Bar -->
        <div class="notes-header-bar position-absolute top-0 right-0 w-100 d-flex justify-end pa-4" style="z-index: 20;">
          <button class="console-btn icon-only" @click="showShowNotesDialog = false">
            <span class="btn-icon">✕</span>
          </button>
        </div>

        <!-- Header Area -->
        <div class="notes-header flex-shrink-0 position-relative" style="z-index: 10;">
          <div class="d-flex align-end px-6 pt-12 pb-4 notes-header-content">
            <div class="notes-cover mr-4 flex-shrink-0">
              <v-img
                :src="currentShowNotesEpisode.image_url || currentSub?.image_url"
                width="120"
                height="120"
                cover
                class="notes-cover-image"
              ></v-img>
            </div>

            <div class="flex-grow-1 pb-1">
              <h2 class="notes-title">[ {{ currentShowNotesEpisode.title }} ]</h2>

              <div class="notes-meta">
                <span class="meta-podcast">{{ currentShowNotesEpisode.podcast_name || currentSub?.title }}</span>
                <span class="meta-separator">|</span>
                <span class="meta-date">{{ formatMonth(currentShowNotesEpisode.pub_date) }} {{ formatDay(currentShowNotesEpisode.pub_date) }}</span>
                <span class="meta-separator">|</span>
                <span class="meta-duration">{{ currentShowNotesEpisode.duration }}</span>
              </div>

              <div class="d-flex align-center mt-3">
                <button class="console-btn" @click="showShowNotesDialog = false">
                  <span class="btn-icon">◀</span>
                  <span class="btn-text">{{ $t('common.back') }}</span>
                </button>
                <button class="console-btn primary ml-2" @click="playEpisode(currentShowNotesEpisode)">
                  <span class="btn-icon">▶</span>
                  <span class="btn-text">{{ $t('podcast.play') }}</span>
                </button>
              </div>
            </div>
          </div>
        </div>

        <!-- Scrollable Content -->
        <div class="notes-body flex-grow-1 console-scroll" style="z-index: 10;">
          <div class="notes-content px-6 pt-4 pb-10">
            <EpisodeShowNotes :content="currentShowNotesEpisode.show_notes" />
          </div>
        </div>
      </div>
    </v-dialog>

    <AppNotification />
  </div>
</template>

<script setup lang="ts">
import { mdiArrowLeft, mdiHistory, mdiMagnify, mdiPlus, mdiPodcast } from '@mdi/js'
import { computed } from 'vue'
import AppNotification from '@/components/common/AppNotification.vue'
import AddSubscriptionDialog from '@/components/podcast/AddSubscriptionDialog.vue'
import EpisodeShowNotes from '@/components/podcast/EpisodeShowNotes.vue'
import ImportReportDialog from '@/components/podcast/ImportReportDialog.vue'
import { usePodcastLibrary } from '@/composables/usePodcastLibrary'
import { usePodcastManager } from '@/composables/usePodcastManager'
import PodcastDetail from './PodcastDetail.vue'
import PodcastHistory from './PodcastHistory.vue'
import PodcastLibrary from './PodcastLibrary.vue'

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

/** 历史视图返回资料库首页时顺手刷新首页区块（继续收听顺序可能已变化） */
function goBackFromHistory() {
  currentView.value = 'library'
  void loadHome()
}
</script>

<style scoped>
.podcast-manager {
  position: relative;
  height: 100%;
  overflow: hidden;
}

.search-icon {
  color: var(--text-subtle);
  margin-right: 8px;
  flex-shrink: 0;
}

.content-wrapper {
  position: relative;
  z-index: 2;
  height: 100%;
  display: flex;
  flex-direction: column;
}

.main-content {
  height: 100%;
}

.main-content-area {
  flex: 1;
  overflow: hidden;
  display: flex;
  flex-direction: column;
}

/* Page header: aligned with chat/hosts page header tokens */
.podcast-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-shrink: 0;
  min-height: 60px;
  padding: 12px 24px;
  background: var(--bg);
  border-bottom: 1px solid var(--border);
}

.podcast-header .header-logo {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
  color: var(--text);
}

.podcast-header .header-title {
  font-size: 15px;
  font-weight: 600;
  font-family: var(--jedi-font-ui);
  color: var(--text);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.header-back-btn {
  display: grid;
  place-items: center;
  width: 32px;
  height: 32px;
  flex-shrink: 0;
  color: var(--text-muted);
  background: transparent;
  border: none;
  border-radius: 8px;
  cursor: pointer;
  transition: background var(--motion-fast), color var(--motion-fast);
}

.header-back-btn:hover {
  background: var(--bg-elevated-2);
  color: var(--text);
}

.header-actions {
  display: flex;
  align-items: center;
  gap: 10px;
}

.header-primary-btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-height: 32px;
  padding: 0 14px;
  font-size: 13px;
  font-weight: 500;
  font-family: var(--jedi-font-ui);
  color: var(--on-accent);
  background: var(--accent);
  border: 1px solid var(--accent);
  border-radius: 8px;
  cursor: pointer;
  transition: background var(--motion-fast), border-color var(--motion-fast);
}

.header-primary-btn:hover {
  background: var(--accent-hover);
  border-color: var(--accent-hover);
}

/* 首页：继续收听 / 最近更新 */
.home-sections {
  flex-shrink: 0;
  padding: 14px 24px 2px;
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.home-section .section-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  margin-bottom: 8px;
}

.section-title {
  font-size: 13px;
  font-weight: 600;
  font-family: var(--jedi-font-ui);
  color: var(--text);
  letter-spacing: 0.4px;
}

.section-scroll {
  display: flex;
  gap: 10px;
  overflow-x: auto;
  padding-bottom: 6px;
}

.continue-card {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 300px;
  flex-shrink: 0;
  padding: 10px;
  text-align: left;
  background: var(--bg-elevated);
  border: 1px solid var(--border);
  border-radius: 10px;
  cursor: pointer;
  transition: border-color var(--motion-fast), background var(--motion-fast);
}

.continue-card:hover {
  border-color: var(--accent);
  background: var(--bg-elevated-2);
}

.continue-card:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.55);
  outline-offset: 1px;
}

.card-cover {
  position: relative;
  display: grid;
  place-items: center;
  width: 48px;
  height: 48px;
  flex-shrink: 0;
  border-radius: 8px;
  overflow: hidden;
  background: var(--bg-elevated-2);
}

.card-cover img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.cover-fallback {
  font-size: 18px;
  opacity: 0.7;
}

.new-badge {
  position: absolute;
  top: 2px;
  left: 2px;
  padding: 1px 5px;
  font-size: 9px;
  font-weight: 700;
  color: var(--on-accent);
  background: var(--accent);
  border-radius: 6px;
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
  background: linear-gradient(90deg, var(--accent), var(--accent-hover));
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

/* 资料库加载/数据库错误横幅 */
.home-error {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-shrink: 0;
  margin: 8px 24px 0;
  padding: 8px 12px;
  border: 1px solid rgb(var(--danger-rgb, 211 47 47) / 0.5);
  border-radius: 8px;
  background: rgb(var(--danger-rgb, 211 47 47) / 0.08);
}

.home-error-text {
  flex: 1;
  min-width: 0;
  font-size: 12px;
  color: var(--text);
}

/* Dialogs */
</style>
