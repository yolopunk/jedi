<template>
  <div class="home-page">
    <!-- 欢迎区：按本地时间问候；右侧为设计稿的装饰熊（纯装饰） -->
    <section class="welcome">
      <svg aria-hidden="true" viewBox="0 0 280 136" width="200" class="bear" fill="none">
        <g stroke="#4771ba" stroke-width="1.8" stroke-linecap="round">
          <path d="M190 132Q239 86 245 36M203 126Q253 110 269 76M58 131Q37 95 15 96M69 132Q68 95 46 73" />
          <g fill="#92b8fa" stroke="none">
            <path d="M244 51Q226 9 255 4Q267 17 244 51M236 80Q204 62 214 40Q237 43 236 80M250 105Q246 83 272 68Q283 93 250 105M46 118Q11 122 7 94Q34 92 46 118" />
            <path fill="#346add" d="M242 63Q261 28 278 35Q275 59 242 63M215 112Q237 79 266 117Q241 132 215 112M63 102Q32 96 37 66Q63 67 63 102" />
          </g>
        </g>
        <circle cx="34" cy="32" r="15" fill="#ffd17c" />
        <g stroke="#222c40" stroke-width="3" stroke-linejoin="round" stroke-linecap="round">
          <path fill="#a7b9d5" d="M86 130Q90 86 141 89Q192 86 196 130" />
          <g transform="rotate(-6 138 74)">
            <g transform="translate(0 0)">
              <path fill="#b7cae4" d="M110 42C96 1 47 13 52 56L48 61L55 62C58 79 71 89 89 82Z" />
              <path fill="#eff5ff" stroke="none" d="M100 50C89 15 51 39 69 65Q77 76 89 72Z" />
            </g>
            <g transform="translate(276 0) scale(-1 1)">
              <path fill="#b7cae4" d="M110 42C96 1 47 13 52 56L48 61L55 62C58 79 71 89 89 82Z" />
              <path fill="#eff5ff" stroke="none" d="M100 50C89 15 51 39 69 65Q77 76 89 72Z" />
            </g>
            <path fill="#c0d1e8" d="M78 84Q81 47 108 31L105 25L119 28Q126 21 139 19L136 24Q183 20 197 76L202 82L197 84C204 132 75 138 78 84Z" />
            <path fill="#f4f8ff" stroke="none" d="M94 98Q93 78 117 87Q136 63 158 87Q181 78 184 98C180 125 101 127 94 98" />
            <g fill="#21283a" stroke="none">
              <ellipse cx="111" cy="72" rx="4" ry="6" />
              <ellipse cx="165" cy="72" rx="4" ry="6" />
              <path d="M126 88Q127 66 138 66Q149 66 150 88C151 99 124 99 126 88" />
            </g>
            <path d="M133 74L132 79" stroke="#738097" />
            <path d="M138 97V100Q134 107 129 102M138 100Q142 107 147 102" stroke-width="2.2" />
            <path d="M98 84L105 84M171 84L178 84" stroke="#ec9f89" stroke-width="5" />
          </g>
          <g fill="#d6e3f6">
            <path d="M86 133C74 132 82 111 99 111S121 134 113 134Z" />
            <path d="M171 134C160 134 168 111 183 111S209 132 197 133Z" />
          </g>
          <path d="M93 131L94 126M103 132L104 127M178 133L179 128M190 132L189 127" stroke-width="2" />
        </g>
      </svg>
      <h1>{{ greeting }}</h1>
      <p>{{ t('desktop.home.greeting.subtitle') }}</p>
    </section>

    <!-- 新对话编辑器 -->
    <section class="composer">
      <textarea
        ref="draftEl"
        v-model="draft"
        rows="3"
        :title="t('desktop.home.composer.enterHint')"
        :aria-label="t('desktop.home.composer.taskLabel')"
        :placeholder="t('desktop.home.composer.placeholder')"
        @keydown="onDraftKeydown"
      ></textarea>
      <div class="composer-bar">
        <div class="composer-left">
          <button
            type="button"
            class="composer-btn composer-btn--icon"
            :aria-label="t('desktop.home.composer.addContext')"
            :aria-expanded="panel === 'add'"
            @click="togglePanel('add')"
          >
            <v-icon :icon="mdiPlus" size="21" />
          </button>
          <button
            type="button"
            class="composer-btn"
            :aria-expanded="panel === 'context'"
            @click="togglePanel('context')"
          >
            <v-icon :icon="mdiFolderOutline" size="17" />
            {{ contextLabel }}
            <v-icon :icon="mdiChevronDown" size="13" />
          </button>
        </div>
        <div class="composer-right">
          <button
            type="button"
            class="composer-btn composer-btn--muted"
            :aria-expanded="panel === 'engine'"
            @click="togglePanel('engine')"
          >
            {{ engineLabel }}
            <v-icon :icon="mdiChevronDown" size="13" />
          </button>
          <button
            type="button"
            class="composer-send"
            :disabled="!canSend"
            :aria-label="t('desktop.home.composer.send')"
            @click="send"
          >
            <v-icon :icon="mdiArrowUp" size="21" />
          </button>
        </div>
      </div>

      <!-- 上下文选项行（设计稿 .options） -->
      <div v-if="panel === 'add'" class="composer-options">
        <button type="button" @click="goScreenshot">
          {{ t('desktop.home.composer.attachScreenshot') }}
        </button>
        <button type="button" @click="goSpace">
          {{ t('desktop.home.composer.chooseProjectDir') }}
        </button>
      </div>
      <div v-else-if="panel === 'context'" class="composer-options">
        <button type="button" :class="{ picked: context === 'personal' }" @click="choosePersonal">
          {{ t('desktop.home.composer.contextPersonal') }}
        </button>
        <button type="button" :class="{ picked: context === 'project' }" @click="chooseProject">
          {{ projectBound
            ? t('desktop.home.composer.contextProject', { name: projectName })
            : t('desktop.home.composer.contextProjectUnbound') }}
        </button>
      </div>
      <div v-else-if="panel === 'engine'" class="composer-options composer-options--stack">
        <button
          v-for="engine in engineOptions"
          :key="engine.id"
          type="button"
          :class="{ picked: engine.id === hub.selectedEngineId }"
          @click="chooseEngine(engine.id)"
        >
          {{ engine.name }}
          <small v-if="engine.location">{{ engine.location }}</small>
        </button>
      </div>
    </section>

    <!-- 快捷入口 -->
    <div class="suggest">
      <button type="button" @click="goScreenshot">
        <v-icon :icon="mdiCrop" size="16" />
        {{ t('desktop.home.suggest.screenshot') }}
      </button>
      <button type="button" @click="fillDebug">
        <v-icon :icon="mdiCodeTags" size="16" />
        {{ t('desktop.home.suggest.debug') }}
      </button>
      <button type="button" @click="openAutomation">
        <v-icon :icon="mdiClockOutline" size="16" />
        {{ t('desktop.home.suggest.schedule') }}
      </button>
    </div>

    <!-- 接着上次：真实最近任务与会话 -->
    <section class="resume">
      <div class="resume-label">{{ t('desktop.home.resume.title') }}</div>
      <PersonalItemRow
        v-for="item in recentItems"
        :key="item.key"
        :icon="item.icon"
        :title="item.title"
        :detail="item.detail"
        :meta="item.meta"
        :tone="item.tone"
        @open="item.open()"
      />
      <p v-if="!recentItems.length" class="resume-empty">{{ t('desktop.home.resume.empty') }}</p>
    </section>
  </div>
</template>

<script setup lang="ts">
import {
  mdiArrowUp,
  mdiChatOutline,
  mdiChevronDown,
  mdiClockOutline,
  mdiCodeTags,
  mdiCrop,
  mdiFolderOutline,
  mdiPlus,
  mdiShieldCheckOutline,
} from '@mdi/js'
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import {
  homeDraft,
  initProjectWorkspace,
  projectDir,
  projectName,
  stageDesktopPrompt,
  takePendingHomeContext,
} from '@/agent/desktopAsk'
import { openTaskCenter } from '@/agent/taskInbox'
import type { Run } from '@/api/personalTasks'
import {
  formatItemTime,
  loadTaskActivity,
  recentSessions,
  runTime,
  sessionSnippet,
  sessionTime,
} from '@/components/personal/activity'
import PersonalItemRow from '@/components/personal/PersonalItemRow.vue'
import { useAgentHubStore } from '@/stores/agentHub'
import { useAiChatStore } from '@/stores/aiChat'

// Home（Main 设计稿）：直接开始个人对话。发送是显式动作 —— 只有点击发送
// 或按 Enter 才把草稿暂存为一次性 prompt 并进入聊天页，页面加载绝不发送。
const { t } = useI18n()
const router = useRouter()
const hub = useAgentHubStore()
const chat = useAiChatStore()

const draftEl = ref<HTMLTextAreaElement | null>(null)
const draft = homeDraft
const panel = ref<'add' | 'context' | 'engine' | null>(null)
const context = ref<'personal' | 'project'>('personal')

const canSend = computed(() => draft.value.trim().length > 0)
const projectBound = computed(() => Boolean(projectName.value))

const greeting = computed(() => {
  const hour = new Date().getHours()
  if (hour < 12) return t('desktop.home.greeting.morning')
  if (hour < 18) return t('desktop.home.greeting.afternoon')
  return t('desktop.home.greeting.evening')
})

const contextLabel = computed(() => {
  if (context.value === 'project' && projectName.value) {
    return t('desktop.home.composer.contextProject', { name: projectName.value })
  }
  if (context.value === 'project') return t('desktop.home.composer.contextProjectUnbound')
  return t('desktop.home.composer.contextPersonal')
})

// 引擎列表来自 agent hub 的真实检测；无驱动的待验证引擎不进入选择。
const engineOptions = computed(() =>
  hub.engines.filter(engine => engine.tier === 'builtin' || engine.tier === 'A')
)
const engineLabel = computed(
  () => hub.selectedEngine.name || t('desktop.home.composer.engineTitle')
)

function togglePanel(name: 'add' | 'context' | 'engine'): void {
  panel.value = panel.value === name ? null : name
}

function choosePersonal(): void {
  context.value = 'personal'
  panel.value = null
}

function chooseProject(): void {
  // 未绑定目录时没有项目可言：去 Space 绑定真实目录，而不是伪造一个。
  if (projectBound.value) {
    context.value = 'project'
    panel.value = null
    return
  }
  panel.value = null
  void router.push('/space')
}

function chooseEngine(id: string): void {
  hub.selectEngine(id)
  panel.value = null
}

/** 显式发送：暂存一次性 prompt 并进入聊天页 compose。 */
function send(): void {
  const text = draft.value.trim()
  if (!text) return
  stageDesktopPrompt({
    originSessionId: chat.currentSessionId,
    text,
    ...(context.value === 'project' && projectDir.value ? { workspace: projectDir.value } : {}),
    engine: hub.selectedEngineId,
  })
  draft.value = ''
  panel.value = null
  void router.push('/agents/chat?compose=1')
}

function onDraftKeydown(event: KeyboardEvent): void {
  if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) {
    event.preventDefault()
    send()
  }
}

function goScreenshot(): void {
  panel.value = null
  void router.push('/screenshot')
}

function goSpace(): void {
  panel.value = null
  void router.push('/space')
}

function openAutomation(): void {
  panel.value = null
  openTaskCenter()
}

function fillDebug(): void {
  draft.value = t('desktop.home.suggest.debugText')
  panel.value = null
  void nextTick(() => draftEl.value?.focus())
}

// ---------------------------------------------------------------------------
// 接着上次：真实任务运行（personal_tasks）+ 真实最近会话（list_sessions）
// ---------------------------------------------------------------------------

interface RecentItem {
  key: string
  icon: string
  title: string
  detail: string
  meta: string
  tone?: 'blue' | 'ok' | 'warn' | 'muted'
  open: () => void
}

const RUN_TONES: Record<Run['status'], RecentItem['tone']> = {
  queued: 'muted',
  running: 'blue',
  completed: 'ok',
  failed: 'warn',
  stopped: 'muted',
  skipped: 'muted',
  interrupted: 'warn',
  pending: 'warn',
}

const recentItems = ref<RecentItem[]>([])

function itemMeta(timestamp: number): string {
  const time = formatItemTime(timestamp)
  if (time.kind === 'yesterday') return `${t('desktop.home.time.yesterday')} ${time.text}`
  return time.text
}

async function loadRecent(): Promise<void> {
  await chat.loadSessions()
  const items: RecentItem[] = []
  const activity = await loadTaskActivity()
  if (activity.data) {
    for (const run of activity.data.runs.slice(0, 2)) {
      items.push({
        key: `run-${run.id}`,
        icon: mdiShieldCheckOutline,
        title: run.name,
        detail: t(`desktop.home.resume.run.${run.status}`),
        meta: itemMeta(runTime(run)),
        tone: RUN_TONES[run.status],
        open: () => openTaskCenter('', undefined, run.id),
      })
    }
  }
  for (const session of recentSessions(chat.sessions, 3)) {
    const { detail } = sessionSnippet(session)
    items.push({
      key: `session-${session.id}`,
      icon: mdiChatOutline,
      title: session.title?.trim() || t('desktop.home.resume.sessionEmptyTitle'),
      detail: detail || t('desktop.home.resume.openChat'),
      meta: itemMeta(sessionTime(session)),
      open: () => {
        chat.currentSessionId = session.id
        void router.push('/agents/chat')
      },
    })
  }
  recentItems.value = items
}

let disposed = false
onBeforeUnmount(() => {
  disposed = true
})

onMounted(async () => {
  // 先取走本次导航的意图，避免旧首页的异步初始化消费下一次入口。
  const requested = takePendingHomeContext()
  await initProjectWorkspace()
  if (disposed) return
  // Space「新对话」带入的预选上下文：仅当项目目录已绑定时生效。
  if (requested === 'project' && projectBound.value) {
    context.value = 'project'
  }
  void hub.detect()
  void loadRecent()
})
</script>

<style scoped>
.home-page {
  display: flex;
  flex-direction: column;
  width: 100%;
  max-width: 822px;
  min-width: 0;
  margin: 0 auto;
  padding: 30px 36px 78px;
  overflow-y: auto;
  font-family: var(--jedi-font-ui);
  color: var(--text);
}

/* 欢迎区 */
.welcome {
  position: relative;
  padding: 52px 0 24px;
}

.welcome h1 {
  margin: 0;
  font-size: 34px;
  font-weight: 600;
  letter-spacing: -1px;
  line-height: 1.3;
}

.welcome p {
  margin: 7px 0 0;
  font-size: 15px;
  color: var(--text-muted);
}

.bear {
  position: absolute;
  right: 3%;
  bottom: -5px;
  pointer-events: none;
}

/* 编辑器卡片（设计稿 .composer） */
.composer {
  padding: 14px 16px;
  border: 1px solid rgb(var(--text-rgb) / 0.22);
  border-radius: 21px;
  background: var(--bg);
  box-shadow: 0 2px 4px rgb(var(--accent-rgb) / 0.02), 0 9px 32px rgb(var(--accent-rgb) / 0.05);
  transition: border-color var(--motion-fast) ease, box-shadow var(--motion-fast) ease;
}

.composer:focus-within {
  border-color: rgb(var(--accent-rgb) / 0.55);
  box-shadow: 0 0 0 3px rgb(var(--accent-rgb) / 0.09), 0 9px 32px rgb(var(--accent-rgb) / 0.04);
}

.composer textarea {
  width: 100%;
  padding: 6px 10px;
  border: 0;
  outline: none;
  background: transparent;
  color: inherit;
  font: inherit;
  font-size: 16px;
  resize: none;
}

.composer textarea::placeholder {
  color: var(--text-muted);
}

.composer-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  flex-wrap: wrap;
}

.composer-left,
.composer-right {
  display: flex;
  align-items: center;
  gap: 0;
  min-width: 0;
}

.composer-btn {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-height: 44px;
  padding: 0 10px;
  border: 0;
  border-radius: 10px;
  background: transparent;
  color: var(--text-muted);
  font: inherit;
  font-size: 13px;
  cursor: pointer;
  transition: background-color var(--motion-fast) ease, color var(--motion-fast) ease;
}

.composer-btn:hover {
  background: rgb(var(--accent-rgb) / 0.08);
  color: var(--accent);
}

.composer-btn:focus-visible,
.composer-send:focus-visible,
.composer-options button:focus-visible,
.suggest button:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

.composer-send {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 44px;
  height: 44px;
  padding: 0;
  border: 0;
  border-radius: 50%;
  background: var(--accent);
  color: var(--on-accent, #fff);
  cursor: pointer;
  transition: filter var(--motion-fast) ease, opacity var(--motion-fast) ease,
    transform var(--motion-fast) ease;
}

.composer-send:hover:enabled {
  filter: brightness(0.92);
}

.composer-send:active:enabled {
  transform: scale(0.96);
}

.composer-send:disabled {
  opacity: 0.45;
  cursor: default;
}

/* 选项行（附上截图 / 选择目录；个人 / 项目；执行助手列表） */
.composer-options {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  margin-top: 9px;
  padding-top: 10px;
  border-top: 1px solid var(--border);
}

.composer-options--stack {
  flex-direction: column;
  align-items: stretch;
}

.composer-options button {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-width: 95px;
  min-height: 44px;
  padding: 0 13px;
  border: 0;
  border-radius: 10px;
  background: transparent;
  color: var(--text-muted);
  font: inherit;
  font-size: 13px;
  text-align: left;
  cursor: pointer;
}

.composer-options--stack button {
  justify-content: space-between;
}

.composer-options button:hover {
  background: rgb(var(--accent-rgb) / 0.08);
  color: var(--accent);
}

.composer-options button.picked {
  background: rgb(var(--accent-rgb) / 0.1);
  color: var(--accent);
  font-weight: 600;
}

.composer-options button small {
  font-size: 12px;
  color: var(--text-muted);
}

/* 快捷入口 */
.suggest {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  flex-wrap: wrap;
  padding-top: 12px;
}

.suggest button {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-height: 40px;
  padding: 0 9px;
  border: 0;
  border-radius: 9px;
  background: transparent;
  color: var(--text-muted);
  font: inherit;
  font-size: 13px;
  cursor: pointer;
}

.suggest button:hover {
  background: rgb(var(--accent-rgb) / 0.08);
  color: var(--accent);
}

/* 接着上次 */
.resume {
  margin-top: 45px;
}

.resume-label {
  margin: 0 8px 6px;
  font-size: 13px;
  color: var(--text-muted);
}

.resume-empty {
  margin: 0 8px;
  font-size: 13px;
  color: var(--text-muted);
}

@media (max-height: 780px) {
  .home-page {
    padding-block: 12px 30px;
  }

  .welcome {
    padding-top: 36px;
  }

  .resume {
    margin-top: 26px;
  }

  .composer textarea {
    height: 75px;
  }
}

@media (max-width: 700px) {
  .home-page {
    padding: 20px 18px 50px;
  }

  .welcome h1 {
    font-size: 26px;
  }

  .bear {
    width: 120px;
    right: 0;
  }

  .composer-options button {
    min-width: 68px;
  }
}

@media (prefers-reduced-motion: reduce) {
  .composer,
  .composer-btn,
  .composer-send,
  .suggest button,
  .composer-options button {
    transition: none;
  }
}
</style>
