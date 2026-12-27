<template>
  <v-dialog :model-value="true" max-width="720" scrollable @update:model-value="emit('close')">
    <v-card class="agents-dialog auto-card" data-testid="automation-panel">
      <header class="auto-header">
        <h2>{{ t('automation.title') }}</h2>
        <div class="auto-tabs">
          <button type="button" class="agents-button" :class="{ primary: tab === 'draft' }" :disabled="busy" @click="tab = 'draft'">
            {{ t('automation.tabDraft') }}
          </button>
          <button type="button" class="agents-button" :class="{ primary: tab === 'list' }" :disabled="busy" @click="tab = 'list'">
            {{ t('automation.tabList') }}
          </button>
        </div>
        <button type="button" class="agents-icon-button quiet" :aria-label="t('common.close')" @click="emit('close')">
          <v-icon :icon="mdiClose" size="20" aria-hidden="true" />
        </button>
      </header>

      <div v-if="error" class="agents-error" role="alert" data-testid="automation-error">
        <v-icon :icon="mdiAlertCircleOutline" size="18" aria-hidden="true" />
        <p>{{ error }}</p>
      </div>
      <p v-if="listError" class="agents-field-error" role="alert">{{ listError }}</p>

      <div v-show="tab === 'draft'" class="auto-body">
        <div class="auto-field">
          <label for="automation-instruction" class="agents-field-label">{{ t('automation.instruction') }}</label>
          <div class="auto-prompt">
            <input id="automation-instruction" v-model="instruction" class="agents-input" :placeholder="t('automation.example')" @keydown.enter.prevent="applyDraftText(instruction)" />
            <button class="agents-button" type="button" :disabled="!instruction.trim() || busy" @click="applyDraftText(instruction)">{{ t('automation.parse') }}</button>
          </div>
        </div>
        <div class="auto-field">
          <label class="agents-field-label" for="automation-name">{{ t('automation.name') }}</label>
          <input id="automation-name" v-model="draft.name" class="agents-input" type="text" autocomplete="off" maxlength="80" :placeholder="t('automation.namePlaceholder')" />
        </div>
        <div class="auto-grid">
          <div class="auto-field">
            <label class="agents-field-label" for="automation-group">{{ t('automation.group') }}</label>
            <select id="automation-group" v-model="draft.groupId" class="agents-input">
              <option value="" disabled>{{ t('automation.pickGroup') }}</option>
              <option v-for="g in groups" :key="g.id" :value="g.id">{{ g.name }}</option>
            </select>
          </div>
          <div class="auto-field">
            <label class="agents-field-label" for="automation-member">{{ t('automation.member') }}</label>
            <select id="automation-member" v-model="draft.memberId" class="agents-input" :disabled="!members.length">
              <option value="" disabled>{{ members.length ? t('automation.pickMember') : t('automation.noMembers') }}</option>
              <option v-for="m in members" :key="m.id" :value="m.id">{{ m.name }} · {{ m.role }}</option>
            </select>
          </div>
        </div>

        <div class="auto-field">
          <p class="agents-field-label">{{ t('automation.schedule') }}</p>
          <div class="auto-grid">
            <select class="agents-input" :aria-label="t('automation.schedule')" :value="draft.rule.kind" @change="onKindChange">
              <option v-for="kind in KINDS" :key="kind" :value="kind">{{ t(`automation.kind.${kind}`) }}</option>
            </select>
            <input v-model="draft.rule.time" class="agents-input" type="time" :aria-label="t('automation.time')" />
            <input v-if="draft.rule.kind === 'once'" v-model="draft.rule.date" class="agents-input" type="date" :aria-label="t('automation.date')" />
          </div>
          <div v-if="draft.rule.kind === 'weekly'" class="auto-weekdays">
            <button v-for="n in 7" :key="n" type="button" class="agents-button" :aria-pressed="draft.rule.weekdays.includes(n)" @click="toggleWeekday(n)">
              {{ t(`automation.wd${n}`) }}
            </button>
          </div>
          <p class="agents-field-hint">{{ t('automation.preview') }}</p>
          <ol v-if="previewTimes.length" class="auto-preview" data-testid="automation-preview">
            <li v-for="(sec, i) in previewTimes" :key="i">{{ fmtTime(sec, draft.rule.timezone) }}</li>
          </ol>
          <p v-else class="agents-field-hint">{{ t('automation.previewHint') }}</p>
        </div>

        <div class="auto-grid">
          <div class="auto-field">
            <label class="agents-field-label" for="automation-tz">{{ t('automation.timezone') }}</label>
            <input id="automation-tz" v-model="draft.rule.timezone" class="agents-input" type="text" autocomplete="off" :placeholder="SYSTEM_TZ" />
          </div>
          <div class="auto-field">
            <label class="agents-field-label" for="automation-missed">{{ t('automation.missed') }}</label>
            <select id="automation-missed" v-model="draft.missed" class="agents-input">
              <option value="latest">{{ t('automation.missedLatest') }}</option>
              <option value="skip">{{ t('automation.missedSkip') }}</option>
            </select>
          </div>
          <div class="auto-field">
            <label class="agents-field-label" for="automation-notify">{{ t('automation.notify') }}</label>
            <select id="automation-notify" v-model="draft.notify" class="agents-input">
              <option value="always">{{ t('automation.notifyAlways') }}</option>
              <option value="failure">{{ t('automation.notifyFailure') }}</option>
              <option value="silent">{{ t('automation.notifySilent') }}</option>
            </select>
          </div>
        </div>

        <div class="auto-confirm">
          <p class="agents-field-hint">{{ t('automation.privacy') }}</p>
          <p v-if="capabilityError" class="agents-field-error" role="alert">{{ capabilityError }}</p>
          <p v-else-if="capability?.evidence" class="auto-meta">
            {{ capability.evidence.probedVersion }} · {{ capability.evidence.exe }}
          </p>
          <p v-if="capabilityReason" class="agents-field-error" role="alert">{{ capabilityReason }}</p>
          <p v-if="group" class="auto-target">
            <strong>{{ group.name }}</strong>
            <span class="auto-meta">{{ t('automation.projectLabel') }}: {{ group.projectPath || '—' }}</span>
            <button type="button" class="agents-button quiet" @click="emit('openGroup', group.id)">{{ t('automation.openGroup') }}</button>
          </p>
          <p v-if="previewError" class="agents-field-error" role="alert">{{ previewError }}</p>
          <p v-if="missing.length" class="agents-field-error" role="alert" data-testid="automation-missing">
            {{ t('automation.missingPrefix') }}: {{ missing.join(' · ') }}
          </p>
          <div v-if="staleText" class="agents-field-error" role="alert" data-testid="automation-stale">
            <p>{{ t('automation.staleText') }}</p>
            <button type="button" class="agents-button quiet" data-testid="automation-stale-manual" @click="resetToManual">
              {{ t('automation.backToManual') }}
            </button>
          </div>
          <div class="auto-actions">
            <button type="button" class="agents-button" :disabled="!ready || staleText || !!(trialRun && canStop(trialRun))" data-testid="automation-trial" @click="trial">
              {{ busy && trialRequested ? t('automation.trialRunning') : t('automation.trial') }}
            </button>
            <button type="button" class="agents-button primary" :disabled="!ready || staleText" data-testid="automation-confirm" @click="confirmEnable">
              {{ t('automation.confirmEnable') }}
            </button>
          </div>
          <p class="agents-field-hint">{{ t('automation.trialHint') }}</p>
        </div>

        <div v-if="trialRun" class="auto-trial" data-testid="automation-trial-result">
          <p class="agents-field-label">{{ t('automation.trialResult') }} · {{ t(`automation.status.${trialRun.status}`) }}</p>
          <button v-if="canStop(trialRun)" type="button" class="agents-button" @click="runAction('stop',trialRun.id)">{{ t('automation.action.stop') }}</button>
          <pre v-if="trialRun.output" class="auto-output">{{ trialRun.output }}</pre>
          <p v-else-if="trialRun.error" class="agents-field-error" role="alert">{{ trialRun.error }}</p>
          <p v-else class="agents-field-hint">{{ t('automation.trialEmpty') }}</p>
        </div>
      </div>

      <div v-show="tab === 'list'" class="auto-body">
        <p class="agents-field-label">{{ t('automation.plansTitle') }}</p>
        <p v-if="!list.plans.length" class="agents-field-hint">{{ t('automation.plansEmpty') }}</p>
        <ul class="auto-rows">
          <li v-for="plan in list.plans" :key="plan.id" class="auto-row" :data-testid="`automation-plan-${plan.id}`">
            <div class="auto-row-main">
              <strong>{{ plan.name }}</strong>
              <span v-if="!plan.enabled" class="agents-badge">{{ t('automation.paused') }}</span>
              <span v-if="plan.issue" class="agents-badge is-danger" role="alert">{{ t('automation.needsAttention') }}: {{ plan.issue }}</span>
              <span class="auto-meta">{{ groupName(plan.groupId) }} · {{ memberName(plan.groupId, plan.memberId) }}</span>
              <span v-if="plan.nextDue !== null" class="auto-meta">
                {{ t('automation.nextDue', { time: fmtTime(plan.nextDue, plan.rule.timezone), timezone: plan.rule.timezone }) }}
              </span>
            </div>
            <div class="auto-row-actions">
              <button type="button" class="agents-button quiet" :disabled="busy" @click="runAction('run', plan.id)">{{ t('automation.action.run') }}</button>
              <button type="button" class="agents-button quiet" :disabled="busy" @click="runAction(plan.enabled ? 'pause' : 'resume', plan.id)">
                {{ t(plan.enabled ? 'automation.action.pause' : 'automation.action.resume') }}
              </button>
              <button type="button" class="agents-button quiet" :disabled="busy" @click="loadPlan(plan)">{{ t('automation.action.edit') }}</button>
              <template v-if="confirmDeleteId === plan.id">
                <span class="agents-field-error">{{ t('automation.deleteHint') }}</span>
                <button type="button" class="agents-button danger" :disabled="busy" @click="deletePlan(plan.id)">{{ t('automation.deleteConfirm') }}</button>
                <button type="button" class="agents-button quiet" @click="confirmDeleteId = ''">{{ t('common.cancel') }}</button>
              </template>
              <button v-else type="button" class="agents-button quiet" :disabled="busy" @click="confirmDeleteId = plan.id">{{ t('automation.action.del') }}</button>
            </div>
          </li>
        </ul>

        <p class="agents-field-label">{{ t('automation.runsTitle') }}</p>
        <p v-if="!runsSorted.length" class="agents-field-hint">{{ t('automation.runsEmpty') }}</p>
        <ul class="auto-rows">
          <li
            v-for="run in runsSorted"
            :key="run.id"
            class="auto-row"
            :ref="el => setRunEl(run.id, el)"
            :data-testid="`automation-run-${run.id}`"
          >
            <button type="button" class="auto-run-toggle" :aria-expanded="detailId === run.id" @click="detailId = detailId === run.id ? '' : run.id">
              <strong>{{ run.name }}</strong>
              <span v-if="run.noticeUnread" class="agents-badge is-danger" data-testid="automation-run-unread">{{ t('automation.unread') }}</span>
              <span class="agents-badge" :class="badgeClass(run.status)">{{ t(`automation.status.${run.status}`) }}</span>
              <span class="auto-meta">{{ t(`automation.trigger.${run.trigger}`) }} · {{ fmtTime(run.due, runTz(run)) }}</span>
              <span class="auto-meta">{{ groupName(run.groupId) }}</span>
              <span v-if="run.delivered" class="agents-badge is-success">{{ t('automation.delivered') }}</span>
              <span v-else-if="canDeliver(run)" class="agents-badge is-warning">{{ t('automation.notDelivered') }}</span>
            </button>
            <div v-if="detailId === run.id" class="auto-detail">
              <div class="auto-row-actions">
                <button v-if="canStop(run)" type="button" class="agents-button quiet" :disabled="busy" @click="runAction('stop', run.id)">{{ t('automation.action.stop') }}</button>
                <button v-if="canRetry(run)" type="button" class="agents-button quiet" :disabled="busy" @click="runAction('retry', run.id)">{{ t('automation.action.retry') }}</button>
                <button v-if="canDeliver(run)" type="button" class="agents-button quiet" :disabled="busy" @click="runAction('deliver', run.id)">{{ t('automation.action.deliver') }}</button>
                <button v-if="canSkip(run)" type="button" class="agents-button quiet" :disabled="busy" @click="runAction('skip', run.id)">{{ t('automation.action.skip') }}</button>
                <span class="agents-badge">{{ run.delivered ? t('automation.delivered') : t('automation.notDelivered') }}</span>
              </div>
              <p v-if="run.error" class="agents-field-error" role="alert">{{ t('automation.errorLabel') }}: {{ run.error }}</p>
              <pre v-if="run.output" class="auto-output">{{ run.output }}</pre>
            </div>
          </li>
        </ul>
      </div>
    </v-card>
  </v-dialog>
</template>

<script setup lang="ts">
import { mdiAlertCircleOutline, mdiClose } from '@mdi/js'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { driverFor } from '@/agent/hub/registry'
import { describeTaskCapability, evaluateTaskCapability } from '@/agent/hub/taskCapabilities'
import { nativeCodexMembers, parseTaskDraft } from '@/agent/taskDraft'
import {
  type AutomationCapability,
  type Plan,
  type PlanView,
  personalTasks,
  type Rule,
  type Run,
  type TaskList,
} from '@/api/personalTasks'
import { useAgentHubStore } from '@/stores/agentHub'
import type { AgentGroup } from '@/types/agents'

const props = defineProps<{
  groups: AgentGroup[]
  initialGroupId?: string
  initialText?: string
  initialRunId?: string
  /** 入口序号：同一 runId 反复进入（重复点击同一通知）也要重新聚焦一次。 */
  entrySeq?: number
}>()
const emit = defineEmits<{ close: []; openGroup: [groupId: string] }>()
const { t, locale } = useI18n()

const KINDS: Rule['kind'][] = ['once', 'daily', 'weekdays', 'weekly']
const SYSTEM_TZ = Intl.DateTimeFormat().resolvedOptions().timeZone

const tab = ref<'draft' | 'list'>(props.initialText ? 'draft' : 'list')
const list = ref<TaskList>({ plans: [], runs: [] })
const listError = ref('')
const error = ref('')
const busy = ref(false)
const trialRequested = ref(false)
const trialId = ref('')
// 发起试运行时的草稿快照：草稿再改动后旧结果不再展示（A08）。
const trialSnapshot = ref('')
const editing = ref(false)
const instruction = ref(props.initialText ?? '')
// 当前草稿由哪段指令解析而来；文本再改动即视为过期，禁止拿上一次的目标确认。
const parsedFrom = ref('')
const previewError = ref('')
const hub = useAgentHubStore()
const capability = ref<AutomationCapability>()
const capabilityError = ref('')
// 自动化能力以服务端预检为准（A14）：证据与已验证版本都来自后端，面板只负责
// 把用户选择的成员/引擎与服务端绑定对上，对不上或没有证据一律拒绝。
const capabilityReason = computed(() => {
  const cap = capability.value
  if (!cap) return ''
  if (!cap.enabled || !cap.evidence) return cap.reason || t('automation.noMembers')
  const candidate = members.value.find(m => m.id === draft.value.memberId)
  if (!candidate) return ''
  const engine = hub.engines.find(e => e.id === candidate.engineId)
  const driver = engine && driverFor(engine)
  if (!engine || !driver) return t('automation.noMembers')
  // 只评估自动化这一槽：展示层用服务端证据校验用户选择，不重算其他槽位。
  const row = describeTaskCapability(
    evaluateTaskCapability(
      {
        engine,
        capabilities: driver.capabilities,
        requestedEngineId: candidate.engineId,
        cwd: group.value?.projectPath,
        // 版本允许列表唯一来源：服务端实测过的版本。
        policy: { verifiedVersions: [cap.evidence.probedVersion] },
        evidence: cap.evidence,
      },
      'automation'
    )
  )
  return row.ok ? '' : locale.value.startsWith('zh') ? row.reasonLabelZh : row.reasonLabelEn
})
const ready = computed(
  () =>
    !busy.value &&
    !!capability.value &&
    !capabilityReason.value &&
    !missing.value.length &&
    !!previewTimes.value.length
)
const confirmDeleteId = ref('')
const detailId = ref('')
// 通知/群报告入口的待滚动目标：目标行真实渲染后滚动一次即清除，轮询不重滚。
const focusPending = ref('')
// 页面可见性：隐藏时保持站内未读，不自动清除（A12/PA-06）。
const pageVisible = ref(!document.hidden)
function onVisibleChange() {
  pageVisible.value = !document.hidden
}
const previewTimes = ref<number[]>([])
let timer = 0
let previewSeq = 0

function emptyDraft(): Plan {
  return {
    id: crypto.randomUUID(),
    name: '',
    groupId: props.initialGroupId ?? '',
    memberId: '',
    rule: { kind: 'daily', time: '', timezone: SYSTEM_TZ, weekdays: [], date: null },
    missed: 'latest',
    notify: 'always',
  }
}
const draft = ref<Plan>(emptyDraft())

const group = computed(() => props.groups.find(g => g.id === draft.value.groupId))
// 与解析共用同一个“原生 Codex 成员”判定（taskDraft.nativeCodexMembers）。
const members = computed(() => (group.value ? nativeCodexMembers(group.value) : []))
watch(members, all => {
  if (!all.some(m => m.id === draft.value.memberId)) draft.value.memberId = ''
})

// 指令被改写或清空即与草稿脱节：禁止拿上一次解析的目标试运行或确认（A07/A08）。
// 从未解析过的纯手动草稿不受限，保留手动新建与编辑。
const staleText = computed(() => instruction.value.trim() !== parsedFrom.value)

const missing = computed(() => {
  const rule = draft.value.rule
  const out: string[] = []
  if (!draft.value.name.trim()) out.push(t('automation.name'))
  if (!group.value) out.push(t('automation.group'))
  else if (!group.value.projectPath) out.push(t('automation.projectLabel'))
  if (!members.value.some(m => m.id === draft.value.memberId)) out.push(t('automation.member'))
  if (!/^\d{2}:\d{2}$/.test(rule.time)) out.push(t('automation.time'))
  if (!rule.timezone) out.push(t('automation.timezone'))
  if (rule.kind === 'once' && !rule.date) out.push(t('automation.date'))
  if (rule.kind === 'weekly' && !rule.weekdays.length) out.push(t('automation.weekdays'))
  return out
})
const ruleReady = computed(() => {
  const rule = draft.value.rule
  return (
    /^\d{2}:\d{2}$/.test(rule.time) &&
    !!rule.timezone &&
    (rule.kind !== 'once' || !!rule.date) &&
    (rule.kind !== 'weekly' || rule.weekdays.length > 0)
  )
})

function applyRule(part: Partial<Rule>) {
  const rule = { ...draft.value.rule, ...part }
  rule.weekdays =
    rule.kind === 'weekly'
      ? [...new Set(rule.weekdays)].sort((a, b) => a - b)
      : rule.kind === 'weekdays'
        ? [1, 2, 3, 4, 5]
        : []
  rule.date = rule.kind === 'once' ? (rule.date ?? null) : null
  draft.value.rule = rule
}
function onKindChange(event: Event) {
  applyRule({ kind: (event.target as HTMLSelectElement).value as Rule['kind'] })
}
function toggleWeekday(n: number) {
  const days = new Set(draft.value.rule.weekdays)
  if (days.has(n)) days.delete(n)
  else days.add(n)
  applyRule({ weekdays: [...days] })
}

function resetTrial() {
  trialRequested.value = false
  trialId.value = ''
  trialSnapshot.value = ''
}

function applyDraftText(text: string) {
  if (!text.trim()) return
  const { rule, ...fields } = parseTaskDraft(text, props.groups, props.initialGroupId)
  const fresh = emptyDraft()
  // 重新解析按新文本重建全部字段，歧义字段留空待选；仅在编辑已有计划时保留
  // 该计划的 ID 与替换语义（编辑身份不因重新解析丢失，A08）。
  draft.value = { ...fresh, groupId: '', ...fields, id: editing.value ? draft.value.id : fresh.id }
  parsedFrom.value = text.trim()
  resetTrial()
  if (rule) applyRule(rule)
}

async function loadPreview() {
  const seq = ++previewSeq
  previewError.value = ''
  previewTimes.value = []
  if (!ruleReady.value) {
    previewTimes.value = []
    return
  }
  try {
    const times = await personalTasks<number[]>({ op: 'preview', rule: snapshotRule() })
    if (seq === previewSeq) {
      previewTimes.value = times
      if (!times.length) previewError.value = t('automation.past')
    }
  } catch (e) {
    if (seq === previewSeq) previewError.value = String(e)
  }
}
watch(
  () => JSON.stringify(draft.value.rule),
  () => {
    void loadPreview()
  },
  { immediate: true }
)

function snapshotRule(): Rule {
  return { ...draft.value.rule, weekdays: [...draft.value.rule.weekdays] }
}
function snapshotPlan(): Plan {
  return { ...draft.value, rule: snapshotRule() }
}
function loadPlan(plan: PlanView) {
  draft.value = { ...plan, rule: { ...plan.rule, weekdays: [...plan.rule.weekdays] } }
  resetTrial()
  instruction.value = ''
  parsedFrom.value = ''
  editing.value = true
  tab.value = 'draft'
}

// 显式放弃解析结果、回到纯手动填写：草稿整体重置（编辑中保留计划身份），
// 确认与试运行不再关联任何已过期的指令目标（A07）。
function resetToManual() {
  const fresh = emptyDraft()
  draft.value = { ...fresh, id: editing.value ? draft.value.id : fresh.id }
  instruction.value = ''
  parsedFrom.value = ''
  resetTrial()
}

async function act(fn: () => Promise<unknown>) {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try {
    await fn()
  } catch (e) {
    error.value = (e instanceof Error ? e.message : String(e)) || t('automation.actionFailed')
  } finally {
    busy.value = false
  }
}
const rid = () => crypto.randomUUID()
async function runAction(op: string, id: string) {
  await act(() => personalTasks({ op, id, requestId: rid() }))
  await refresh()
}
async function confirmEnable() {
  if (!ready.value || staleText.value) return
  await act(async () => {
    await personalTasks({
      op: 'save',
      replace: editing.value,
      plan: snapshotPlan(),
      requestId: rid(),
    })
    editing.value = false
    draft.value = emptyDraft()
    trialId.value = ''
    trialSnapshot.value = ''
    instruction.value = ''
    parsedFrom.value = ''
    tab.value = 'list'
  })
  await refresh()
}
async function trial() {
  if (!ready.value || staleText.value) return
  trialRequested.value = true
  await act(async () => {
    const plan = snapshotPlan()
    trialId.value = await personalTasks<string>({ op: 'trial', plan, requestId: rid() })
    // 记录发出时的草稿；期间或之后的改动都会让旧试运行结果不再展示（A08）。
    trialSnapshot.value = JSON.stringify(plan)
    await refresh()
  })
}
async function deletePlan(id: string) {
  confirmDeleteId.value = ''
  await runAction('delete', id)
}

let listRequest = 0
async function refresh() {
  const request = ++listRequest
  try {
    // 展开中的记录随查询显式附带：超出服务端窗口的旧记录也能持续定位与查看
    // （A12/PA-06）。只携带当前展开的单个 runId，由后端参数化限量返回。
    const runId = detailId.value
    const result = await personalTasks<TaskList>(runId ? { op: 'list', runId } : { op: 'list' })
    if (request !== listRequest) return
    list.value = result
    listError.value = ''
  } catch {
    if (request === listRequest) listError.value = t('automation.loadFailed')
  }
}
onMounted(() => {
  document.addEventListener('visibilitychange', onVisibleChange)
  if (props.initialText?.trim()) applyDraftText(props.initialText)
  // 通知与群报告入口凭稳定 runId 定位：落在运行列表并展开该记录，
  // 受阻原因（A13）与重发入口随详情一起可见；列表尚未取回时后续 5 秒轮询补上。
  if (props.initialRunId) focusRun(props.initialRunId)
  void personalTasks<AutomationCapability>({ op: 'capability' })
    .then(result => {
      capability.value = result
    })
    .catch(e => {
      capabilityError.value = String(e)
    })
  void refresh()
  timer = window.setInterval(() => {
    void refresh()
  }, 5000)
})
onUnmounted(() => {
  document.removeEventListener('visibilitychange', onVisibleChange)
  window.clearInterval(timer)
})

// 通知与群报告入口在面板已打开时到达也要切换到目标运行（A12/PA-06）：
// 只改列表页签与展开项，不碰草稿、指令或试运行状态，未提交草稿得以保留。
// 以入口序号为源：反复点击同一通知（runId 不变）同样触发重新聚焦。
watch(
  () => props.entrySeq,
  () => {
    if (!props.initialRunId) return
    tab.value = 'list'
    focusRun(props.initialRunId)
    void refresh()
  }
)

// 入口切换到目标运行：展开并等待目标行真实渲染后滚动（见 runsSorted 之后的
// watcher）；列表未取回时轮询刷新补上。行元素经模板函数 ref 定位，不做任何
// DOM 选择器字符串拼接，也不把 data-testid 当生产定位器。
const runEls = new Map<string, Element>()
function setRunEl(id: string, el: unknown) {
  if (el) runEls.set(id, el as Element)
  else runEls.delete(id)
}
function focusRun(id: string) {
  detailId.value = id
  focusPending.value = id
}

async function markRunRead(id: string) {
  const run = list.value.runs.find(item => item.id === id)
  if (run) run.noticeUnread = false
  try {
    await personalTasks({ op: 'read', id })
  } catch {
    // 下一轮轮询会带回真实未读状态并再次尝试；查看本身不阻塞。
  }
}

// 试运行反馈只匹配当前草稿：草稿任何字段改动后旧结果不再出现（A08）。
const trialRun = computed(() => {
  if (staleText.value || !trialId.value || trialSnapshot.value !== JSON.stringify(snapshotPlan()))
    return undefined
  return list.value.runs.find(run => run.trigger === 'trial' && run.id === trialId.value)
})
// 运行列表默认只渲染最近 50 条；通知/群报告定位的旧记录不在窗口内时，以
// 展开行钉在末尾补渲染，保证入口点击后目标行真实存在（A12/PA-06）。
const runsSorted = computed(() => {
  const rows = list.value.runs.filter(run => run.trigger !== 'trial')
  const visible = rows.slice(0, 50)
  const focused = detailId.value ? rows.find(run => run.id === detailId.value) : undefined
  if (focused && !visible.includes(focused)) visible.push(focused)
  return visible
})

// 仅显式查看对应记录才清除站内未读（A12/PA-06）：列表页签、页面可见、目标
// 存在、行已进入渲染列表且详情展开，齐备才按该 runId 标已读。页面隐藏、草稿
// 页、目标缺失或未展开都保持未读；渲染完成后的下一帧才滚动与发送。滚动只随
// focusPending 发生一次，轮询刷新不会反复滚动。
watch(
  [detailId, focusPending, runsSorted, tab, pageVisible],
  () => {
    const id = detailId.value
    if (focusPending.value && focusPending.value !== id) focusPending.value = ''
    if (!id || tab.value !== 'list' || !pageVisible.value) return
    if (!runsSorted.value.some(run => run.id === id)) return
    void nextTick(() => {
      if (detailId.value !== id) return
      const row = runEls.get(id)
      if (!row) return
      if (focusPending.value === id) {
        row.scrollIntoView({ block: 'nearest' })
        focusPending.value = ''
      }
      const run = list.value.runs.find(item => item.id === id)
      if (run?.noticeUnread) void markRunRead(id)
    })
  },
  { flush: 'post' }
)
const canStop = (r: Run) => r.status === 'queued' || r.status === 'running'
const canRetry = (r: Run) => ['failed', 'interrupted', 'pending', 'stopped'].includes(r.status)
const canDeliver = (r: Run) => r.trigger !== 'trial' && r.status === 'completed' && !r.delivered
const canSkip = (r: Run) => r.status === 'pending'
function badgeClass(status: Run['status']) {
  if (status === 'completed') return 'is-success'
  if (status === 'failed') return 'is-danger'
  if (status === 'stopped' || status === 'skipped' || status === 'interrupted') return 'is-warning'
  return 'is-active'
}
function groupName(groupId: string) {
  return props.groups.find(g => g.id === groupId)?.name ?? groupId
}
function memberName(groupId: string, memberId: string) {
  return (
    props.groups.find(g => g.id === groupId)?.members.find(m => m.id === memberId)?.name ?? memberId
  )
}
function runTz(run: Run) {
  return list.value.plans.find(p => p.id === run.planId)?.rule.timezone ?? SYSTEM_TZ
}
function fmtTime(sec: number, timezone: string) {
  try {
    return new Intl.DateTimeFormat(locale.value === 'zh' ? 'zh-CN' : 'en-US', {
      timeZone: timezone,
      dateStyle: 'medium',
      timeStyle: 'short',
    }).format(new Date(sec * 1000))
  } catch {
    return `${new Date(sec * 1000).toISOString()} (UTC)`
  }
}
</script>

<style scoped>
.auto-prompt { display: flex; gap: 8px; align-items: center; }
.auto-prompt input { flex: 1; min-width: 0; }
.auto-card { max-height: min(88vh, 820px); font-size: 13px; overflow-wrap: anywhere; display: flex; flex-direction: column; gap: 12px; padding: 20px; }
.auto-header { display: flex; align-items: center; gap: 12px; }
.auto-header h2 { flex: 1; margin: 0; font-size: 18px; }
.auto-tabs { display: flex; gap: 8px; }
.auto-body { display: flex; min-height: 0; flex-direction: column; gap: 12px; overflow-y: auto; padding: 3px 6px 4px 3px; }
.auto-body > * { flex-shrink: 0; }
.auto-weekdays button[aria-pressed="true"] { background: var(--accent); color: #fff; }
.auto-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(160px, 1fr)); gap: 12px; }
.auto-field { display: flex; flex-direction: column; gap: 4px; }
.auto-weekdays { display: flex; flex-wrap: wrap; gap: 6px; }
.auto-preview { margin: 0; padding-left: 20px; }
.auto-confirm { display: flex; flex-direction: column; gap: 8px; border-top: 1px solid rgba(128, 128, 128, 0.25); padding-top: 12px; }
.auto-target { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin: 0; }
.auto-actions { display: flex; gap: 8px; }
.auto-trial, .auto-detail { display: flex; flex-direction: column; gap: 6px; }
.auto-output { max-height: 200px; overflow: auto; white-space: pre-wrap; font-size: 12px; margin: 0; }
.auto-rows { display: flex; flex-direction: column; gap: 8px; margin: 0; padding: 0; list-style: none; }
.auto-row { display: flex; flex-direction: column; gap: 6px; padding: 10px; border: 1px solid rgba(128, 128, 128, 0.25); border-radius: 8px; }
.auto-row-main, .auto-row-actions { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
.auto-run-toggle { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; padding: 0; border: 0; background: none; color: inherit; text-align: left; cursor: pointer; }
.auto-meta { font-size: 12px; opacity: 0.75; }
</style>
