<template>
  <div class="auto-body" data-testid="automation-panel">
    <div v-if="error" class="agents-error" role="alert" data-testid="automation-error">
      <v-icon :icon="mdiAlertCircleOutline" size="18" aria-hidden="true" />
      <p>{{ error }}</p>
    </div>

    <!-- 报告阅读视图（Report 画板）：只读一条已完成运行的真实输出；返回时列表详情原样保留 -->
    <ReportReader
      v-if="readingRun"
      :run="readingRun"
      :status-label="t(`desktop.tasks.status.${readingRun.status}`)"
      :status-tone="statusTone(readingRun.status)"
      :trigger-label="t(`desktop.tasks.trigger.${readingRun.trigger}`)"
      :group-name="groupName(readingRun.groupId)"
      :author-name="memberName(readingRun.groupId, readingRun.memberId)"
      :due-time="fmtTime(readingRun.due, runTz(readingRun))"
      :finished-time="readingRun.finishedAt ? fmtTime(readingRun.finishedAt, runTz(readingRun)) : ''"
      :can-follow-up="hasConversation(readingRun)"
      @close="closeReport"
      @open-group="emit('openGroup', readingRun.groupId)"
      @followup="followupReport"
    />

    <!-- 列表视图：计划任务 + 运行历史（Tasks.dc.html） -->
    <section v-else-if="mode === 'list'" class="auto-wrap">
      <div class="auto-headrow page-toolbar">
        <h1 class="page-heading">{{ t('desktop.tasks.title') }}</h1>
        <button type="button" class="agents-button primary" data-testid="automation-create" @click="emit('create')">
          <v-icon :icon="mdiPlus" size="17" aria-hidden="true" />
          {{ t('desktop.tasks.create') }}
        </button>
      </div>
      <div class="auto-tabs" role="tablist" @keydown="navigateTabs" :aria-label="t('desktop.tasks.title')">
        <button
          v-for="key in FILTERS"
          :key="key"
          type="button"
          class="auto-tab"
          role="tab"
          :aria-selected="filter === key"
          :tabindex="filter === key ? 0 : -1"
          :class="{ selected: filter === key }"
          @click="selectFilter(key)"
        >
          {{ t(`desktop.tasks.tabs.${key}`) }}
        </button>
      </div>
      <p class="auto-hint">{{ t('desktop.tasks.listHint') }}</p>
      <p v-if="listError" class="agents-field-error" role="alert">{{ listError }}</p>
      <p v-else-if="planUnavailable" class="agents-field-hint" role="status">{{ t('desktop.tasks.planUnavailable') }}</p>

      <section v-if="showPlans" class="auto-section">
        <h2>{{ t('desktop.tasks.plansHeading') }}</h2>
        <div class="auto-box">
          <p v-if="!list.plans.length" class="agents-field-hint">{{ t('desktop.tasks.plansEmpty') }}</p>
          <ul v-else class="auto-items">
            <li v-for="plan in list.plans" :key="plan.id" class="auto-item" :class="{ 'plan-target': isTargetPlan(plan) }" :data-testid="`automation-plan-${plan.id}`">
              <span class="auto-tile" aria-hidden="true">
                <v-icon :icon="mdiClockOutline" size="21" />
              </span>
              <span class="auto-grow">
                <button :ref="el => setPlanEl(plan.id, el)" type="button" class="auto-plan-link" @click="editPlan(plan)">
                  <b>{{ plan.name }}</b>
                  <v-icon :icon="mdiChevronRight" size="13" aria-hidden="true" />
                </button>
                <small>{{ scheduleText(plan) }} · {{ groupName(plan.groupId) }} · {{ memberName(plan.groupId, plan.memberId) }}</small>
                <small v-if="plan.nextDue !== null">
                  {{ t('desktop.tasks.nextDue', { time: fmtTime(plan.nextDue, plan.rule.timezone), timezone: plan.rule.timezone }) }}
                </small>
              </span>
              <span v-if="plan.issue" class="agents-badge is-danger" role="alert">
                {{ t('desktop.tasks.needsAttention') }}: {{ plan.issue }}
              </span>
              <span class="auto-status" :class="plan.enabled ? '' : 'is-warn'">
                {{ t(plan.enabled ? 'desktop.tasks.statusEnabled' : 'desktop.tasks.statusPaused') }}
              </span>
              <span class="auto-item-actions">
                <button type="button" class="agents-button quiet" :disabled="busy" @click="runAction('run', plan.id)">
                  {{ t('desktop.tasks.action.run') }}
                </button>
                <button type="button" class="agents-button quiet" :disabled="busy" @click="runAction(plan.enabled ? 'pause' : 'resume', plan.id)">
                  {{ t(plan.enabled ? 'desktop.tasks.action.pause' : 'desktop.tasks.action.resume') }}
                </button>
                <template v-if="confirmDeleteId === plan.id">
                  <span class="agents-field-error">{{ t('desktop.tasks.deleteHint') }}</span>
                  <button type="button" class="agents-button danger" :disabled="busy" @click="deletePlan(plan.id)">
                    {{ t('desktop.tasks.deleteConfirm') }}
                  </button>
                  <button type="button" class="agents-button quiet" @click="confirmDeleteId = ''">{{ t('common.cancel') }}</button>
                </template>
                <v-menu v-else location="bottom end" :offset="4">
                  <template #activator="{ props: menuProps }">
                    <button
                      v-bind="menuProps"
                      type="button"
                      class="agents-button quiet plan-menu"
                      :aria-label="t('desktop.tasks.action.more', { name: plan.name })"
                      :disabled="busy"
                    >
                      <v-icon :icon="mdiDotsHorizontal" size="18" />
                    </button>
                  </template>
                  <v-list density="compact" min-width="144">
                    <v-list-item :disabled="busy" @click="editPlan(plan)">
                      {{ t('desktop.tasks.action.edit') }}
                    </v-list-item>
                    <v-list-item :disabled="busy" @click="confirmDeleteId = plan.id">
                      <span class="plan-delete">{{ t('desktop.tasks.action.del') }}</span>
                    </v-list-item>
                  </v-list>
                </v-menu>
              </span>
            </li>
          </ul>
        </div>
      </section>

      <section v-if="showRuns" class="auto-section">
        <h2>{{ t('desktop.tasks.runsHeading') }}</h2>
        <div class="auto-box">
          <p v-if="!runsSorted.length" class="agents-field-hint">{{ t('desktop.tasks.runsEmpty') }}</p>
          <ul v-else class="auto-items">
            <li
              v-for="run in runsSorted"
              :key="run.id"
              class="auto-item"
              :ref="el => setRunEl(run.id, el)"
              :data-testid="`automation-run-${run.id}`"
            >
              <button
                type="button"
                class="auto-run-toggle"
                :aria-expanded="detailId === run.id"
                @click="detailId = detailId === run.id ? '' : run.id"
              >
                <span class="auto-tile" :class="statusTone(run.status)" aria-hidden="true">
                  <v-icon :icon="RUN_ICONS[run.status]" size="21" />
                </span>
                <span class="auto-grow">
                  <span class="auto-run-name">
                    <b>{{ run.name }}</b>
                    <span v-if="run.noticeUnread" class="agents-badge is-danger" data-testid="automation-run-unread">
                      {{ t('desktop.tasks.unread') }}
                    </span>
                  </span>
                  <small>{{ fmtTime(run.due, runTz(run)) }} · {{ t(`desktop.tasks.trigger.${run.trigger}`) }} · {{ groupName(run.groupId) }}</small>
                </span>
                <span class="auto-status" :class="statusTone(run.status)">{{ t(`desktop.tasks.status.${run.status}`) }}</span>
                <span v-if="run.delivered" class="agents-badge is-success">{{ t('desktop.tasks.delivered') }}</span>
                <span v-else-if="canDeliver(run)" class="agents-badge is-warning">{{ t('desktop.tasks.notDelivered') }}</span>
                <v-icon :icon="mdiChevronRight" size="15" aria-hidden="true" class="auto-chevron" :class="{ open: detailId === run.id }" />
              </button>
              <!-- 有输出的已完成任务：行上直接给出阅读入口，不必先展开详情 -->
              <button
                v-if="canRead(run)"
                :ref="el => setReadEl(run.id, el)"
                type="button"
                class="agents-button report-read"
                data-testid="automation-run-read"
                @click="openReport(run)"
              >
                <v-icon :icon="mdiBookOpenOutline" size="15" aria-hidden="true" />
                {{ t('desktop.tasks.readReport') }}
              </button>
              <div v-if="detailId === run.id" class="auto-detail">
                <div class="auto-row-actions">
                  <button v-if="canRead(run)" type="button" class="agents-button primary" data-testid="automation-run-read-detail" @click="openReport(run)">
                    {{ t('desktop.tasks.readReport') }}
                  </button>
                  <button v-if="canStop(run)" type="button" class="agents-button quiet" :disabled="busy" @click="runAction('stop', run.id)">
                    {{ t('desktop.tasks.action.stop') }}
                  </button>
                  <button v-if="canRetry(run)" type="button" class="agents-button quiet" :disabled="busy" @click="runAction('retry', run.id)">
                    {{ t('desktop.tasks.action.retry') }}
                  </button>
                  <button v-if="canDeliver(run)" type="button" class="agents-button quiet" :disabled="busy" @click="runAction('deliver', run.id)">
                    {{ t('desktop.tasks.action.deliver') }}
                  </button>
                  <button v-if="canSkip(run)" type="button" class="agents-button quiet" :disabled="busy" @click="runAction('skip', run.id)">
                    {{ t('desktop.tasks.action.skip') }}
                  </button>
                  <button
                    v-if="hasConversation(run)"
                    type="button"
                    class="agents-button quiet"
                    data-testid="automation-run-open-group"
                    @click="emit('openGroup', run.groupId)"
                  >
                    {{ t('desktop.tasks.openConversation') }}
                  </button>
                  <button
                    v-if="hasConversation(run) && run.output"
                    type="button"
                    class="agents-button quiet"
                    data-testid="automation-run-followup"
                    @click="emit('followup', run, '')"
                  >
                    {{ t('desktop.tasks.followup') }}
                  </button>
                </div>
                <p v-if="run.error" class="agents-field-error" role="alert">{{ t('desktop.tasks.errorLabel') }}: {{ run.error }}</p>
                <!-- 原有详情照旧：输出原文在此可读，完整排版见「阅读完整报告」 -->
                <pre v-if="run.output" class="auto-output">{{ run.output }}</pre>
              </div>
            </li>
          </ul>
        </div>
      </section>
    </section>

    <!-- 编辑器视图：新建 / 编辑计划（Schedule.dc.html） -->
    <section v-else class="auto-wrap">
      <div class="auto-headrow page-toolbar">
        <h1 class="page-heading">{{ t('desktop.tasks.editorTitle') }}</h1>
        <button type="button" class="agents-button quiet" data-testid="automation-back" :disabled="busy" @click="emit('back', originalPlan)">
          <v-icon :icon="mdiArrowLeft" size="17" aria-hidden="true" />
          {{ t('desktop.tasks.backToList') }}
        </button>
      </div>
      <p v-if="listError" class="agents-field-error" role="alert">{{ listError }}</p>

      <div class="auto-editor">
        <div class="auto-form">
          <div class="auto-field">
            <label for="automation-instruction" class="agents-field-label">{{ t('desktop.tasks.instruction') }}</label>
            <div class="auto-prompt">
              <input
                id="automation-instruction"
                v-model="instruction"
                class="agents-input"
                :placeholder="t('desktop.tasks.example')"
                @keydown.enter.prevent="applyDraftText(instruction)"
              />
              <button type="button" class="agents-button" :disabled="!instruction.trim() || busy" @click="applyDraftText(instruction)">
                {{ t('desktop.tasks.parse') }}
              </button>
            </div>
            <p class="agents-field-hint">{{ t('desktop.tasks.instructionHint') }}</p>
          </div>

          <div class="auto-field">
            <label class="agents-field-label" for="automation-name">{{ t('desktop.tasks.name') }}</label>
            <input
              id="automation-name"
              v-model="draft.name"
              class="agents-input"
              type="text"
              autocomplete="off"
              maxlength="80"
              :placeholder="t('desktop.tasks.namePlaceholder')"
            />
          </div>

          <div class="auto-grid">
            <div class="auto-field">
              <label class="agents-field-label" for="automation-group">{{ t('desktop.tasks.group') }}</label>
              <select id="automation-group" v-model="draft.groupId" class="agents-input">
                <option value="" disabled>{{ t('desktop.tasks.pickGroup') }}</option>
                <option v-for="g in groups" :key="g.id" :value="g.id">{{ g.name }}</option>
              </select>
            </div>
            <div class="auto-field">
              <label class="agents-field-label" for="automation-member">{{ t('desktop.tasks.member') }}</label>
              <select id="automation-member" v-model="draft.memberId" class="agents-input" :disabled="!members.length">
                <option value="" disabled>{{ !draft.groupId ? t('desktop.tasks.pickGroupFirst') : members.length ? t('desktop.tasks.pickMember') : t('desktop.tasks.noMembers') }}</option>
                <option v-for="m in members" :key="m.id" :value="m.id">{{ m.name }} · {{ m.role }}</option>
              </select>
            </div>
          </div>

          <div class="auto-field">
            <p class="agents-field-label">{{ t('desktop.tasks.schedule') }}</p>
            <div class="auto-grid">
              <select class="agents-input" :aria-label="t('desktop.tasks.schedule')" :value="draft.rule.kind" @change="onKindChange">
                <option v-for="kind in KINDS" :key="kind" :value="kind">{{ t(`desktop.tasks.kind.${kind}`) }}</option>
              </select>
              <input v-model="draft.rule.time" class="agents-input" type="time" :aria-label="t('desktop.tasks.time')" />
              <input v-if="draft.rule.kind === 'once'" v-model="draft.rule.date" class="agents-input" type="date" :aria-label="t('desktop.tasks.date')" />
            </div>
            <div v-if="draft.rule.kind === 'weekly'" class="auto-weekdays">
              <button
                v-for="n in 7"
                :key="n"
                type="button"
                class="agents-button"
                :aria-pressed="draft.rule.weekdays.includes(n)"
                @click="toggleWeekday(n)"
              >
                {{ t(`desktop.tasks.wd${n}`) }}
              </button>
            </div>
          </div>

          <div class="auto-grid">
            <div class="auto-field">
              <label class="agents-field-label" for="automation-tz">{{ t('desktop.tasks.timezone') }}</label>
              <input id="automation-tz" v-model="draft.rule.timezone" class="agents-input" type="text" autocomplete="off" :placeholder="SYSTEM_TZ" />
            </div>
            <div class="auto-field">
              <label class="agents-field-label" for="automation-missed">{{ t('desktop.tasks.missed') }}</label>
              <select id="automation-missed" v-model="draft.missed" class="agents-input">
                <option value="latest">{{ t('desktop.tasks.missedLatest') }}</option>
                <option value="skip">{{ t('desktop.tasks.missedSkip') }}</option>
              </select>
            </div>
            <div class="auto-field">
              <label class="agents-field-label" for="automation-notify">{{ t('desktop.tasks.notify') }}</label>
              <select id="automation-notify" v-model="draft.notify" class="agents-input">
                <option value="always">{{ t('desktop.tasks.notifyAlways') }}</option>
                <option value="failure">{{ t('desktop.tasks.notifyFailure') }}</option>
                <option value="silent">{{ t('desktop.tasks.notifySilent') }}</option>
              </select>
            </div>
          </div>
        </div>

        <aside class="auto-side" :aria-label="t('desktop.tasks.previewCard')">
          <p class="auto-side-title">
            <v-icon :icon="mdiClockOutline" size="18" aria-hidden="true" />
            {{ t('desktop.tasks.previewCard') }}
          </p>
          <h2 class="auto-side-name">{{ draft.name || t('desktop.tasks.namePlaceholder') }}</h2>
          <p class="auto-side-rule">
            {{ scheduleTextOf(draft.rule.kind, draft.rule.weekdays, draft.rule.time) }}
            <small>{{ t('desktop.tasks.localTimeHint') }}</small>
          </p>
          <p v-if="group" class="auto-side-rule">
            {{ group.name }} · {{ memberName(group.id, draft.memberId) || t('desktop.tasks.pickMember') }}
            <small>{{ t('desktop.tasks.projectLabel') }}: {{ group.projectPath || '—' }}</small>
          </p>
          <p class="agents-field-hint">{{ t('desktop.tasks.sleepNote') }}</p>
          <p class="agents-field-hint">{{ t('desktop.tasks.privacy') }}</p>

          <p v-if="capabilityError" class="agents-field-error" role="alert">{{ capabilityError }}</p>
          <p v-else-if="capability?.evidence" class="auto-meta">
            {{ capability.evidence.probedVersion }} · {{ capability.evidence.exe }}
          </p>
          <p v-if="capabilityReason" class="agents-field-error" role="alert">{{ capabilityReason }}</p>

          <p class="agents-field-hint">{{ t('desktop.tasks.preview') }}</p>
          <ol v-if="previewTimes.length" class="auto-preview" data-testid="automation-preview">
            <li v-for="(sec, i) in previewTimes" :key="i">{{ fmtTime(sec, draft.rule.timezone) }}</li>
          </ol>
          <p v-else class="agents-field-hint">{{ t('desktop.tasks.previewHint') }}</p>

          <p v-if="previewError" class="agents-field-error" role="alert">{{ previewError }}</p>
          <p v-if="missing.length" class="agents-field-error" role="alert" data-testid="automation-missing">
            {{ t('desktop.tasks.missingPrefix') }}: {{ missing.join(' · ') }}
          </p>
          <div v-if="staleText" class="agents-field-error" role="alert" data-testid="automation-stale">
            <p>{{ t('desktop.tasks.staleText') }}</p>
            <button type="button" class="agents-button quiet" data-testid="automation-stale-manual" @click="resetToManual">
              {{ t('desktop.tasks.backToManual') }}
            </button>
          </div>

          <div class="auto-actions">
            <button
              type="button"
              class="agents-button"
              :disabled="!ready || staleText || !!(trialRun && canStop(trialRun))"
              data-testid="automation-trial"
              @click="trial"
            >
              {{ busy && trialRequested ? t('desktop.tasks.trialRunning') : t('desktop.tasks.trial') }}
            </button>
            <button type="button" class="agents-button primary" :disabled="!ready || staleText" data-testid="automation-confirm" @click="confirmEnable">
              {{ t('desktop.tasks.save') }}
            </button>
          </div>
          <p class="agents-field-hint">{{ t('desktop.tasks.trialHint') }}</p>

          <div v-if="trialRun" class="auto-trial" data-testid="automation-trial-result">
            <p class="agents-field-label">
              {{ t('desktop.tasks.trialResult') }} · {{ t(`desktop.tasks.status.${trialRun.status}`) }}
            </p>
            <button v-if="canStop(trialRun)" type="button" class="agents-button" @click="runAction('stop', trialRun.id)">
              {{ t('desktop.tasks.action.stop') }}
            </button>
            <pre v-if="trialRun.output" class="auto-output">{{ trialRun.output }}</pre>
            <p v-else-if="trialRun.error" class="agents-field-error" role="alert">{{ trialRun.error }}</p>
            <p v-else class="agents-field-hint">{{ t('desktop.tasks.trialEmpty') }}</p>
          </div>
        </aside>
      </div>
    </section>
  </div>
</template>

<script setup lang="ts">
import {
  mdiAlertCircleOutline,
  mdiArrowLeft,
  mdiBookOpenOutline,
  mdiChevronRight,
  mdiClockOutline,
  mdiDotsHorizontal,
  mdiPlus,
} from '@mdi/js'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { driverFor } from '@/agent/hub/registry'
import { describeTaskCapability, evaluateTaskCapability } from '@/agent/hub/taskCapabilities'
import { nativeCodexMembers, parseTaskDraft } from '@/agent/taskDraft'
import { openPlanEditor, takeTaskEditorPlan } from '@/agent/taskInbox'
import {
  type AutomationCapability,
  type Plan,
  type PlanView,
  personalTasks,
  type Rule,
  type Run,
  type TaskList,
} from '@/api/personalTasks'
import { navigateTabs } from '@/components/common/tabNavigation'
import { RUN_ICONS } from '@/components/personal/runStatus'
import { useAgentHubStore } from '@/stores/agentHub'
import type { AgentGroup } from '@/types/agents'
import ReportReader from '@/views/Automation/ReportReader.vue'

// 自动化页页面体（列表 + 编辑器）。路由模式由 Automation/index.vue 传入；
// 入口上下文（指令草稿 / 通知 runId）经 taskInbox 消费后由 props 注入。
const props = defineProps<{
  groups: AgentGroup[]
  mode: 'list' | 'editor'
  initialGroupId?: string
  initialText?: string
  initialRunId?: string
  initialPlanId?: string
  /** 入口序号：同一 runId 反复进入（重复点击同一通知）也要重新聚焦一次。 */
  entrySeq?: number
}>()
const emit = defineEmits<{
  create: []
  edit: []
  back: [plan?: Pick<Plan, 'id' | 'groupId'>]
  openGroup: [groupId: string]
  /** 预填原对话草稿：带报告引用与可选的追问文字，由页面负责，绝不自动发送 */
  followup: [run: Run, text: string]
}>()
const { t, locale } = useI18n()

const KINDS: Rule['kind'][] = ['once', 'daily', 'weekdays', 'weekly']
const FILTERS = ['all', 'plans', 'runs'] as const
const SYSTEM_TZ = Intl.DateTimeFormat().resolvedOptions().timeZone

const filter = ref<(typeof FILTERS)[number]>('all')
const showPlans = computed(() => filter.value !== 'runs')
const showRuns = computed(() => filter.value !== 'plans')
const list = ref<TaskList>({ plans: [], runs: [] })
const listError = ref('')
const error = ref('')
const busy = ref(false)
const trialRequested = ref(false)
const trialId = ref('')
// 发起试运行时的草稿快照：草稿再改动后旧结果不再展示（A08）。
const trialSnapshot = ref('')
const editing = ref(false)
// 返回时定位原计划，不能使用尚未保存的群组选择。
let originalPlan: Pick<Plan, 'id' | 'groupId'> | undefined
const instruction = ref(props.initialText ?? '')
// 当前草稿由哪段指令解析而来；文本再改动即视为过期，禁止拿上一次的目标确认。
const parsedFrom = ref('')
const previewError = ref('')
const hub = useAgentHubStore()
const capability = ref<AutomationCapability>()
const capabilityError = ref('')
// 自动化能力以服务端预检为准（A14）：证据与已验证版本都来自后端，页面只负责
// 把用户选择的成员/引擎与服务端绑定对上，对不上或没有证据一律拒绝。
const capabilityReason = computed(() => {
  const cap = capability.value
  if (!cap) return ''
  if (!cap.enabled || !cap.evidence) return cap.reason || t('desktop.tasks.noMembers')
  const candidate = members.value.find(m => m.id === draft.value.memberId)
  if (!candidate) return ''
  const engine = hub.engines.find(e => e.id === candidate.engineId)
  const driver = engine && driverFor(engine)
  if (!engine || !driver) return t('desktop.tasks.noMembers')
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
  if (!draft.value.name.trim()) out.push(t('desktop.tasks.name'))
  if (!group.value) out.push(t('desktop.tasks.group'))
  else if (!group.value.projectPath) out.push(t('desktop.tasks.projectLabel'))
  if (!members.value.some(m => m.id === draft.value.memberId)) out.push(t('desktop.tasks.member'))
  if (!/^\d{2}:\d{2}$/.test(rule.time)) out.push(t('desktop.tasks.time'))
  if (!rule.timezone) out.push(t('desktop.tasks.timezone'))
  if (rule.kind === 'once' && !rule.date) out.push(t('desktop.tasks.date'))
  if (rule.kind === 'weekly' && !rule.weekdays.length) out.push(t('desktop.tasks.weekdays'))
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
      if (!times.length) previewError.value = t('desktop.tasks.past')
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
// 编辑既有计划：快照交给 taskInbox，交给重挂载后的编辑器恢复（路由切换会
// 重挂载页面，组件内状态不跨路由保留）。
function editPlan(plan: PlanView) {
  openPlanEditor(plan)
  emit('edit')
}
function loadPlanState(plan: Plan) {
  originalPlan = { id: plan.id, groupId: plan.groupId }
  draft.value = { ...plan, rule: { ...plan.rule, weekdays: [...plan.rule.weekdays] } }
  resetTrial()
  instruction.value = ''
  parsedFrom.value = ''
  editing.value = true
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
    error.value = (e instanceof Error ? e.message : String(e)) || t('desktop.tasks.actionFailed')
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
    const saved = snapshotPlan()
    await personalTasks({
      op: 'save',
      replace: editing.value,
      plan: saved,
      requestId: rid(),
    })
    editing.value = false
    draft.value = emptyDraft()
    trialId.value = ''
    trialSnapshot.value = ''
    instruction.value = ''
    parsedFrom.value = ''
    // 保存成功回到列表页：路由切换由页面负责（编辑器重挂载即全新草稿）。
    emit('back', { id: saved.id, groupId: saved.groupId })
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
const planEls = new Map<string, HTMLButtonElement>()
const targetPlan = ref('')
const planUnavailable = ref(false)
let pendingPlan = false

function setPlanEl(id: string, el: unknown) {
  if (el instanceof HTMLButtonElement) planEls.set(id, el)
  else planEls.delete(id)
}

function selectFilter(key: (typeof FILTERS)[number]) {
  filter.value = key
  targetPlan.value = ''
  pendingPlan = false
  planUnavailable.value = false
}

function isTargetPlan(plan: PlanView) {
  return plan.id === targetPlan.value && plan.groupId === props.initialGroupId
}

function focusEntry() {
  if (props.initialRunId) {
    selectFilter('runs')
    focusRun(props.initialRunId)
  } else if (props.initialPlanId && props.mode === 'list') {
    selectFilter('plans')
    readingId.value = ''
    detailId.value = ''
    confirmDeleteId.value = ''
    targetPlan.value = props.initialPlanId
    pendingPlan = true
  }
}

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
    if (pendingPlan) {
      await nextTick()
      if (!pendingPlan || request !== listRequest) return
      pendingPlan = false
      const plan = result.plans.find(isTargetPlan)
      if (!plan) {
        targetPlan.value = ''
        planUnavailable.value = true
        return
      }
      const link = planEls.get(plan.id)
      link?.focus({ preventScroll: true })
      link?.scrollIntoView({ block: 'center' })
    }
  } catch {
    if (request === listRequest) listError.value = t('desktop.tasks.loadFailed')
  }
}
onMounted(() => {
  document.addEventListener('visibilitychange', onVisibleChange)
  if (props.mode === 'editor') {
    // 既有计划经 taskInbox 快照交接（列表 → /automation/new）；没有快照时
    // 指令入口解析，两者皆无则为全新手动草稿。
    const handed = takeTaskEditorPlan()
    if (handed) loadPlanState(handed)
    else if (props.initialText?.trim()) applyDraftText(props.initialText)
  }
  // 通知与群报告入口凭稳定 runId 定位：落在运行列表并展开该记录，
  // 受阻原因（A13）与重发入口随详情一起可见；列表尚未取回时后续 5 秒轮询补上。
  focusEntry()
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

// 通知与群报告入口在页面已打开时到达也要切换到目标运行（A12/PA-06）：
// 只展开列表目标项，不碰草稿、指令或试运行状态，未提交草稿得以保留。
// 以入口序号为源：反复点击同一通知（runId 不变）同样触发重新聚焦。
watch(
  () => props.entrySeq,
  () => {
    if (!props.initialRunId && !props.initialPlanId) return
    focusEntry()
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
  filter.value = 'runs'
}

// 报告阅读视图（Report 画板）：只读列表里真实存在的那条运行。打开时同步展开该记录，
// 返回列表后详情原样保留，轮询查询也继续带回这条记录。
const readingId = ref('')
const readingRun = computed(() => list.value.runs.find(run => run.id === readingId.value) ?? null)
/** 只有带真实输出的已完成运行才有可读的报告 */
const canRead = (r: Run) => r.status === 'completed' && !!r.output.trim()
const readEls = new Map<string, HTMLElement>()
function setReadEl(id: string, el: unknown) {
  if (el instanceof HTMLElement) readEls.set(id, el)
  else readEls.delete(id)
}
function openReport(run: Run) {
  if (!canRead(run)) return
  detailId.value = run.id
  readingId.value = run.id
  // 阅读全文即显式查看：按该 runId 清除站内未读（A12/PA-06）
  void markRunRead(run.id)
}
function closeReport() {
  const id = readingId.value
  readingId.value = ''
  if (!id) return
  // 列表重挂载后滚回这条记录，并把焦点还给它的阅读按钮，键盘用户不丢位置
  void nextTick(() => {
    runEls.get(id)?.scrollIntoView({ block: 'center' })
    readEls.get(id)?.focus()
  })
}
function followupReport(text: string) {
  const run = readingRun.value
  if (run) emit('followup', run, text)
}
// 记录从列表窗口消失时阅读视图随之收起，回到列表而不是停在空白页
watch(readingRun, run => {
  if (!run) readingId.value = ''
})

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

// 仅显式查看对应记录才清除站内未读（A12/PA-06）：列表视图、页面可见、目标
// 存在、行已进入渲染列表且详情展开，齐备才按该 runId 标已读。页面隐藏、编辑
// 视图、目标缺失或未展开都保持未读；渲染完成后的下一帧才滚动与发送。滚动只
// 随 focusPending 发生一次，轮询刷新不会反复滚动。
watch(
  [detailId, focusPending, runsSorted, () => props.mode, pageVisible],
  () => {
    const id = detailId.value
    if (focusPending.value && focusPending.value !== id) focusPending.value = ''
    if (!id || props.mode !== 'list' || !pageVisible.value) return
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
// 试运行不发到群组，原对话里没有对应报告：不提供回到原对话与追问。
const hasConversation = (r: Run) =>
  r.trigger !== 'trial' && props.groups.some(g => g.id === r.groupId)
function statusTone(status: Run['status']) {
  if (status === 'completed') return 'is-ok'
  if (status === 'failed' || status === 'stopped' || status === 'skipped') return 'is-warn'
  if (status === 'interrupted') return 'is-warn'
  if (status === 'pending') return 'is-muted'
  return 'is-live'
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
function weekdayText(weekdays: number[]) {
  const joiner = locale.value.startsWith('zh') ? '、' : ', '
  return [...weekdays]
    .sort((a, b) => a - b)
    .map(n => t(`desktop.tasks.wd${n}`))
    .join(joiner)
}
function scheduleTextOf(kind: Rule['kind'], weekdays: number[], time: string) {
  const kindLabel =
    kind === 'weekly' && weekdays.length
      ? `${t('desktop.tasks.kind.weekly')} (${weekdayText(weekdays)})`
      : t(`desktop.tasks.kind.${kind}`)
  return t('desktop.tasks.scheduleOf', { kind: kindLabel, time: time || '--:--' })
}
function scheduleText(plan: PlanView) {
  return scheduleTextOf(plan.rule.kind, plan.rule.weekdays, plan.rule.time)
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
.auto-body {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow-y: auto;
  font-size: 13px;
  overflow-wrap: anywhere;
}
.auto-wrap {
  width: 100%;
  max-width: 864px;
  margin: 0 auto;
  padding: 18px var(--page-gutter) 44px;
  display: flex;
  flex-direction: column;
  gap: 18px;
}
.auto-headrow {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px 14px;
}
.auto-headrow h1 {
  margin: 0;
  font-size: 24px;
  font-weight: 650;
  letter-spacing: -0.5px;
}
.auto-tabs {
  display: flex;
  gap: 22px;
  border-bottom: 1px solid var(--border);
}
.auto-tab {
  display: inline-flex;
  align-items: center;
  min-height: 40px;
  padding: 0 2px;
  border: 0;
  border-bottom: 2px solid transparent;
  border-radius: 0;
  background: none;
  color: var(--text-muted);
  font: inherit;
  font-weight: 500;
  cursor: pointer;
}
.auto-tab:hover {
  color: var(--accent);
  background: transparent;
}
.auto-tab.selected {
  color: var(--accent);
  border-color: var(--accent);
  font-weight: 600;
}
.auto-hint {
  margin: 0;
  color: var(--text-muted);
  font-size: 12px;
}
.auto-section h2 {
  margin: 2px 0 10px;
  font-size: 15px;
  font-weight: 600;
}
.auto-box {
  border: 1px solid var(--border);
  border-radius: 13px;
  padding: 4px 18px;
  background: var(--bg);
}
.auto-box > .agents-field-hint {
  padding: 14px 2px;
}
.auto-items {
  display: flex;
  flex-direction: column;
  margin: 0;
  padding: 0;
  list-style: none;
}
.auto-item {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px 14px;
  min-height: 68px;
  padding: 12px 2px;
  border-bottom: 1px solid var(--border);
}
.auto-item:last-child {
  border-bottom: 0;
}
.auto-tile {
  display: inline-grid;
  place-items: center;
  width: 40px;
  height: 40px;
  border-radius: 12px;
  background: rgb(var(--accent-rgb) / 0.12);
  color: var(--accent);
  flex-shrink: 0;
}
.auto-tile.is-ok {
  background: rgb(var(--success-rgb) / 0.14);
  color: var(--success);
}
.auto-tile.is-warn {
  background: rgb(var(--warning-rgb) / 0.14);
  color: var(--warning);
}
.auto-tile.is-muted {
  background: var(--bg-elevated);
  color: var(--text-muted);
}
.auto-grow {
  flex: 1;
  min-width: 150px;
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.auto-item.plan-target {
  background: rgba(var(--v-theme-primary), 0.08);
  box-shadow: inset 3px 0 rgb(var(--v-theme-primary));
}

.auto-plan-link {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  min-height: 28px;
  padding: 0;
  border: 0;
  border-radius: 6px;
  background: none;
  color: var(--text);
  font: inherit;
  text-align: left;
  cursor: pointer;
}
.auto-plan-link:hover {
  color: var(--accent);
  background: transparent;
}
.auto-plan-link b {
  font-size: 14px;
  font-weight: 600;
  overflow-wrap: anywhere;
}
.auto-item small,
.auto-grow small {
  color: var(--text-muted);
  font-size: 12px;
  line-height: 1.6;
  overflow-wrap: anywhere;
}
.auto-run-name {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}
.auto-run-name b {
  font-size: 14px;
  font-weight: 600;
}
.auto-run-toggle {
  display: flex;
  flex: 1;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px 14px;
  min-width: 0;
  padding: 0;
  border: 0;
  background: none;
  color: inherit;
  font: inherit;
  text-align: left;
  cursor: pointer;
}
.auto-run-toggle:hover .auto-plan-link,
.auto-run-toggle:hover b {
  color: var(--accent);
}
.auto-status {
  flex-shrink: 0;
  font-size: 12px;
  color: var(--text-muted);
}
.auto-status.is-ok {
  color: var(--success);
}
.auto-status.is-warn {
  color: var(--warning);
}
.auto-status.is-live {
  color: var(--accent);
}
.auto-chevron {
  flex-shrink: 0;
  color: var(--text-muted);
  transition: transform var(--motion-fast);
}
.auto-chevron.open {
  transform: rotate(90deg);
}
.auto-item-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 4px;
  margin-left: auto;
}
.auto-item-actions .agents-button {
  min-height: 32px;
  padding: 4px 9px;
  font-size: 12px;
}
.plan-delete {
  color: var(--danger);
}
.auto-item-actions .agents-field-error {
  flex-basis: 100%;
  margin: 0;
}
/* 运行行上的「阅读完整报告」入口：有输出的已完成任务不必展开详情即可阅读 */
.report-read {
  flex-shrink: 0;
  margin-left: auto;
}
.auto-detail {
  display: flex;
  flex-basis: 100%;
  flex-direction: column;
  gap: 8px;
  padding: 4px 0 8px 54px;
}
.auto-row-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}
.auto-output {
  max-height: 220px;
  overflow: auto;
  margin: 0;
  padding: 10px 12px;
  border: 1px solid var(--border);
  border-radius: 9px;
  background: var(--bg-elevated);
  white-space: pre-wrap;
  font-size: 12px;
}
/* 编辑器两栏：表单 + 计划预览卡 */
.auto-editor {
  display: flex;
  flex-wrap: wrap;
  gap: 22px;
  align-items: flex-start;
}
.auto-form {
  flex: 2 1 360px;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 14px;
}
.auto-side {
  flex: 1 1 262px;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 18px;
  border: 1px solid var(--border);
  border-radius: 13px;
  background: var(--bg-elevated);
}
.auto-side-title {
  display: flex;
  align-items: center;
  gap: 8px;
  margin: 0;
  color: var(--accent);
  font-weight: 600;
}
.auto-side-name {
  margin: 0;
  font-size: 20px;
  font-weight: 650;
  overflow-wrap: anywhere;
}
.auto-side-rule {
  display: flex;
  flex-direction: column;
  gap: 2px;
  margin: 0;
}
.auto-side-rule small {
  color: var(--text-muted);
  font-size: 12px;
  overflow-wrap: anywhere;
}
.auto-prompt {
  display: flex;
  gap: 8px;
  align-items: center;
}
.auto-prompt input {
  flex: 1;
  min-width: 0;
}
.auto-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(160px, 1fr));
  gap: 12px;
}
.auto-field {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.auto-field .agents-field-label {
  margin-bottom: 0;
}
.auto-weekdays {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin-top: 8px;
}
.auto-weekdays button[aria-pressed='true'] {
  background: var(--accent);
  border-color: var(--accent);
  color: var(--on-accent);
}
.auto-preview {
  margin: 0;
  padding-left: 20px;
}
.auto-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 4px;
}
.auto-trial {
  display: flex;
  flex-direction: column;
  gap: 8px;
  border-top: 1px solid var(--border);
  padding-top: 12px;
}
.auto-meta {
  margin: 0;
  color: var(--text-muted);
  font-size: 12px;
  font-family: var(--jedi-font-mono);
  overflow-wrap: anywhere;
}
@media (max-width: 620px) {
  .auto-wrap {
    padding: 16px 14px 34px;
  }
  .auto-tabs {
    gap: 14px;
  }
  .auto-item-actions {
    flex-basis: 100%;
    margin-left: 0;
  }
  .report-read {
    margin-left: 0;
  }
  .auto-detail {
    padding-left: 0;
  }
}
@media (prefers-reduced-motion: reduce) {
  .auto-chevron {
    transition: none;
  }
}
</style>
