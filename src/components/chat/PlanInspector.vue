<template>
  <!--
    执行详情侧栏（画板 02 .inspector）：默认收起，由页头按钮展开。
    计划步骤来自群组真实运行记录；执行环境来自成员与引擎选项；
    不虚构文件清单，未提供的证据不展示。
  -->
  <aside class="plan-inspector" :aria-label="t('desktop.chat.inspector.title')">
    <div class="inspector-head">
      <h2>{{ t('desktop.chat.inspector.title') }}</h2>
      <button type="button" class="inspector-close" :aria-label="t('desktop.chat.inspector.close')" @click="emit('close')">
        <v-icon :icon="mdiClose" size="18" aria-hidden="true" />
      </button>
    </div>

    <section class="inspector-steps" :aria-label="t('desktop.chat.inspector.title')">
      <p v-if="!steps.length" class="inspector-empty">{{ t('desktop.chat.inspector.empty') }}</p>
      <div v-for="step in steps" :key="step.run.id" class="inspector-step">
        <v-progress-circular
          v-if="step.active && step.run.status !== 'awaiting_approval'"
          indeterminate
          size="14"
          width="1.5"
          aria-hidden="true"
        />
        <v-icon v-else :icon="step.icon" size="16" :class="step.tone" aria-hidden="true" />
        <span class="step-label">
          <strong>{{ step.name }}</strong>
          <small>{{ t(`agents.status.${step.run.status}`) }}</small>
        </span>
      </div>
    </section>

    <section class="inspector-env" :aria-label="t('desktop.chat.inspector.env')">
      <h3>{{ t('desktop.chat.inspector.env') }}</h3>
      <p v-if="!envRows.length" class="inspector-empty">{{ t('desktop.chat.inspector.empty') }}</p>
      <div v-for="row in envRows" :key="row.id" class="env-row">
        <v-icon :icon="mdiRobotOutline" size="15" aria-hidden="true" />
        <span class="env-label">
          <strong>{{ t('desktop.chat.inspector.envMember', { name: row.name, engine: row.engine }) }}</strong>
          <small>{{ t('desktop.chat.inspector.envLocal') }}</small>
        </span>
      </div>
      <p v-if="isApprovalMode" class="env-note">
        <v-icon :icon="mdiShieldCheckOutline" size="14" aria-hidden="true" />
        {{ t('desktop.chat.inspector.envApproval') }}
      </p>
      <p v-if="approvalsCount > 0" class="env-note warn">
        <v-icon :icon="mdiShieldCheckOutline" size="14" aria-hidden="true" />
        {{ t('desktop.chat.inspector.approvals') }} · {{ approvalsCount }}
      </p>
      <button type="button" class="inspector-permissions" @click="emit('viewPermissions')">
        <v-icon :icon="mdiShieldCheckOutline" size="15" aria-hidden="true" />
        {{ t('desktop.chat.inspector.viewPermissions') }}
      </button>
    </section>
  </aside>
</template>

<script setup lang="ts">
import {
  mdiAlertCircleOutline,
  mdiCheckCircleOutline,
  mdiClose,
  mdiMinusCircleOutline,
  mdiProgressClock,
  mdiRobotOutline,
  mdiShieldCheckOutline,
} from '@mdi/js'
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type {
  AgentEngineOption,
  AgentExecutionMode,
  AgentGroupMember,
  AgentGroupRun,
} from '@/types/agents'

const props = defineProps<{
  /** 群组运行记录（时间顺序）；组件只展示最近的几条。 */
  runs: AgentGroupRun[]
  members: AgentGroupMember[]
  engines: AgentEngineOption[]
  executionMode: AgentExecutionMode
  approvalsCount: number
}>()

const emit = defineEmits<{
  close: []
  viewPermissions: []
}>()

const { t } = useI18n()

const ACTIVE_RUN_STATUSES = new Set(['queued', 'running', 'awaiting_approval'])
const MAX_STEPS = 6

const steps = computed(() => {
  const members = new Map(props.members.map(member => [member.id, member]))
  return props.runs.slice(-MAX_STEPS).map(run => {
    const active = ACTIVE_RUN_STATUSES.has(run.status)
    let icon = mdiMinusCircleOutline
    let tone = 'is-muted'
    if (run.status === 'completed') {
      icon = mdiCheckCircleOutline
      tone = 'is-ok'
    } else if (run.status === 'failed' || run.status === 'interrupted') {
      icon = mdiAlertCircleOutline
      tone = 'is-danger'
    } else if (run.status === 'awaiting_approval') {
      icon = mdiShieldCheckOutline
      tone = 'is-warn'
    } else if (active) {
      icon = mdiProgressClock
      tone = 'is-accent'
    }
    return {
      run,
      active,
      icon,
      tone,
      name: members.get(run.memberId)?.name ?? run.memberId,
    }
  })
})

const envRows = computed(() => {
  const engines = new Map(props.engines.map(engine => [engine.id, engine]))
  return props.members
    .filter(member => !member.removed)
    .map(member => ({
      id: member.id,
      name: member.name,
      engine: engines.get(member.engineId)?.name ?? member.engineId,
    }))
})

const isApprovalMode = computed(() => props.executionMode === 'approval')
</script>

<style scoped>
.plan-inspector {
  display: flex;
  flex-direction: column;
  gap: 18px;
  min-width: 0;
  min-height: 0;
  padding: 18px 16px;
  background: var(--bg-elevated);
  border-left: 1px solid var(--border);
  overflow-y: auto;
}

.inspector-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

.inspector-head h2 { margin: 0; font-size: 14px; font-weight: 650; }

.inspector-close {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 32px;
  height: 32px;
  padding: 0;
  border: 1px solid transparent;
  border-radius: 8px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
}

.inspector-close:hover { background: var(--bg); color: var(--text); }

.inspector-steps { display: flex; flex-direction: column; gap: 11px; }

.inspector-step {
  display: flex;
  align-items: center;
  gap: 9px;
  min-height: 26px;
}

.inspector-step > .v-icon { flex-shrink: 0; }
.inspector-step > .v-icon.is-ok { color: var(--success); }
.inspector-step > .v-icon.is-accent { color: var(--accent); }
.inspector-step > .v-icon.is-warn { color: var(--warning); }
.inspector-step > .v-icon.is-danger { color: var(--danger); }
.inspector-step > .v-icon.is-muted { color: var(--text-subtle); }

.step-label { display: flex; flex-direction: column; min-width: 0; }
.step-label strong { font-size: 12px; font-weight: 600; overflow-wrap: anywhere; }
.step-label small { color: var(--text-muted); font-size: 10px; }

.inspector-empty { margin: 0; color: var(--text-muted); font-size: 11px; overflow-wrap: anywhere; }

.inspector-env {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding-top: 14px;
  border-top: 1px solid var(--border);
}

.inspector-env h3 { margin: 0; font-size: 12px; font-weight: 650; }

.env-row { display: flex; align-items: center; gap: 8px; }
.env-row > .v-icon { flex-shrink: 0; color: var(--text-muted); }

.env-label { display: flex; flex-direction: column; min-width: 0; }
.env-label strong { font-size: 12px; font-weight: 550; overflow-wrap: anywhere; }
.env-label small { color: var(--text-muted); font-size: 10px; }

.env-note {
  display: flex;
  align-items: baseline;
  gap: 6px;
  margin: 2px 0 0;
  color: var(--text-muted);
  font-size: 11px;
  line-height: 1.7;
  overflow-wrap: anywhere;
}

.env-note > .v-icon { flex-shrink: 0; color: var(--accent); margin-top: 2px; }
.env-note.warn { color: var(--warning); }
.env-note.warn > .v-icon { color: var(--warning); }

.inspector-permissions {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  min-height: 36px;
  margin-top: 4px;
  padding: 6px 12px;
  border: 1px solid var(--border-strong);
  border-radius: 10px;
  background: var(--bg);
  color: var(--text);
  font: inherit;
  font-size: 12px;
  font-weight: 550;
  cursor: pointer;
  transition: background var(--motion-fast), border-color var(--motion-fast);
}

.inspector-permissions:hover { background: var(--bg-elevated-2); border-color: var(--text-subtle); }
.inspector-permissions > .v-icon { color: var(--accent); }

@media (prefers-reduced-motion: reduce) {
  .inspector-close, .inspector-permissions { transition: none; }
}
</style>
