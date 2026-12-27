// src/stores/agent.ts
//
// Trace/step bookkeeping for the chat UI. The manual step API
// (startStep/completeStep/failStep/setStatus) is driven by aiChat's runAgent
// hooks; runWithPool schedules background workers. The old AgentLoop wrapper
// was removed — the unified hub entry (startAgentTask) is the single
// execution path for background tasks, builtin included.

import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import { preflightAgentTask, StartTaskError } from '@/agent/hub/startTask'
import { isAbsoluteTaskCwd } from '@/agent/hub/taskCapabilities'
import type { EngineDescriptor } from '@/agent/hub/types'
import type { TaskSpec } from '@/agent/poolTypes'
import type { AgentEvent, AgentState, AgentStep, AgentStepType } from '@/agent/types'
import { useAgentHubStore } from './agentHub'
import { useAgentPoolStore } from './agentPool'
import type { MessageMetadata } from './aiChat'

export const useAgentStore = defineStore('agent', () => {
  const state = ref<AgentState>({
    status: 'idle',
    currentStep: null,
    history: [],
  })
  const traceLog = ref<AgentEvent[]>([])
  const tracePanelOpen = ref(false)
  // Metadata of the message whose trace the right rail is focused on. Null means
  // "follow the latest assistant turn" (live streaming view).
  const selectedTrace = ref<MessageMetadata | null>(null)

  let manualStepCounter = 0

  const isRunning = computed(
    () => state.value.status === 'executing' || state.value.status === 'planning'
  )
  const history = computed(() => state.value.history)
  const currentStatus = computed(() => state.value.status)

  /**
   * Queue a background task. Without an explicit `engine` the descriptor is
   * frozen from the current selection — switching the engine or the model
   * afterwards never rewires this run (architecture.md: 每次执行冻结配置).
   * With an explicit `engine` (the /agent working-directory dialog) the frozen
   * descriptor itself is scheduled, so a detector refresh that swaps the
   * installation under the same "<agentId>@<host>" id during the dialog can
   * never re-resolve the run onto a different installation.
   *
   * 冻结执行者 (A2): a vanished selection must not fall through the hub's
   * `?? builtinEngine` recovery — that would run the Jedi key on a task the
   * user pointed at an external engine. It fails loudly instead (A01 无隐式
   * 切换). Structural problems (tier B, needs_auth, invalid installation) are
   * preflighted here through the same `preflightAgentTask` the pool runs at
   * start, so they surface once at submit instead of queue-then-fail.
   *
   * External engines run through the restricted discussion policy and need an
   * explicit absolute working directory; when it is missing the caller gets a
   * null id back and must collect the cwd before retrying. The builtin engine
   * keeps the background keyring path with write/system tools denied.
   *
   * @returns the worker id, or null when the external engine still needs a
   *   cwd. Throws StartTaskError when the task cannot run on the frozen
   *   engine at all (vanished selection, auth, tier, installation…).
   */
  function runWithPool(
    prompt: string,
    description: string,
    cwd?: string,
    engine?: EngineDescriptor
  ): string | null {
    const pool = useAgentPoolStore()
    const hub = useAgentHubStore()
    if (
      !engine &&
      hub.selectedEngineId !== 'builtin' &&
      !hub.engines.some(candidate => candidate.id === hub.selectedEngineId)
    ) {
      // selectedEngine silently recovered to builtin; refuse instead.
      throw new StartTaskError(
        'engine-missing',
        `Selected engine ${hub.selectedEngineId} is no longer available`,
        hub.selectedEngineId
      )
    }
    const frozen = engine ?? hub.selectedEngine
    const spec: TaskSpec = {
      id: `task-${Date.now()}`,
      description,
      prompt,
      engine: frozen,
      mode: frozen.tier === 'builtin' ? 'builtin-background' : 'discussion',
      ...(cwd !== undefined ? { cwd } : {}),
      abort_on_error: true,
    }
    if (frozen.tier !== 'builtin' && !isAbsoluteTaskCwd(spec.cwd)) return null
    preflightAgentTask({ engine: frozen, cwd: spec.cwd })
    return pool.schedule(spec)
  }

  function reset(): void {
    traceLog.value = []
    state.value = {
      status: 'idle',
      currentStep: null,
      history: [],
    }
  }

  function setStatus(status: AgentState['status']): void {
    state.value.status = status
    traceLog.value.push({
      type: 'status_change',
      status,
      timestamp: Date.now(),
    })
  }

  function startStep(type: AgentStepType, content: string, detail?: string): AgentStep {
    const step: AgentStep = {
      id: `manual-step-${++manualStepCounter}`,
      type,
      status: 'running',
      content,
      detail,
      timestamp: Date.now(),
    }
    state.value.currentStep = step
    state.value.history.push(step)
    traceLog.value.push({
      type: 'step_start',
      step,
      timestamp: Date.now(),
    })
    return step
  }

  function completeStep(step: AgentStep, result?: unknown): void {
    step.status = 'done'
    step.result = result
    if (state.value.currentStep?.id === step.id) {
      state.value.currentStep = null
    }
    traceLog.value.push({
      type: 'step_done',
      step,
      timestamp: Date.now(),
    })
  }

  function failStep(step: AgentStep, error: string): void {
    step.status = 'error'
    step.error = error
    if (state.value.currentStep?.id === step.id) {
      state.value.currentStep = null
    }
    traceLog.value.push({
      type: 'step_error',
      step,
      timestamp: Date.now(),
    })
  }

  function toggleTracePanel(): void {
    tracePanelOpen.value = !tracePanelOpen.value
  }

  return {
    state,
    traceLog,
    tracePanelOpen,
    selectedTrace,
    isRunning,
    history,
    currentStatus,
    runWithPool,
    reset,
    setStatus,
    startStep,
    completeStep,
    failStep,
    toggleTracePanel,
  }
})
