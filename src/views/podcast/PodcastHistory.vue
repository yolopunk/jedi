<template>
  <div class="history-view d-flex flex-column overflow-hidden h-100">
    <!-- 工具行：跨节目搜索 + 清空历史（含保留进度的说明确认） -->
    <div class="history-toolbar flex-shrink-0">
      <div class="input-wrapper">
        <svg class="search-icon" aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M17 10A7 7 0 1 1 3 10A7 7 0 1 1 17 10M15 15L21 21" /></svg>
        <input
          v-model="historyQuery"
          type="text"
          class="console-input"
          :placeholder="$t('podcast.historySearchPlaceholder')"
          :aria-label="$t('podcast.historySearchPlaceholder')"
          @keydown.enter.prevent="submitHistorySearch"
        />
      </div>
      <button
        type="button"
        class="pod-btn outline danger"
        :disabled="!historyEntries.length"
        @click="showClearDialog = true"
      >
        {{ $t('podcast.clearHistory') }}
      </button>
    </div>
    <small class="history-sub flex-shrink-0">{{ $t('desktop.pod.historySubtitle') }}</small>

    <!-- 数据库/查询失败横幅：保留已加载数据，允许重试（AC-15） -->
    <div v-if="historyErrorText" class="history-error" role="alert">
      <span class="error-text">{{ historyErrorText }}</span>
      <button type="button" class="pod-btn outline" @click="submitHistorySearch">
        {{ $t('podcast.retry') }}
      </button>
    </div>

    <!-- 历史列表 -->
    <div class="history-list console-scroll flex-grow-1">
      <div v-if="historyLoading && !historyEntries.length" class="history-empty">
        <div class="empty-icon" aria-hidden="true">◇</div>
        <div class="empty-text">{{ $t('common.loading') }}</div>
      </div>

      <template v-else-if="historyEntries.length">
        <div
          v-for="entry in historyEntries"
          :key="entry.episode.id || entry.episode.audio_url"
          class="history-row"
          :class="{ cancelled: entry.subscription_status !== 'active' }"
        >
          <button
            type="button"
            class="row-main"
            :title="entry.episode.audio_url ? $t('podcast.play') : $t('podcast.unplayableHint')"
            @click="$emit('play', entry.episode)"
          >
            <span class="row-cover">
              <img v-if="entry.episode.image_url" :src="entry.episode.image_url" alt="" loading="lazy" />
              <span v-else class="cover-fallback" aria-hidden="true">📻</span>
            </span>
            <span class="row-body">
              <span class="row-title">{{ entry.episode.title }}</span>
              <span class="row-show">{{ entry.subscription_title }}</span>
              <span class="row-meta">
                <span class="row-date">{{ formatRelativeDate(entry.last_played_at) }}</span>
                <span class="status-chip" :class="`status-${entry.status}`">
                  {{ statusLabel(entry.status) }}
                </span>
                <span v-if="!entry.episode.audio_url" class="status-chip status-unplayable">
                  {{ $t('podcast.unplayable') }}
                </span>
              </span>
              <span class="row-progress">
                <span class="mini-progress">
                  <span
                    class="mini-progress-fill"
                    :style="{ width: `${progressPercentOf(entry.episode) ?? 0}%` }"
                  />
                </span>
                <span class="row-remaining">
                  {{ remainingTextOf(entry.episode) || $t('podcast.unknownDuration') }}
                </span>
              </span>
            </span>
          </button>
          <button
            type="button"
            class="row-action"
            :class="{ armed: armedId === (entry.episode.id || entry.episode.audio_url) }"
            :aria-label="armedId === (entry.episode.id || entry.episode.audio_url)
              ? $t('podcast.confirmRemoveHistory')
              : $t('podcast.removeHistory')"
            :title="armedId === (entry.episode.id || entry.episode.audio_url)
              ? $t('podcast.confirmRemoveHistory')
              : $t('podcast.removeHistory')"
            @click="onRemoveEntry(entry)"
          >
            {{ armedId === (entry.episode.id || entry.episode.audio_url) ? '✓' : '✕' }}
          </button>
        </div>

        <div v-if="historyEntries.length < historyTotal" class="load-more-row">
          <button type="button" class="pod-btn outline" :disabled="historyLoading" @click="loadMoreHistory">
            {{ $t('podcast.loadMoreHistory') }}
          </button>
        </div>
      </template>

      <!-- 空态：无历史 / 搜索无结果 -->
      <div v-else class="history-empty">
        <div class="empty-icon" aria-hidden="true">◇</div>
        <div class="empty-text">
          {{ historyQuery ? $t('podcast.historyNoResults') : $t('podcast.historyEmpty') }}
        </div>
      </div>
    </div>

    <!-- 清空历史确认：说明「清会话、保留进度」的区别（§3.1） -->
    <v-dialog v-model="showClearDialog" max-width="460">
      <div class="clear-dialog">
        <h3 class="clear-title">{{ $t('podcast.clearHistoryTitle') }}</h3>
        <p class="clear-body">{{ $t('podcast.clearHistoryBody') }}</p>
        <div class="clear-actions">
          <button type="button" class="pod-btn outline" @click="showClearDialog = false">
            {{ $t('common.cancel') }}
          </button>
          <button type="button" class="pod-btn danger-solid" @click="confirmClearHistory">
            {{ $t('podcast.clearHistoryConfirm') }}
          </button>
        </div>
      </div>
    </v-dialog>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import type { PodcastEpisode, PodcastHistoryEntry } from '@/api/podcast'
import { useAppNotification } from '@/composables/useAppNotification'
import { usePodcastLibrary } from '@/composables/usePodcastLibrary'
import { useTwoStepConfirm } from '@/composables/useTwoStepConfirm'

defineEmits<(e: 'play', ep: PodcastEpisode) => void>()

const { t } = useI18n()
const library = usePodcastLibrary()
const { notify } = useAppNotification()
const { armedId, arm, disarm } = useTwoStepConfirm()

const {
  historyEntries,
  historyTotal,
  historyQuery,
  historyLoading,
  errorTexts,
  loadHistory,
  loadMoreHistory,
  submitHistorySearch,
  removeEpisodeHistory,
  clearHistory,
  formatRelativeDate,
  progressPercentOf,
  remainingTextOf,
} = library

const showClearDialog = ref(false)
const historyErrorText = computed(() => errorTexts.value.history)

function statusLabel(status: string): string {
  if (status === 'finished') return t('podcast.statusFinished')
  if (status === 'in_progress') return t('podcast.statusInProgress')
  return t('podcast.statusUnplayed')
}

/** 移除单条历史：两步确认（进度保留、会话删除）；已移除的历史不因旧事件复活（AC-12） */
function onRemoveEntry(entry: PodcastHistoryEntry) {
  const id = entry.episode.id || entry.episode.audio_url
  if (!arm(id)) return
  removeEpisodeHistory(entry.episode)
  disarm()
  notify(t('podcast.historyRemoved'), 'success')
}

function confirmClearHistory() {
  showClearDialog.value = false
  clearHistory()
  notify(t('podcast.historyCleared'), 'success')
}

onMounted(() => {
  if (!historyEntries.value.length) {
    void loadHistory()
  }
})
</script>

<style scoped>
.history-view {
  height: 100%;
}

.pod-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  min-height: 34px;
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

.pod-btn.outline {
  border: 1px solid var(--border);
  background: var(--bg);
}

.pod-btn.outline:hover {
  background: rgb(var(--accent-rgb) / 0.1);
  color: var(--accent);
}

.pod-btn.outline.danger {
  color: var(--danger);
}

.pod-btn.outline.danger:hover {
  color: var(--danger);
  border-color: rgb(var(--danger-rgb, 219 59 75) / 0.6);
  background: rgb(var(--danger-rgb, 219 59 75) / 0.08);
}

.pod-btn.danger-solid {
  background: var(--danger);
  color: #fff;
  font-weight: 600;
}

.pod-btn.danger-solid:hover {
  filter: brightness(0.92);
}

.pod-btn:disabled {
  opacity: 0.5;
  cursor: default;
}

.pod-btn:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.55);
  outline-offset: 1px;
}

.history-toolbar {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 14px 22px 0;
}

.history-toolbar .input-wrapper {
  flex: 1;
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 6px 10px;
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: 10px;
}

.search-icon {
  color: var(--text-subtle);
  flex-shrink: 0;
}

.history-sub {
  padding: 6px 24px 0;
  color: var(--text-muted);
}

.history-error {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-shrink: 0;
  margin: 10px 22px 0;
  padding: 8px 12px;
  border: 1px solid rgb(var(--danger-rgb, 219 59 75) / 0.5);
  border-radius: 10px;
  background: rgb(var(--danger-rgb, 219 59 75) / 0.08);
}

.error-text {
  flex: 1;
  min-width: 0;
  font-size: 12px;
  color: var(--text);
}

.history-list {
  padding: 10px 22px 20px;
}

.history-row {
  display: flex;
  align-items: stretch;
  gap: 8px;
  padding: 4px 0;
  border-bottom: 1px solid var(--border);
}

.history-row:last-child {
  border-bottom: 0;
}

.history-row.cancelled .row-show {
  opacity: 0.75;
}

.row-main {
  display: flex;
  align-items: center;
  gap: 14px;
  flex: 1;
  min-width: 0;
  padding: 9px 6px;
  text-align: left;
  background: transparent;
  border: none;
  border-radius: 10px;
  cursor: pointer;
  color: inherit;
}

.row-main:hover {
  background: var(--bg-elevated);
}

.row-main:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.55);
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

.cover-fallback {
  font-size: 18px;
  opacity: 0.7;
}

.row-body {
  display: flex;
  flex-direction: column;
  gap: 3px;
  flex: 1;
  min-width: 0;
}

.row-title {
  font-size: 14px;
  font-weight: 600;
  color: var(--text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.row-show {
  font-size: 12px;
  color: var(--text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.row-meta {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  flex-wrap: wrap;
}

.row-date {
  font-size: 11px;
  color: var(--text-muted);
  flex-shrink: 0;
}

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

.status-chip.status-unplayable {
  color: var(--warning, #a46704);
  background: rgb(var(--warning-rgb, 164 103 4) / 0.14);
}

.row-progress {
  display: flex;
  align-items: center;
  gap: 8px;
}

.mini-progress {
  position: relative;
  flex: 1;
  max-width: 180px;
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

.row-remaining {
  flex-shrink: 0;
  font-size: 10px;
  font-family: var(--jedi-font-mono);
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

.row-action {
  align-self: center;
  width: 28px;
  height: 28px;
  flex-shrink: 0;
  display: grid;
  place-items: center;
  font-size: 11px;
  color: var(--text-muted);
  background: transparent;
  border: 1px solid var(--border);
  border-radius: 8px;
  cursor: pointer;
  transition: color var(--motion-fast), border-color var(--motion-fast), background var(--motion-fast);
}

.row-action:hover {
  color: var(--danger, #db3b4b);
  border-color: rgb(var(--danger-rgb, 219 59 75) / 0.6);
}

.row-action.armed {
  color: #fff;
  background: var(--danger, #db3b4b);
  border-color: var(--danger, #db3b4b);
}

.row-action:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.55);
}

.load-more-row {
  display: flex;
  justify-content: center;
  padding: 14px 0 4px;
}

.history-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 48px 0;
}

.empty-icon {
  font-size: 26px;
  color: var(--text-subtle);
}

.empty-text {
  font-size: 13px;
  color: var(--text-muted);
}

.clear-dialog {
  padding: 20px;
  background: var(--surface-raised, var(--bg-elevated));
  border: 1px solid var(--border-strong, var(--border));
  border-radius: 14px;
}

.clear-title {
  margin: 0 0 10px;
  font-size: 15px;
  font-weight: 600;
  color: var(--text);
}

.clear-body {
  margin: 0 0 16px;
  font-size: 12.5px;
  line-height: 1.6;
  color: var(--text-muted);
}

.clear-actions {
  display: flex;
  justify-content: flex-end;
  gap: 10px;
}

@media (max-width: 560px) {
  .history-toolbar,
  .history-list {
    padding-inline: 14px;
  }
}
</style>
