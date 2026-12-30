<template>
  <nav
    class="rail"
    :class="{ 'rail--overlay': overlay }"
    :aria-label="$t('desktop.shell.nav.sidebar')"
  >
    <!-- 品牌行：logo + 标题 + 收起按钮（收起后由标题栏的展开按钮唤回） -->
    <div class="rail-head">
      <img class="rail-logo" :src="logoSrc" alt="" width="28" height="28" />
      <strong class="rail-brand">{{ $t('desktop.shell.brand') }}</strong>
      <button
        type="button"
        class="rail-icon-btn"
        :aria-label="$t('desktop.shell.nav.collapse')"
        :title="$t('desktop.shell.nav.collapse')"
        @click="desktop.setSidebarCollapsed(true)"
      >
        <v-icon :icon="mdiPageLayoutSidebarLeft" size="18" />
      </button>
    </div>

    <!-- 主导航 -->
    <RouterLink to="/home" class="nav nav-primary" :class="{ selected: isPrefix('/home') }" @click="emitNavigate">
      <v-icon :icon="mdiPlus" size="20" />
      <span>{{ $t('desktop.shell.nav.newChat') }}</span>
    </RouterLink>
    <RouterLink to="/search" class="nav" :class="{ selected: isPrefix('/search') }" @click="emitNavigate">
      <v-icon :icon="mdiMagnify" size="18" />
      <span>{{ $t('desktop.shell.nav.search') }}</span>
    </RouterLink>
    <RouterLink to="/automation" class="nav" :class="{ selected: isPrefix('/automation') }" @click="emitNavigate">
      <v-icon :icon="mdiClockOutline" size="18" />
      <span>{{ $t('desktop.shell.nav.automation') }}</span>
    </RouterLink>

    <!-- 应用分组：可折叠，右侧入口直达管理页 -->
    <div class="appgroup">
      <button
        type="button"
        class="appgroup-toggle"
        :aria-expanded="desktop.appsExpanded"
        :aria-label="$t('desktop.shell.nav.expandApps')"
        @click="desktop.toggleAppsExpanded()"
      >
        <span>{{ $t('desktop.shell.nav.appsGroup') }}</span>
        <v-icon :icon="mdiChevronDown" size="14" :class="{ 'chevron-folded': !desktop.appsExpanded }" />
      </button>
      <RouterLink
        to="/apps/pins"
        class="manage-link"
        :class="{ selected: isPrefix('/apps/pins') }"
        :aria-label="$t('desktop.shell.nav.manage')"
        :title="$t('desktop.shell.nav.manage')"
        @click="emitNavigate"
      >
        <v-icon :icon="mdiPageLayoutSidebarLeft" size="15" />
      </RouterLink>
    </div>
    <template v-if="desktop.appsExpanded">
      <RouterLink
        v-for="app in desktop.pinnedApps"
        :key="app.id"
        :to="app.path"
        class="nav"
        :class="{ selected: isPrefix(app.path) }"
        @click="emitNavigate"
      >
        <v-icon :icon="app.icon" size="18" />
        <span class="nav-text">{{ $t(app.nameKey) }}</span>
      </RouterLink>
    </template>
    <RouterLink to="/apps" class="nav" :class="{ selected: route.path === '/apps' }" @click="emitNavigate">
      <v-icon :icon="mdiViewGridOutline" size="18" />
      <span>{{ $t('desktop.shell.nav.allApps') }}</span>
    </RouterLink>

    <!-- 项目对话：真实群组最近记录 -->
    <template v-if="recentGroups.length">
      <div class="rail-label">{{ $t('desktop.shell.sections.projects') }}</div>
      <button
        v-for="item in recentGroups"
        :key="item.group.id"
        type="button"
        class="nav"
        :class="{ selected: route.path === '/agents' && agents.currentGroupId === item.group.id }"
        @click="openGroup(item.group)"
      >
        <v-icon :icon="mdiFolderOutline" size="18" />
        <span class="nav-text">{{ item.group.name }}</span>
        <span v-if="item.state === 'running'" class="appstatus is-running">
          {{ $t('desktop.shell.recent.running') }}
        </span>
        <span v-else-if="item.state === 'pending'" class="appstatus is-pending">
          {{ $t('desktop.shell.recent.pending') }}
        </span>
        <span v-else class="nav-time">{{ shortTime(item.group.updatedAt) }}</span>
      </button>
    </template>

    <!-- 个人对话：真实会话最近记录 -->
    <template v-if="recentSessions.length">
      <div class="rail-label">{{ $t('desktop.shell.sections.personal') }}</div>
      <button
        v-for="session in recentSessions"
        :key="session.id"
        type="button"
        class="nav"
        :class="{ selected: isPrefix('/agents/chat') && chat.currentSessionId === session.id }"
        :title="session.title || undefined"
        @click="openSession(session)"
      >
        <v-icon :icon="mdiMessageOutline" size="18" />
        <span class="nav-text">{{ session.title || $t('desktop.shell.recent.empty') }}</span>
        <span class="nav-time">{{ shortTime(session.updated_at) }}</span>
      </button>
    </template>

    <!-- 底部固定入口：设置 -->
    <div class="rail-foot">
      <button type="button" class="nav settings-row" @click="openSettings">
        <v-icon :icon="mdiCog" size="18" />
        <span>{{ $t('desktop.shell.sections.settings') }}</span>
        <v-icon :icon="mdiChevronRight" size="13" class="foot-chevron" />
      </button>
    </div>
  </nav>
</template>

<script setup lang="ts">
import {
  mdiChevronDown,
  mdiChevronRight,
  mdiClockOutline,
  mdiCog,
  mdiFolderOutline,
  mdiMagnify,
  mdiMessageOutline,
  mdiPageLayoutSidebarLeft,
  mdiPlus,
  mdiViewGridOutline,
} from '@mdi/js'
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { useTheme } from '@/composables/useTheme'
import { useAgentsStore } from '@/stores/agents'
import { useAiChatStore } from '@/stores/aiChat'
import { useDesktopStore } from '@/stores/desktop'
import { ACTIVE_AGENT_RUN_STATUSES, type AgentGroup } from '@/types/agents'

defineProps<{
  /** 小窗下 rail 以覆盖抽屉呈现，点按导航后自动收回。 */
  overlay?: boolean
}>()

const emit = defineEmits<(e: 'navigate') => void>()

const { locale } = useI18n()
const route = useRoute()
const router = useRouter()
const desktop = useDesktopStore()
const agents = useAgentsStore()
const chat = useAiChatStore()

// 使用透明品牌标记，与侧栏底色融为一体（深浅色各一份）。
const { isDark } = useTheme()
const logoSrc = computed(() =>
  isDark.value
    ? '/branding/jedi-mark-white.svg?v=jedi-koala-20261003'
    : '/branding/jedi-mark.svg?v=jedi-koala-20261003'
)

const GROUP_LIMIT = 4
const SESSION_LIMIT = 4

type GroupState = 'running' | 'pending' | null

interface RecentGroupItem {
  group: AgentGroup
  state: GroupState
}

/** 群组按最近更新排序；运行中/待确认优先于静默群组的相对时间展示。 */
function groupState(group: AgentGroup): GroupState {
  if (group.runs.some(run => ACTIVE_AGENT_RUN_STATUSES.has(run.status))) return 'running'
  if (agents.approvals.some(approval => approval.groupId === group.id)) return 'pending'
  return null
}

const recentGroups = computed<RecentGroupItem[]>(() =>
  [...agents.groups]
    .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt))
    .slice(0, GROUP_LIMIT)
    .map(group => ({ group, state: groupState(group) }))
)

const recentSessions = computed(() =>
  [...chat.sessions]
    .sort((a, b) => b.updated_at.localeCompare(a.updated_at))
    .slice(0, SESSION_LIMIT)
)

function isPrefix(path: string): boolean {
  return route.path === path || route.path.startsWith(`${path}/`)
}

let timeTimer: number | null = null
// 相对时间的时钟基准：模板渲染读取该 ref，每分钟推进一次即可整体刷新。
const now = ref(Date.now())

/** 相对时间（与 AiChat 会话列表同风格），无法解析时返回空串。 */
function shortTime(iso: string): string {
  // 读取 now 使本函数纳入响应式追踪，定时器推进后列表时间随之刷新。
  void now.value
  const time = Date.parse(iso)
  if (!Number.isFinite(time)) return ''
  const diff = Date.now() - time
  const rtf = new Intl.RelativeTimeFormat(locale.value, { numeric: 'auto' })
  if (diff < 60_000) return rtf.format(0, 'minute')
  if (diff < 3_600_000) return rtf.format(-Math.floor(diff / 60_000), 'minute')
  if (diff < 86_400_000) return rtf.format(-Math.floor(diff / 3_600_000), 'hour')
  return rtf.format(-Math.floor(diff / 86_400_000), 'day')
}

function emitNavigate(): void {
  emit('navigate')
}

async function openGroup(group: AgentGroup): Promise<void> {
  emitNavigate()
  await router.push('/agents')
  // 跳转完成后再选中，避免与视图挂载时的 init() 竞争 currentGroupId。
  agents.selectGroup(group.id)
}

async function openSession(session: { id: string }): Promise<void> {
  emitNavigate()
  // loadSessions 不回写 currentSessionId，先选中再跳转即可直达该会话。
  chat.currentSessionId = session.id
  await router.push('/agents/chat')
}

function openSettings(): void {
  emitNavigate()
  void router.push('/settings/general')
}

onMounted(() => {
  // 幂等加载：视图自身也会 init/loadSessions，重复调用被各自守卫拦截。
  void agents.init().catch(() => undefined)
  void chat.loadSessions().catch(() => undefined)
  timeTimer = window.setInterval(() => {
    now.value = Date.now()
  }, 60_000)
})

onUnmounted(() => {
  if (timeTimer) {
    clearInterval(timeTimer)
    timeTimer = null
  }
})
</script>

<style scoped>
/* 对应设计稿 .desktop.rail：soft 底色 + 右侧 hairline，固定 248px，小窗以覆盖抽屉呈现 */
.rail {
  display: flex;
  flex-direction: column;
  gap: 2px;
  width: 248px;
  flex-shrink: 0;
  height: 100%;
  padding: 12px 12px 14px;
  background: var(--bg-sidebar);
  border-right: 1px solid var(--border);
  overflow-y: auto;
  overflow-x: hidden;
  scrollbar-width: thin;
  font-family: var(--jedi-font-ui);
  user-select: none;
}

.rail--overlay {
  position: fixed;
  top: var(--title-bar-height, 32px);
  bottom: 0;
  left: 0;
  z-index: 90;
  width: min(290px, 88vw);
  box-shadow: var(--shadow-lg);
}

.rail::-webkit-scrollbar {
  width: 4px;
}
.rail::-webkit-scrollbar-track {
  background: transparent;
}
.rail::-webkit-scrollbar-thumb {
  background: rgb(var(--text-rgb) / 0.2);
  border-radius: 2px;
}

.rail-head {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 2px 2px 12px;
}

.rail-logo {
  width: 28px;
  height: 28px;
  object-fit: contain;
}

.rail-brand {
  flex: 1;
  min-width: 0;
  font-size: 20px;
  font-weight: 700;
  letter-spacing: -0.5px;
  color: var(--text);
  line-height: 1.2;
}

.rail-icon-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 30px;
  height: 30px;
  padding: 0;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  transition: background var(--motion-fast) ease, color var(--motion-fast) ease;
}

.rail-icon-btn:hover {
  background: rgb(var(--text-rgb) / 0.06);
  color: var(--text);
}

/* 导航行（设计稿 .rail .nav）：sub 图标 + 文案，hover 亮起，selected 蓝染 */
.nav {
  display: flex;
  align-items: center;
  gap: 11px;
  width: 100%;
  min-height: 34px;
  flex-shrink: 0;
  padding: 0 12px;
  border: 0;
  border-radius: 9px;
  background: transparent;
  color: var(--text-muted);
  font: inherit;
  font-size: 13px;
  line-height: 1.45;
  text-align: left;
  text-decoration: none;
  cursor: pointer;
  transition: background-color var(--motion-fast) ease, color var(--motion-fast) ease;
}

.nav :deep(.v-icon) {
  color: var(--text-subtle);
  flex-shrink: 0;
}

.nav:hover {
  background: rgb(var(--text-rgb) / 0.05);
  color: var(--text);
}

.nav:hover :deep(.v-icon) {
  color: var(--text-muted);
}

.nav.selected {
  background: rgb(var(--accent-rgb) / 0.1);
  color: var(--accent);
  font-weight: 600;
}

.nav.selected :deep(.v-icon) {
  color: var(--accent);
}

.nav:focus-visible,
.rail-icon-btn:focus-visible,
.appgroup-toggle:focus-visible,
.manage-link:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 1px;
}

.nav-text {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* 新对话：白卡 + hairline + 轻投影的主按钮（设计稿 .rail .nav.primary） */
.nav-primary {
  margin-bottom: 6px;
  min-height: 36px;
  background: var(--bg);
  border: 1px solid var(--border);
  box-shadow: var(--shadow-sm);
  color: var(--text);
  font-weight: 500;
}

.nav-primary :deep(.v-icon) {
  color: var(--accent);
}

.nav-primary:hover {
  background: rgb(var(--accent-rgb) / 0.08);
  border-color: var(--border-strong);
  color: var(--accent);
}

/* 应用分组头：折叠开关 + 管理入口（设计稿 .rail .appgroup） */
.appgroup {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-top: 12px;
  padding: 0 12px;
  color: var(--text-muted);
  font-size: 12px;
}

.appgroup-toggle {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  min-height: 26px;
  padding: 0;
  border: 0;
  background: transparent;
  color: inherit;
  font: inherit;
  cursor: pointer;
}

.appgroup-toggle :deep(.v-icon) {
  transition: transform var(--motion-fast) ease;
}

.chevron-folded {
  transform: rotate(-90deg);
}

.manage-link {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 26px;
  border-radius: 7px;
  color: var(--text-subtle);
  transition: background-color var(--motion-fast) ease, color var(--motion-fast) ease;
}

.manage-link:hover {
  background: rgb(var(--text-rgb) / 0.06);
  color: var(--text);
}

.manage-link.selected {
  background: rgb(var(--accent-rgb) / 0.1);
  color: var(--accent);
}

/* 分区标签（设计稿 .rail .label） */
.rail-label {
  margin: 14px 12px 4px;
  font-size: 12px;
  font-weight: 500;
  letter-spacing: 0.5px;
  color: var(--text-subtle);
  flex-shrink: 0;
}

/* 群组/会话状态点（设计稿 .appstatus） */
.appstatus {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  margin-left: auto;
  flex-shrink: 0;
  font-size: 12px;
  white-space: nowrap;
}

.appstatus::before {
  content: '';
  display: block;
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: currentColor;
}

.appstatus.is-running {
  color: var(--accent);
}

.appstatus.is-pending {
  color: var(--warning);
}

.nav-time {
  margin-left: auto;
  flex-shrink: 0;
  font-size: 12px;
  color: var(--text-subtle);
  white-space: nowrap;
}

/* 底部设置入口（设计稿 rail 底部用户行） */
.rail-foot {
  margin-top: auto;
  padding-top: 14px;
}

.settings-row {
  border-top: 1px solid var(--border);
  border-radius: 0;
  padding-top: 12px;
  min-height: 44px;
  color: var(--text);
}

.settings-row :deep(.v-icon) {
  color: var(--text-muted);
}

.settings-row:hover {
  background: transparent;
  color: var(--accent);
}

.settings-row:hover :deep(.v-icon) {
  color: var(--accent);
}

.foot-chevron {
  margin-left: auto;
  color: var(--text-subtle) !important;
}

@media (prefers-reduced-motion: reduce) {
  .rail-icon-btn,
  .nav,
  .manage-link,
  .appgroup-toggle :deep(.v-icon) {
    transition: none;
  }
}
</style>
