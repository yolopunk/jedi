<template>
  <div class="player-view console-scroll">
    <!-- 未在播放：安静空态（播放器视图只在有在播节目时由调度打开） -->
    <div v-if="!currentPlaying" class="player-empty box">
      <p>{{ t('desktop.pod.nowPlayingSub') }}</p>
      <button type="button" class="pod-btn outline" @click="$emit('back')">
        <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M10 5L3 12 10 19M3 12H21" /></svg>
        <span>{{ t('desktop.pod.backToPodcasts') }}</span>
      </button>
    </div>

    <template v-else>
      <!-- 续播安全位置提示（保存位置超出音频实际长度） -->
      <div v-if="resumeNoticeText" class="resume-notice" role="status">
        {{ resumeNoticeText }}
        <button type="button" class="notice-close" :aria-label="$t('common.close')" @click="clearPlaybackError">
          ✕
        </button>
      </div>

      <!-- 主播放盒：封面 + 标题 + 进度 + 控制 -->
      <div class="now-box">
        <span class="now-cover">
          <img
            v-if="currentPlaying.image_url"
            :src="currentPlaying.image_url"
            alt=""
          />
          <span v-else class="now-cover-fallback" aria-hidden="true">📻</span>
        </span>
        <div class="now-body">
          <small class="now-show">{{ currentPlaying.podcast_name }}</small>
          <h2 class="now-title">{{ currentPlaying.title }}</h2>

          <!-- seek：拖动预览，松手提交（避免连续 seek 打断会话检查点节流） -->
          <input
            class="seek-range"
            type="range"
            min="0"
            :max="seekMax"
            step="1"
            :disabled="!hasDuration"
            :value="sliderSeconds"
            :aria-label="t('desktop.pod.seekSlider')"
            aria-valuemin="0"
            :aria-valuemax="seekMax"
            :aria-valuenow="Math.round(displaySeconds) || 0"
            :aria-valuetext="`${formatTime(displaySeconds)} / ${formatTime(duration)}`"
            @pointerdown="onScrubStart"
            @input="onScrubInput"
            @change="onScrubCommit"
            @pointercancel="onScrubCancel"
            @keydown.left.prevent="seek(-5)"
            @keydown.right.prevent="seek(5)"
          />
          <div class="time-row mono">
            <span>{{ formatTime(displaySeconds) }}</span>
            <span class="buffered-note">{{ bufferedText }}</span>
            <span>{{ formatTime(duration) }}</span>
          </div>

          <div class="transport-row">
            <button
              type="button"
              class="pod-btn outline"
              :aria-label="t('desktop.pod.back15')"
              :title="t('desktop.pod.back15')"
              @click="seek(-15)"
            >
              −15 {{ t('desktop.pod.secondsUnit') }}
            </button>
            <button
              type="button"
              class="pod-btn primary play-btn"
              :aria-label="isPaused ? t('podcast.play') : t('podcast.pause')"
              :title="isPaused ? t('podcast.play') : t('podcast.pause')"
              @click="togglePlay"
            >
              <svg v-if="isPaused" aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M6 4L20 12 6 20Z" /></svg>
              <svg v-else aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M8 5V19M16 5V19" /></svg>
              <span>{{ isPaused ? t('podcast.play') : t('podcast.pause') }}</span>
            </button>
            <button
              type="button"
              class="pod-btn outline"
              :aria-label="t('desktop.pod.forward30')"
              :title="t('desktop.pod.forward30')"
              @click="seek(30)"
            >
              +30 {{ t('desktop.pod.secondsUnit') }}
            </button>
            <button
              type="button"
              class="pod-btn ghost rate-btn"
              :aria-label="t('podcast.playbackRate')"
              :title="t('podcast.playbackRate')"
              @click="cycleRate"
            >
              {{ rateLabel }}
            </button>
          </div>

          <!-- 音量（图标 + 滑杆；状态跨会话持久化由 useAudioPlayer 负责） -->
          <div class="volume-row">
            <button
              type="button"
              class="pod-btn ghost vol-btn"
              :title="volumeTitle"
              :aria-label="volumeTitle"
              @click="toggleMute"
            >
              <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M4 9H7L12 4V20L7 15H4ZM16 9C17.5 10.5 17.5 13.5 16 15M18.5 6.5C21.5 9.5 21.5 14.5 18.5 17.5" /></svg>
            </button>
            <input
              class="volume-range"
              type="range"
              min="0"
              max="100"
              step="1"
              :value="volumePercent"
              :aria-label="t('podcast.volume')"
              :aria-valuenow="volumePercent"
              @input="onVolumeInput"
            />
            <span class="mono vol-value">{{ isMuted ? 'MUTE' : `${volumePercent}%` }}</span>
          </div>
        </div>
      </div>

      <!-- 章节区：有章节数据（或简介时间戳）时才渲染列表 -->
      <div class="between chapters-head">
        <h2>{{ t('desktop.pod.chaptersTitle') }}</h2>
        <button
          type="button"
          class="pod-btn outline later-toggle"
          :class="{ on: currentIsLater }"
          :aria-pressed="currentIsLater"
          :disabled="!later.ready.value || !currentPlaying?.audio_url"
          :aria-label="t('desktop.pod.toggleLater')"
          @click="toggleCurrentLater"
        >
          <svg aria-hidden="true" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M8 3H16V9L19 14H5L8 9ZM12 14V22" /></svg>
          <span>{{ currentIsLater ? t('desktop.pod.laterRemove') : t('desktop.pod.laterAdd') }}</span>
        </button>
      </div>

      <div v-if="chapters.length" class="chapter-list">
        <button
          v-for="(chapter, index) in chapters"
          :key="`${chapter.time}-${index}`"
          type="button"
          class="chapter-item"
          :class="{ active: isCurrentChapter(chapter.time) }"
          :title="t('desktop.pod.jumpToChapter', { time: formatTime(chapter.time) })"
          @click="jumpToChapter(chapter.time)"
        >
          <span class="tag mono">{{ formatTime(chapter.time) }}</span>
          <b>{{ chapter.label }}</b>
          <span v-if="isCurrentChapter(chapter.time)" class="chapter-now" aria-hidden="true">▶</span>
        </button>
      </div>
      <small v-else class="no-chapters">{{ t('desktop.pod.noChapters') }}</small>
    </template>
  </div>
</template>

<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useAudioPlayer } from '@/composables/useAudioPlayer'
import { usePodcastLater } from '@/composables/usePodcastLater'
import { formatTime, parseTimestamps } from '@/utils/timestampParser'

defineEmits<(e: 'back') => void>()

const { t } = useI18n()
const {
  currentPlaying,
  isPaused,
  currentTime,
  duration,
  bufferedPercent,
  volume,
  isMuted,
  playbackRate,
  resumeNoticeText,
  togglePlay,
  seek,
  seekToAbsolute,
  setPlaybackRate,
  setVolume,
  toggleMute,
  clearPlaybackError,
} = useAudioPlayer()
const later = usePodcastLater()

// ===== 倍速 =====
const PLAYBACK_RATES = [1, 1.25, 1.5, 2, 0.75]
const rateLabel = computed(() => `${playbackRate.value}×`)

function cycleRate() {
  const index = PLAYBACK_RATES.indexOf(playbackRate.value)
  setPlaybackRate(PLAYBACK_RATES[(index + 1) % PLAYBACK_RATES.length])
}

// ===== 进度 seek：拖动预览本地秒数，松手（change）一次性提交 =====
const scrubbing = ref(false)
const scrubSeconds = ref(0)
const hasDuration = computed(() => Number.isFinite(duration.value) && duration.value > 0)
// 直播流等无有效时长时上界退化：range 禁用，仅保留 ±15/±30 相对 seek
const seekMax = computed(() => (hasDuration.value ? Math.floor(duration.value) : 100))

/** 滑杆位置：拖动期间用预览值；其余时间跟随真实播放位置（打开视图即对齐） */
const sliderSeconds = computed(() => {
  if (scrubbing.value) {
    return Math.min(Math.max(Math.floor(scrubSeconds.value), 0), seekMax.value)
  }
  return Math.min(Math.floor(currentTime.value), seekMax.value)
})

const displaySeconds = computed(() => {
  if (scrubbing.value) return Math.min(Math.max(scrubSeconds.value, 0), seekMax.value)
  return currentTime.value
})

function onScrubStart() {
  scrubbing.value = true
  scrubSeconds.value = sliderSeconds.value
}

function onScrubInput(event: Event) {
  scrubSeconds.value = Number((event.target as HTMLInputElement).value)
}

function onScrubCommit() {
  // 松手/键盘提交：change 事件同时负责退出预览态（pointercancel 才回退不提交）
  scrubbing.value = false
  if (!hasDuration.value) return
  seekToAbsolute(Math.min(Math.max(scrubSeconds.value, 0), duration.value))
}

function onScrubCancel() {
  scrubbing.value = false
}

// ===== 章节列表：优先 RSS chapters，回退简介时间戳（有数据时才显示列表） =====
interface ChapterMark {
  time: number
  label: string
}

const chapters = computed<ChapterMark[]>(() => {
  const ep = currentPlaying.value
  if (!ep) return []
  const fromChapters = (ep.chapters || [])
    .filter(c => typeof (c as { start_time?: unknown })?.start_time === 'number')
    .map(c => ({ time: c.start_time, label: c.title }))
  if (fromChapters.length) return fromChapters.slice(0, 60)
  return parseTimestamps(ep.show_notes || '').slice(0, 60)
})

function isCurrentChapter(time: number): boolean {
  const next = chapters.value[chapters.value.findIndex(c => c.time === time) + 1]
  const from = time
  const to = next ? next.time : Number.POSITIVE_INFINITY
  return displaySeconds.value >= from && displaySeconds.value < to
}

function jumpToChapter(time: number) {
  seekToAbsolute(time)
}

// ===== 稍后听（稳定 ID 本地持久） =====
const currentIsLater = computed(() =>
  currentPlaying.value ? later.isLater(currentPlaying.value) : false
)

function toggleCurrentLater() {
  const ep = currentPlaying.value
  if (!ep) return
  later.toggle(ep)
}

// ===== 音量 =====
const volumePercent = computed(() => Math.round(volume.value * 100))
const volumeTitle = computed(() =>
  isMuted.value || volume.value === 0 ? t('podcast.unmute') : t('podcast.mute')
)

function onVolumeInput(event: Event) {
  setVolume(Number((event.target as HTMLInputElement).value) / 100)
}

const bufferedText = computed(() =>
  bufferedPercent.value > 0
    ? t('desktop.pod.buffered', { n: Math.round(bufferedPercent.value) })
    : ''
)
</script>

<style scoped>
.player-view {
  height: 100%;
  overflow-y: auto;
  padding: 6px 4px 20px;
  display: flex;
  flex-direction: column;
  gap: 18px;
}

.box {
  border: 1px solid var(--border);
  border-radius: 14px;
  padding: 18px;
  background: var(--bg);
}

.player-empty {
  margin: auto;
  max-width: 420px;
  text-align: center;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 12px;
  color: var(--text-muted);
}

/* 续播安全位置提示 */
.resume-notice {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 12px;
  border: 1px solid rgb(var(--warning-rgb, 164 103 4) / 0.45);
  border-radius: 10px;
  background: rgb(var(--warning-rgb, 164 103 4) / 0.1);
  color: var(--warning);
  font-size: 12.5px;
}

.notice-close {
  margin-left: auto;
  border: 0;
  background: transparent;
  color: inherit;
  cursor: pointer;
  font-size: 12px;
  padding: 2px 6px;
  border-radius: 6px;
}

.notice-close:hover {
  background: rgb(var(--warning-rgb, 164 103 4) / 0.15);
}

/* ===== 主播放盒（Player.dc.html .stripe.box） ===== */
.now-box {
  display: flex;
  gap: 22px;
  align-items: center;
  flex-wrap: wrap;
  border: 1px solid var(--border);
  border-radius: 14px;
  padding: 20px;
  background: var(--bg);
}

.now-cover {
  display: block;
  width: min(220px, 100%);
  flex-shrink: 0;
  aspect-ratio: 1;
  border-radius: 16px;
  overflow: hidden;
  background: var(--bg-elevated-2);
  border: 1px solid var(--border);
  box-shadow: 0 10px 24px rgb(var(--ink-rgb) / 0.14);
}

.now-cover img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.now-cover-fallback {
  display: grid;
  place-items: center;
  width: 100%;
  height: 100%;
  font-size: 52px;
  opacity: 0.5;
}

.now-body {
  flex: 999 1 300px;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.now-show {
  color: var(--text-muted);
}

.now-title {
  margin: 0;
  font-size: 22px;
  font-weight: 600;
  line-height: 1.4;
  letter-spacing: -0.4px;
  color: var(--text);
  overflow-wrap: anywhere;
}

.mono {
  font-family: var(--jedi-font-mono);
  font-variant-numeric: tabular-nums;
}

/* seek 滑杆：设计稿原生 range + accent-color */
.seek-range,
.volume-range {
  width: 100%;
  margin: 0;
  padding: 0;
  accent-color: var(--accent);
  cursor: pointer;
}

.seek-range:disabled {
  cursor: default;
  opacity: 0.6;
}

.seek-range:focus-visible,
.volume-range:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.55);
  outline-offset: 2px;
}

.time-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  font-size: 13px;
  color: var(--text-muted);
}

.buffered-note {
  font-size: 11px;
  color: var(--text-subtle);
}

/* 控制排 */
.transport-row {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
  margin-top: 2px;
}

.pod-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  min-height: 38px;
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
  background: var(--accent-hover, var(--accent));
  color: var(--on-accent);
}

.pod-btn.outline {
  border: 1px solid var(--border);
  background: var(--bg);
}

.pod-btn.ghost {
  color: var(--text-muted);
}

.pod-btn:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.55);
  outline-offset: 1px;
}

.play-btn {
  min-width: 104px;
}

.rate-btn {
  font-family: var(--jedi-font-mono);
  font-weight: 600;
}

/* 音量行 */
.volume-row {
  display: flex;
  align-items: center;
  gap: 10px;
}

.vol-btn {
  min-height: 30px;
  width: 30px;
  padding: 0;
  border-radius: 8px;
}

.volume-range {
  flex: 1;
  max-width: 220px;
}

.vol-value {
  min-width: 44px;
  text-align: right;
  font-size: 11px;
  color: var(--text-muted);
}

/* ===== 章节 ===== */
.chapters-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}

.chapters-head h2 {
  margin: 0;
  font-size: 17px;
  font-weight: 600;
  color: var(--text);
}

.later-toggle {
  border: 1px solid var(--border);
  background: var(--bg);
}

.later-toggle.on {
  color: var(--accent);
  border-color: rgb(var(--accent-rgb) / 0.5);
  background: rgb(var(--accent-rgb) / 0.1);
}

.chapter-list {
  display: flex;
  flex-direction: column;
}

.chapter-item {
  display: flex;
  align-items: center;
  gap: 14px;
  width: 100%;
  min-height: 54px;
  padding: 10px 8px;
  text-align: left;
  font: inherit;
  color: inherit;
  background: transparent;
  border: 0;
  border-bottom: 1px solid var(--border);
  border-radius: 0;
  cursor: pointer;
  transition: background var(--motion-fast);
}

.chapter-item:last-child {
  border-bottom: 0;
}

.chapter-item:hover {
  background: var(--bg-elevated);
}

.chapter-item.active {
  background: rgb(var(--accent-rgb) / 0.08);
}

.chapter-item.active b {
  color: var(--accent);
}

.chapter-item:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.55);
  outline-offset: -2px;
}

.chapter-item .tag {
  padding: 3px 8px;
  background: var(--bg-elevated);
  border-radius: 7px;
  font-size: 12px;
  color: var(--text-muted);
  flex-shrink: 0;
}

.chapter-item b {
  font-size: 14px;
  font-weight: 600;
  color: var(--text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.chapter-now {
  margin-left: auto;
  font-size: 11px;
  color: var(--accent);
}

.no-chapters {
  color: var(--text-muted);
}

@media (max-width: 560px) {
  .now-box {
    padding: 14px;
    gap: 14px;
  }

  .now-cover {
    width: min(160px, 60vw);
  }
}
</style>
