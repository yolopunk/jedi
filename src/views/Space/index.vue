<template>
  <div class="space-page">
    <!-- 头部：项目身份来自真实绑定目录，未绑定不伪造项目名 -->
    <header class="space-head">
      <div class="space-title">
        <span class="space-tile">
          <v-icon :icon="mdiFolderOutline" size="26" />
        </span>
        <div>
          <h1>{{ projectName || t('desktop.home.space.unbound') }}</h1>
          <small>{{ t('desktop.home.space.local') }}</small>
        </div>
      </div>
      <button
        type="button"
        class="space-primary"
        @click="startProjectChat"
      >
        <v-icon :icon="mdiPlus" size="18" />
        {{ t('desktop.home.space.newChat') }}
      </button>
    </header>

    <!-- 工作目录：文本输入 + 本机目录核验；重启恢复的目录同样要重新核验 -->
    <section class="dir-box">
      <div class="dir-row">
        <div class="dir-info">
          <b>{{ t('desktop.home.space.dirTitle') }}</b>
          <small
            class="dir-path"
            :class="{ 'dir-path--missing': dirCheck === 'missing' }"
            >{{ projectDir || t('desktop.home.space.unbound') }}</small
          >
        </div>
        <button type="button" class="space-outline" @click="openEditor">
          {{ projectDir ? t('desktop.home.space.change') : t('desktop.home.space.choose') }}
        </button>
      </div>
      <div v-if="editing" class="dir-editor">
        <input
          ref="dirInputEl"
          v-model="dirInput"
          type="text"
          class="dir-input"
          spellcheck="false"
          :placeholder="t('desktop.home.space.inputPlaceholder')"
          :aria-label="t('desktop.home.space.dirTitle')"
          @keydown.enter.prevent="confirmDir"
          @keydown.esc.prevent="cancelEditor"
        />
        <div class="dir-actions">
          <button type="button" class="space-outline" @click="cancelEditor">
            {{ t('desktop.home.space.cancel') }}
          </button>
          <button
            type="button"
            class="space-primary space-primary--small"
            :disabled="dirBusy"
            :aria-busy="dirBusy"
            @click="confirmDir"
          >
            {{ t('desktop.home.space.bind') }}
          </button>
        </div>
      </div>
      <p v-if="dirHint" class="dir-hint" :class="{ 'dir-hint--warn': dirWarn }" role="status">
        {{ dirHint }}
      </p>
    </section>

    <!-- 协作方式 -->
    <div class="modes-head">
      <h2>{{ t('desktop.home.space.modesTitle') }}</h2>
      <RouterLink to="/agents" class="space-link">
        {{ t('desktop.home.space.manageEngines') }}
        <v-icon :icon="mdiChevronRight" size="14" />
      </RouterLink>
    </div>
    <div class="modes">
      <button type="button" class="mode-card" @click="startProjectChat">
        <v-icon :icon="mdiRobotOutline" size="24" />
        <span class="mode-text">
          <b>{{ t('desktop.home.space.soloName') }}</b>
          <small>{{ t('desktop.home.space.soloDesc') }}</small>
        </span>
      </button>
      <button type="button" class="mode-card" @click="goGroups">
        <v-icon :icon="mdiAccountGroupOutline" size="24" />
        <span class="mode-text">
          <b>{{ t('desktop.home.space.multiName') }}</b>
          <small>{{ t('desktop.home.space.multiDesc') }}</small>
        </span>
      </button>
    </div>

    <!-- 空间活动：只展示能确认归属于当前目录的真实计划与任务运行 -->
    <section class="activity">
      <h2>{{ t('desktop.home.space.activityTitle') }}</h2>
      <p v-if="!projectDir" class="activity-note">{{ t('desktop.home.space.activityNoDir') }}</p>
      <template v-else>
        <PersonalItemRow
          v-for="item in activityItems"
          :key="item.key"
          :icon="item.icon"
          :title="item.title"
          :detail="item.detail"
          :meta="item.meta"
          :tone="item.tone"
          @open="item.open()"
        />
        <p v-if="!activityReady" class="activity-note">
          {{ t('desktop.home.space.activityLoading') }}
        </p>
        <p v-else-if="!loadError && !activityItems.length" class="activity-empty">
          {{ activityEmptyText }}
        </p>
      </template>
      <p v-if="loadError" class="activity-error">{{ loadError }}</p>
    </section>
  </div>
</template>

<script setup lang="ts">
import {
  mdiAccountGroupOutline,
  mdiChevronRight,
  mdiClockOutline,
  mdiFolderOutline,
  mdiPlus,
  mdiRobotOutline,
  mdiShieldCheckOutline,
} from '@mdi/js'
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import {
  initProjectWorkspace,
  projectDir,
  projectName,
  requestHomeContext,
  setProjectDir,
} from '@/agent/desktopAsk'
import { isAbsoluteTaskCwd } from '@/agent/hub/taskCapabilities'
import { openTaskCenter, openTaskPlan } from '@/agent/taskInbox'
import type { PlanView, Run } from '@/api/personalTasks'
import { workspacePathExists } from '@/api/workspace'
import {
  formatItemTime,
  loadTaskActivity,
  planTime,
  ruleSummary,
  runTime,
} from '@/components/personal/activity'
import PersonalItemRow from '@/components/personal/PersonalItemRow.vue'
import { useAgentsStore } from '@/stores/agents'

// 空间页（Space 设计稿）：绑定一个真实目录作为项目工作区。
// 没有目录就不存在项目 —— 页面引导绑定，绝不虚构项目或活动。
const { t } = useI18n()
const router = useRouter()
const agents = useAgentsStore()

// ---------------------------------------------------------------------------
// 工作目录：核验结论只来自本次进程内的 workspacePathExists。重启恢复的目录
// 同样要重新核验，核验通过前不显示「已验证」。
// ---------------------------------------------------------------------------

const editing = ref(false)
const dirInput = ref('')
const dirError = ref<'invalidFormat' | 'invalid' | 'unverified' | null>(null)
type DirCheck = 'checking' | 'verified' | 'missing' | 'unverified'
const dirCheck = ref<DirCheck | null>(null)
const dirHint = computed(() => {
  if (dirError.value) return t(`desktop.home.space.${dirError.value}`)
  if (dirCheck.value) return t(`desktop.home.space.${dirCheck.value}`)
  return ''
})
const dirWarn = computed(
  () => Boolean(dirError.value) || dirCheck.value === 'missing' || dirCheck.value === 'unverified'
)
const dirInputEl = ref<HTMLInputElement | null>(null)

// 编辑器核验、绑定目录核验与活动读取各自带序号：输入变化、取消、重开或切换
// 目录都会推进序号，迟到的异步结果对不上序号即丢弃，不覆盖当前状态。
let editorSeq = 0
let dirSeq = 0
let activitySeq = 0
const dirBusy = ref(false)
const lastVerified = ref<string | null>(null)

function invalidateEditorCheck(): void {
  editorSeq++
  dirBusy.value = false
}

watch(dirInput, () => {
  // 输入已变化：之前的校验结论与在途核验都不再对应输入框内容。
  invalidateEditorCheck()
  dirError.value = null
})

function openEditor(): void {
  invalidateEditorCheck()
  dirInput.value = projectDir.value ?? ''
  dirError.value = null
  editing.value = true
  void nextTick(() => dirInputEl.value?.focus())
}

function cancelEditor(): void {
  invalidateEditorCheck()
  editing.value = false
  dirError.value = null
}

async function confirmDir(): Promise<void> {
  const value = dirInput.value.trim()
  if (!value || dirBusy.value) return
  if (!isAbsoluteTaskCwd(value)) {
    dirError.value = 'invalidFormat'
    return
  }
  const seq = ++editorSeq
  dirBusy.value = true
  dirError.value = null
  try {
    const exists = await workspacePathExists(value)
    if (seq !== editorSeq) return
    if (!exists) {
      dirError.value = 'invalid'
      return
    }
    lastVerified.value = value
    dirCheck.value = 'verified'
    setProjectDir(value)
    editing.value = false
  } catch {
    // 非桌面环境或命令不可用：明确「未验证」，不假装绑定成功。
    if (seq === editorSeq) dirError.value = 'unverified'
  } finally {
    if (seq === editorSeq) dirBusy.value = false
  }
}

/** 核验已绑定的目录现在是否仍是可用目录；过期的结论不落盘。 */
async function verifyBoundDir(dir: string): Promise<void> {
  const seq = ++dirSeq
  dirCheck.value = 'checking'
  try {
    const exists = await workspacePathExists(dir)
    if (seq !== dirSeq) return
    dirCheck.value = exists ? 'verified' : 'missing'
    if (exists) lastVerified.value = dir
  } catch {
    if (seq === dirSeq) dirCheck.value = 'unverified'
  }
}

/** 新对话：把项目上下文带入首页；未绑定或目录已不存在时先引导绑定。 */
function startProjectChat(): void {
  if (!projectDir.value || dirCheck.value === 'missing') {
    openEditor()
    return
  }
  requestHomeContext('project')
  void router.push('/home')
}

function goGroups(): void {
  void router.push('/agents')
}

// ---------------------------------------------------------------------------
// 空间活动：真实自动化计划与任务运行，只展示能确认归属于当前目录的记录。
// 归属依据只有两条 —— 群组绑定的目录就是任务的真实 cwd；运行跟随所属计划。
// 后端只在计划保存的 cwd 仍等于群组目录且成员可用时才让 issue 为空，因此带
// issue 的计划无法确认归属；其余无法确认的记录同样不显示，宁空不假。
// ---------------------------------------------------------------------------

interface ActivityItem {
  key: string
  icon: string
  title: string
  detail: string
  meta: string
  tone?: 'blue' | 'ok' | 'warn' | 'muted'
  open: () => void
}

const RUN_TONES: Record<Run['status'], ActivityItem['tone']> = {
  queued: 'muted',
  running: 'blue',
  completed: 'ok',
  failed: 'warn',
  stopped: 'muted',
  skipped: 'muted',
  interrupted: 'warn',
  pending: 'warn',
}

const RUN_LIMIT = 4
const plans = ref<PlanView[]>([])
const runs = ref<Run[]>([])
const activityLoaded = ref(false)
const loadError = ref('')

/** 目录等价键：统一分隔符并去掉末尾斜杠；Windows 盘符与 UNC 路径不区分大小写，POSIX 路径保持区分。 */
function dirKey(path: string): string {
  const trimmed = path.trim()
  const key = trimmed.replace(/[\\/]+/g, '/').replace(/\/+$/, '')
  const windows = /^[A-Za-z]:/.test(trimmed) || trimmed.startsWith('\\\\')
  return windows ? key.toLowerCase() : key
}

function groupCwdMatches(groupId: string, dir: string): boolean {
  const cwd = agents.groups.find(group => group.id === groupId)?.projectPath
  return !!cwd && dirKey(cwd) === dirKey(dir)
}

function planBelongsTo(plan: PlanView, dir: string): boolean {
  return !plan.issue && groupCwdMatches(plan.groupId, dir)
}

/** 有计划的运行随计划归属；试运行没有计划快照，只能按群组当前目录判断；计划已不在列表则无法确认。 */
function runBelongsTo(run: Run, dir: string, plansById: Map<string, PlanView>): boolean {
  if (!run.planId) return groupCwdMatches(run.groupId, dir)
  const plan = plansById.get(run.planId)
  return plan ? planBelongsTo(plan, dir) : false
}

function itemMeta(timestamp: number): string {
  const time = formatItemTime(timestamp)
  if (time.kind === 'yesterday') return `${t('desktop.home.time.yesterday')} ${time.text}`
  return time.text
}

function planDetail(plan: PlanView): string {
  const summary = ruleSummary(plan.rule)
  const kindText = t(`automation.kind.${summary.kindKey}`)
  if (summary.kindKey === 'weekly' && summary.weekday) {
    return `${kindText} ${t(`automation.wd${summary.weekday}`)} ${summary.time}`.trim()
  }
  if (summary.kindKey === 'once' && summary.date) return `${summary.date} ${summary.time}`
  return `${kindText} ${summary.time}`.trim()
}

function planItem(plan: PlanView): ActivityItem {
  return {
    key: `plan-${plan.id}`,
    icon: mdiClockOutline,
    title: plan.name,
    detail: planDetail(plan),
    meta: itemMeta(planTime(plan)),
    tone: 'blue',
    open: () => openTaskPlan(plan),
  }
}

function runItem(run: Run): ActivityItem {
  return {
    key: `run-${run.id}`,
    icon: mdiShieldCheckOutline,
    title: run.name,
    detail: t(`desktop.home.resume.run.${run.status}`),
    meta: itemMeta(runTime(run)),
    tone: RUN_TONES[run.status],
    open: () => openTaskCenter('', undefined, run.id),
  }
}

// 派生而非一次性快照：群组目录或语言稍后到位时列表自动跟上，不靠重读。
const activityItems = computed<ActivityItem[]>(() => {
  const dir = projectDir.value
  if (!dir) return []
  const plansById = new Map<string, PlanView>(plans.value.map(plan => [plan.id, plan]))
  const ownRuns = runs.value.filter(run => runBelongsTo(run, dir, plansById))
  return [
    ...plans.value.filter(plan => planBelongsTo(plan, dir)).map(planItem),
    ...ownRuns.slice(0, RUN_LIMIT).map(runItem),
  ]
})
const hasRecords = computed(() => plans.value.length > 0 || runs.value.length > 0)
/** 有记录但都确认不了归属时说明原因，不笼统地说「还没有记录」。 */
const activityEmptyText = computed(() => {
  const key = hasRecords.value ? 'activityUnconfirmed' : 'activityEmpty'
  return t(`desktop.home.space.${key}`)
})
/** 群组目录已加载，或加载已结束（失败同样不再等待）。 */
const groupsSettled = computed(() => agents.initialized || !agents.loading)
/** 活动数据与群组目录都到位后，才下「没有记录」或「无法确认归属」的结论。 */
const activityReady = computed(() => activityLoaded.value && groupsSettled.value)

async function loadActivity(): Promise<void> {
  const dir = projectDir.value
  if (!dir) return
  const seq = ++activitySeq
  activityLoaded.value = false
  const activity = await loadTaskActivity()
  if (seq !== activitySeq || projectDir.value !== dir) return
  plans.value = activity.data?.plans ?? []
  runs.value = activity.data?.runs ?? []
  loadError.value = activity.error
    ? t('desktop.home.space.activityLoadFailed', { reason: activity.error })
    : ''
  activityLoaded.value = true
}

watch(
  projectDir,
  dir => {
    // 目录切换或解除：在途核验与活动读取全部作废，旧目录的记录立即清空。
    dirSeq++
    activitySeq++
    plans.value = []
    runs.value = []
    loadError.value = ''
    activityLoaded.value = false
    if (!dir) {
      dirCheck.value = null
      return
    }
    // 刚由编辑器核验通过的目录不重复核验。
    if (dirCheck.value !== 'verified' || lastVerified.value !== dir) void verifyBoundDir(dir)
    void loadActivity()
  },
  { immediate: true }
)

onBeforeUnmount(() => {
  editorSeq++
  dirSeq++
  activitySeq++
})

onMounted(() => {
  void initProjectWorkspace()
  void agents.init().catch(() => undefined)
})
</script>

<style scoped>
.space-page {
  display: flex;
  flex-direction: column;
  gap: 20px;
  width: 100%;
  max-width: 900px;
  min-width: 0;
  margin: 0 auto;
  padding: 16px 36px 60px;
  overflow-y: auto;
  font-family: var(--jedi-font-ui);
  color: var(--text);
}

.space-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
  padding-top: 6px;
}

.space-title {
  display: flex;
  align-items: center;
  gap: 15px;
  min-width: 0;
}

.space-tile {
  display: inline-grid;
  place-items: center;
  width: 52px;
  height: 52px;
  flex-shrink: 0;
  border-radius: 14px;
  background: rgb(var(--accent-rgb) / 0.1);
  color: var(--accent);
}

.space-title h1 {
  margin: 0;
  font-size: 27px;
  font-weight: 600;
  letter-spacing: -0.6px;
  overflow-wrap: anywhere;
}

.space-title small {
  display: block;
  margin-top: 3px;
  font-size: 13px;
  color: var(--text-muted);
}

/* 按钮（设计稿 .primary / .outline） */
.space-primary {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  min-height: 44px;
  padding: 0 16px;
  border: 0;
  border-radius: 10px;
  background: var(--accent);
  color: var(--on-accent, #fff);
  font: inherit;
  font-weight: 600;
  cursor: pointer;
  transition: filter var(--motion-fast) ease;
}

.space-primary:hover {
  filter: brightness(0.92);
}

.space-primary:disabled {
  filter: none;
  opacity: 0.5;
  cursor: default;
}

.space-primary--small {
  min-height: 40px;
  padding: 0 13px;
}

.space-outline {
  display: inline-flex;
  align-items: center;
  min-height: 44px;
  padding: 0 15px;
  border: 1px solid var(--border);
  border-radius: 10px;
  background: var(--bg);
  color: var(--text);
  font: inherit;
  cursor: pointer;
  transition: border-color var(--motion-fast) ease, color var(--motion-fast) ease,
    background-color var(--motion-fast) ease;
}

.space-outline:hover {
  border-color: var(--border-strong);
  background: rgb(var(--accent-rgb) / 0.06);
  color: var(--accent);
}

.space-primary:focus-visible,
.space-outline:focus-visible,
.mode-card:focus-visible,
.space-link:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

/* 工作目录盒 */
.dir-box {
  display: flex;
  flex-direction: column;
  gap: 14px;
  padding: 18px;
  border: 1px solid var(--border);
  border-radius: 13px;
  background: var(--bg);
}

.dir-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}

.dir-info {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.dir-info b {
  font-size: 14px;
  font-weight: 600;
}

.dir-path {
  margin-top: 3px;
  font-family: var(--jedi-font-mono);
  font-size: 12px;
  color: var(--text-muted);
  overflow-wrap: anywhere;
}

.dir-path--missing {
  color: var(--warning);
}

.dir-editor {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}

.dir-input {
  flex: 1 1 260px;
  min-width: 0;
  min-height: 44px;
  padding: 10px 13px;
  border: 1px solid var(--border-strong);
  border-radius: 9px;
  background: var(--bg);
  color: inherit;
  font-family: var(--jedi-font-mono);
  font-size: 12px;
}

.dir-input:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 0;
}

.dir-actions {
  display: flex;
  align-items: center;
  gap: 8px;
}

.dir-hint {
  margin: 0;
  font-size: 13px;
  color: var(--text-muted);
}

.dir-hint--warn {
  color: var(--warning);
}

/* 协作方式 */
.modes-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
  margin-top: 4px;
}

.modes-head h2,
.activity h2 {
  margin: 0;
  font-size: 16px;
  font-weight: 600;
}

.space-link {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-height: 36px;
  padding: 0 10px;
  border-radius: 9px;
  color: var(--accent);
  font-size: 14px;
  text-decoration: none;
}

.space-link:hover {
  background: rgb(var(--accent-rgb) / 0.08);
}

.modes {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(245px, 100%), 1fr));
  gap: 16px;
}

.mode-card {
  display: flex;
  align-items: flex-start;
  gap: 14px;
  padding: 18px;
  border: 1px solid var(--border);
  border-radius: 13px;
  background: var(--bg);
  color: inherit;
  font: inherit;
  text-align: left;
  cursor: pointer;
  transition: border-color var(--motion-fast) ease, box-shadow var(--motion-fast) ease;
}

.mode-card:hover {
  border-color: var(--border-strong);
  box-shadow: var(--shadow-md);
}

.mode-card > :deep(.v-icon) {
  color: var(--accent);
  flex-shrink: 0;
}

.mode-text {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}

.mode-text b {
  font-size: 15px;
  font-weight: 600;
}

.mode-text small {
  font-size: 13px;
  color: var(--text-muted);
}

/* 空间活动 */
.activity {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin-top: 4px;
}

.activity-note,
.activity-empty {
  margin: 4px 8px;
  font-size: 13px;
  color: var(--text-muted);
}

.activity-error {
  margin: 4px 8px;
  font-size: 12px;
  color: var(--warning);
  overflow-wrap: anywhere;
}

@media (max-width: 700px) {
  .space-page {
    padding: 8px 20px 40px;
    gap: 14px;
  }

  .modes {
    grid-template-columns: 1fr;
  }
}
</style>
