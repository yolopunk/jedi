<template>
  <div class="search-page">
    <header class="page-head">
      <h1>{{ t('desktop.home.search.title') }}</h1>
    </header>

    <div class="search-box" role="search">
      <v-icon :icon="mdiMagnify" size="22" />
      <input
        ref="searchInput"
        v-model="query"
        @keydown.esc="clearQuery"
        type="text"
        :placeholder="t('desktop.home.search.placeholder')"
        :aria-label="t('desktop.home.search.title')"
      />
      <button v-show="query" type="button" class="search-clear" @click="clearQuery">
        {{ t('desktop.home.search.clear') }}
      </button>
    </div>

    <h2>{{ query.trim() ? t('desktop.home.search.results') : t('desktop.home.search.recent') }}</h2>

    <div class="result-list">
      <PersonalItemRow
        v-for="item in visibleItems"
        :key="item.key"
        :icon="item.icon"
        :title="item.title"
        :detail="item.detail"
        :meta="item.meta"
        :tone="item.tone"
        @open="item.open()"
      />
      <p v-if="!visibleItems.length" class="result-empty">
        {{ query.trim()
          ? t('desktop.home.search.empty')
          : t('desktop.home.search.recentEmpty') }}
      </p>
    </div>

    <p v-if="loadError" class="result-error">{{ loadError }}</p>
  </div>
</template>

<script setup lang="ts">
import { mdiChatOutline, mdiClockOutline, mdiMagnify, mdiShieldCheckOutline } from '@mdi/js'
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { openTaskCenter, openTaskPlan } from '@/agent/taskInbox'
import type { PlanView, Run } from '@/api/personalTasks'
import {
  formatItemTime,
  loadTaskActivity,
  planTime,
  ruleSummary,
  runTime,
  sessionSnippet,
  sessionTime,
} from '@/components/personal/activity'
import PersonalItemRow from '@/components/personal/PersonalItemRow.vue'
import { useAiChatStore } from '@/stores/aiChat'

// 搜索页（Inbox 设计稿）：真实来源只有已存在的会话、自动化计划与任务运行。
// 搜不到就呈现空态，不伪造条目。
const RECENT_LIMIT = 8
const { t } = useI18n()
const router = useRouter()
const chat = useAiChatStore()

const query = ref('')
const searchInput = ref<HTMLInputElement>()

function clearQuery(event: KeyboardEvent | MouseEvent) {
  if (event instanceof KeyboardEvent && event.isComposing) return
  query.value = ''
  searchInput.value?.focus()
}
const loadError = ref('')

interface SearchItem {
  key: string
  icon: string
  title: string
  detail: string
  meta: string
  tone?: 'blue' | 'ok' | 'warn' | 'muted'
  timeValue: number
  haystack: string
  open: () => void
}

const RUN_TONES: Record<Run['status'], SearchItem['tone']> = {
  queued: 'muted',
  running: 'blue',
  completed: 'ok',
  failed: 'warn',
  stopped: 'muted',
  skipped: 'muted',
  interrupted: 'warn',
  pending: 'warn',
}

function itemMeta(timestamp: number): string {
  const time = formatItemTime(timestamp)
  if (time.kind === 'yesterday') return `${t('desktop.home.time.yesterday')} ${time.text}`
  return time.text
}

/** 计划频率一句话；星期与频段复用现有 automation.* 命名空间。 */
function planDetail(plan: PlanView): string {
  const summary = ruleSummary(plan.rule)
  const kindText = t(`automation.kind.${summary.kindKey}`)
  if (summary.kindKey === 'weekly' && summary.weekday) {
    return `${kindText} ${t(`automation.wd${summary.weekday}`)} ${summary.time}`.trim()
  }
  if (summary.kindKey === 'once' && summary.date) return `${summary.date} ${summary.time}`
  return `${kindText} ${summary.time}`.trim()
}

const items = ref<SearchItem[]>([])

async function loadAll(): Promise<void> {
  await chat.loadSessions()
  const list: SearchItem[] = []

  for (const session of chat.sessions) {
    const { detail, searchable } = sessionSnippet(session)
    const timeValue = sessionTime(session)
    const title = session.title?.trim() || t('desktop.home.resume.sessionEmptyTitle')
    list.push({
      key: `session-${session.id}`,
      icon: mdiChatOutline,
      title,
      detail: detail || t('desktop.home.resume.openChat'),
      meta: itemMeta(timeValue),
      timeValue,
      haystack:
        `${t('desktop.home.search.kindSession')} ${title} ${detail} ${searchable}`.toLowerCase(),
      open: () => {
        chat.currentSessionId = session.id
        void router.push('/agents/chat')
      },
    })
  }

  const activity = await loadTaskActivity()
  if (activity.data) {
    for (const plan of activity.data.plans) {
      const timeValue = planTime(plan)
      list.push({
        key: `plan-${plan.id}`,
        icon: mdiClockOutline,
        title: plan.name,
        detail: plan.issue || planDetail(plan),
        meta: itemMeta(timeValue),
        tone: plan.issue ? 'warn' : 'blue',
        timeValue,
        haystack:
          `${t('desktop.home.search.kindPlan')} ${plan.name} ${planDetail(plan)}`.toLowerCase(),
        open: () => openTaskPlan(plan),
      })
    }
    for (const run of activity.data.runs) {
      const timeValue = runTime(run)
      list.push({
        key: `run-${run.id}`,
        icon: mdiShieldCheckOutline,
        title: run.name,
        detail: t(`desktop.home.resume.run.${run.status}`),
        meta: itemMeta(timeValue),
        tone: RUN_TONES[run.status],
        timeValue,
        haystack: `${t('desktop.home.search.kindRun')} ${run.name}`.toLowerCase(),
        open: () => openTaskCenter('', undefined, run.id),
      })
    }
  } else if (activity.error) {
    loadError.value = t('desktop.home.space.activityLoadFailed', { reason: activity.error })
  }

  list.sort((a, b) => b.timeValue - a.timeValue)
  items.value = list
}

const visibleItems = computed<SearchItem[]>(() => {
  const keyword = query.value.trim().toLowerCase()
  if (!keyword) return items.value.slice(0, RECENT_LIMIT)
  return items.value.filter(item => item.haystack.includes(keyword))
})

onMounted(() => {
  searchInput.value?.focus()
  void loadAll()
})
</script>

<style scoped>
.search-page {
  display: flex;
  flex-direction: column;
  gap: 20px;
  width: 100%;
  max-width: 820px;
  min-width: 0;
  margin: 0 auto;
  padding: 16px 36px 60px;
  overflow-y: auto;
  font-family: var(--jedi-font-ui);
  color: var(--text);
}

.page-head h1 {
  margin: 0;
  font-size: 27px;
  font-weight: 600;
  letter-spacing: -0.6px;
}

/* 搜索框（设计稿的 .box 行） */
.search-box {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 6px 16px;
  border: 1px solid var(--border);
  border-radius: 13px;
  background: var(--bg);
  transition: border-color var(--motion-fast) ease;
}

.search-box:focus-within {
  border-color: rgb(var(--accent-rgb) / 0.55);
  outline: 2px solid rgb(var(--accent-rgb) / 0.3);
  outline-offset: 0;
}

.search-box > :deep(.v-icon) {
  color: var(--text-muted);
  flex-shrink: 0;
}

.search-box input {
  flex: 1;
  min-width: 0;
  min-height: 44px;
  padding: 0;
  border: 0;
  outline: none;
  background: transparent;
  color: inherit;
  font: inherit;
  font-size: 16px;
}

.search-clear {
  flex-shrink: 0;
  min-height: 40px;
  padding: 0 12px;
  border: 0;
  border-radius: 9px;
  background: transparent;
  color: var(--accent);
  font: inherit;
  font-size: 13px;
  cursor: pointer;
}

.search-clear:hover {
  background: rgb(var(--accent-rgb) / 0.1);
}

.search-box:focus-within .search-clear:focus-visible,
.search-clear:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

.search-page h2 {
  margin: 0;
  font-size: 16px;
  font-weight: 600;
}

.result-list {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.result-empty {
  margin: 4px 8px;
  font-size: 13px;
  color: var(--text-muted);
}

.result-error {
  margin: 0;
  font-size: 12px;
  color: var(--warning);
  overflow-wrap: anywhere;
}

@media (max-width: 700px) {
  .search-page {
    padding: 8px 20px 40px;
    gap: 14px;
  }
}
</style>
