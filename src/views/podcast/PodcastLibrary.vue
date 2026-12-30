<template>
  <div class="podcasts-grid-container console-scroll">
    <div v-if="loading && !subscriptions.length" class="podgrid" aria-hidden="true">
      <div v-for="i in 8" :key="i" class="pod-skel">
        <div class="pod-skel-img"></div>
        <div class="pod-skel-line"></div>
      </div>
    </div>

    <div v-else-if="filteredSubscriptions.length" class="podgrid">
      <button
        v-for="sub in filteredSubscriptions"
        :key="sub.rss_url"
        type="button"
        class="pod-tile"
        :title="sub.title"
        @click="$emit('select', sub)"
      >
        <span class="pod-cover">
          <img
            v-if="sub.image_url"
            :src="sub.image_url"
            alt=""
            loading="lazy"
          />
          <span v-else class="pod-cover-fallback" aria-hidden="true">📻</span>

          <!-- Paid Badge -->
          <span v-if="isPaidPodcast(sub)" class="paid-badge">{{ $t('podcast.paid') }}</span>

          <!-- Playing Indicator -->
          <span
            v-if="currentPlaying && currentPlayingSubUrl === sub.rss_url"
            class="playing-indicator"
          >
            <span class="playing-bar bar-1"></span>
            <span class="playing-bar bar-2"></span>
            <span class="playing-bar bar-3"></span>
          </span>
        </span>
        <b class="pod-name">{{ sub.title }}</b>
      </button>
    </div>

    <div v-else class="empty-state">
      <div class="empty-icon" aria-hidden="true">◇</div>
      <div class="empty-text">{{ $t('podcast.notFound') }}</div>
      <button class="console-btn primary mt-4" @click="$emit('add')">
        <span class="btn-text">{{ $t('podcast.addShow') }}</span>
      </button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import type { PodcastSubscription } from '@/api/podcast'

const props = defineProps<{
  subscriptions: PodcastSubscription[]
  searchQuery: string
  loading: boolean
  currentPlaying: { audio_url: string } | null
  currentPlayingSubUrl: string | null
}>()

defineEmits<{
  (e: 'select', sub: PodcastSubscription): void
  (e: 'add'): void
}>()

const filteredSubscriptions = computed(() => {
  if (!props.searchQuery) return props.subscriptions
  const q = props.searchQuery.toLowerCase()
  return props.subscriptions.filter(
    sub =>
      sub.title.toLowerCase().includes(q) ||
      sub.author?.toLowerCase().includes(q) ||
      sub.description?.toLowerCase().includes(q)
  )
})

/** 小宇宙付费播客（payType 非 FREE） */
function isPaidPodcast(sub: PodcastSubscription) {
  return !!sub.pay_type && sub.pay_type !== 'FREE'
}
</script>

<style scoped>
/* 订阅封面网格（Podcast.dc.html .podgrid）：方形封面 + 名称。
   首页里网格按内容高度展示，过长时在自身滚动，不让出列表区空间 */
.podcasts-grid-container {
  flex: 0 1 auto;
  min-height: 0;
  overflow-y: auto;
  padding: 2px 0 8px;
}

.podgrid {
  display: grid;
  gap: 16px;
  grid-template-columns: repeat(auto-fit, minmax(116px, 1fr));
}

.pod-tile {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: 8px;
  min-width: 0;
  padding: 0;
  text-align: left;
  background: transparent;
  border: 0;
  border-radius: 13px;
  color: inherit;
  font: inherit;
  cursor: pointer;
}

.pod-tile:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.55);
  outline-offset: 2px;
}

.pod-cover {
  position: relative;
  display: block;
  aspect-ratio: 1;
  border-radius: 13px;
  overflow: hidden;
  background: var(--bg-elevated-2);
  border: 1px solid var(--border);
  transition: outline-color var(--motion-fast), border-color var(--motion-fast);
}

.pod-tile:hover .pod-cover {
  border-color: rgb(var(--accent-rgb) / 0.55);
  outline: 2px solid var(--accent);
  outline-offset: 1px;
}

.pod-cover img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.pod-cover-fallback {
  position: absolute;
  inset: 0;
  display: grid;
  place-items: center;
  font-size: 30px;
  opacity: 0.55;
}

.pod-name {
  font-size: 13px;
  font-weight: 600;
  color: var(--text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* 付费徽标与播放指示灯：沿用全局 podcast.css 的既有语义 */
.paid-badge {
  position: absolute;
  top: 6px;
  left: 6px;
  z-index: 2;
}

.playing-indicator {
  position: absolute;
  bottom: 6px;
  right: 6px;
  display: flex;
  align-items: flex-end;
  gap: 3px;
  padding: 6px 8px;
  border-radius: 4px;
  background: rgb(var(--ink-rgb) / 0.7);
}

.playing-bar {
  width: 3px;
  height: 6px;
  border-radius: 2px;
  background: var(--success);
  animation: pod-equalize 1s infinite ease-in-out;
}

.playing-bar.bar-2 {
  animation-delay: 0.2s;
}

.playing-bar.bar-3 {
  animation-delay: 0.4s;
}

@keyframes pod-equalize {
  0% {
    height: 6px;
  }
  50% {
    height: 14px;
  }
  100% {
    height: 6px;
  }
}

/* 骨架屏 */
.pod-skel {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.pod-skel-img,
.pod-skel-line {
  border-radius: 8px;
  background: linear-gradient(90deg, var(--border) 25%, var(--bg-elevated-2) 50%, var(--border) 75%);
  background-size: 200% 100%;
  animation: pod-shimmer 1.5s infinite;
}

.pod-skel-img {
  aspect-ratio: 1;
  border-radius: 13px;
}

.pod-skel-line {
  height: 12px;
  width: 70%;
}

@keyframes pod-shimmer {
  0% {
    background-position: 200% 0;
  }
  100% {
    background-position: -200% 0;
  }
}

@media (prefers-reduced-motion: reduce) {
  .pod-skel-img,
  .pod-skel-line,
  .playing-bar {
    animation: none;
  }
}

/* 空态 */
.empty-state {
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
</style>
