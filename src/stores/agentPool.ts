// Frontend-driven agent worker pool, unified over the agent hub (M1 P1-02/P1-03).
//
// Every background task — builtin or external — starts through
// `startAgentTask` (src/agent/hub/startTask.ts) with the engine frozen at
// submit time. The pool therefore never calls runAgent with the live UI
// provider selection again: that was the old `/agent` root cause, where a
// background task silently demanded a Jedi API key and ran the builtin model
// even when an external engine was selected.
//
// Semantics kept from the previous pool:
// - up to `maxWorkers` concurrent runs, each cancellable via its own signal;
// - builtin runs keep the keyring path but never auto-allow write/system
//   tools (denial is a tool result, not a hanging prompt);
// - external runs go through the restricted discussion policy with the
//   absolute cwd the user supplied, use the engine's own login, and never
//   query the Jedi keyring.
// Added for M1: persisted history (local store), reload recovery that marks
// previously active tasks as interrupted, and the cancelled-before-start /
// started race resolved deterministically in favor of the user's stop.

import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import { type BuiltinLaunch, StartTaskError, startAgentTask } from '@/agent/hub/startTask'
import type { TaskSpec, WorkerStatus } from '@/agent/poolTypes'
import { withStatsHooks } from '@/agent/statsHooks'
import { useStorage } from '@/composables/useStorage'
import { useModelsDevStore } from './modelsDev'
import { useProviderConfigStore } from './providerConfig'
import { useToolsStore } from './tools'

const POOL_STORAGE_KEY = 'agent-pool-history'
const POOL_HISTORY_LIMIT = 50

type StoredWorker = Pick<
  WorkerStatus,
  | 'id'
  | 'task_id'
  | 'description'
  | 'status'
  | 'engineId'
  | 'executorName'
  | 'mode'
  | 'cwd'
  | 'started_at'
  | 'completed_at'
  | 'result'
  | 'error'
  | 'errorCode'
>

function toStoredWorker(worker: WorkerStatus): StoredWorker {
  return {
    id: worker.id,
    task_id: worker.task_id,
    description: worker.description,
    status: worker.status,
    engineId: worker.engineId,
    executorName: worker.executorName,
    mode: worker.mode,
    cwd: worker.cwd,
    started_at: worker.started_at,
    completed_at: worker.completed_at,
    result: worker.result,
    error: worker.error,
    errorCode: worker.errorCode,
  }
}

export const useAgentPoolStore = defineStore('agentPool', () => {
  const maxWorkers = ref(4)
  const workers = ref<WorkerStatus[]>([])
  const loadedFromStorage = ref(false)

  // Non-reactive runtime state keyed by worker id.
  const specs = new Map<string, TaskSpec>()
  const signals = new Map<string, AbortController>()
  // Latest streamed text per worker (A06 保留部分结果): on a user stop the
  // driver may settle with a rejection and the terminal patch clears
  // `progress`, so the usable text has to live somewhere the stop path and
  // the failure path can both reach.
  const partialTexts = new Map<string, string>()

  let onWorkerComplete: ((worker: WorkerStatus) => void) | null = null
  let counter = 0

  const runningCount = computed(() => workers.value.filter(w => w.status === 'running').length)
  const hasUnfinished = computed(() =>
    workers.value.some(w => w.status === 'running' || w.status === 'idle')
  )

  function findWorker(id: string): WorkerStatus | undefined {
    return workers.value.find(w => w.id === id)
  }

  function setOnWorkerComplete(cb: (worker: WorkerStatus) => void) {
    onWorkerComplete = cb
  }

  /** Queue a task; it starts immediately if a slot is free, otherwise waits. */
  function schedule(spec: TaskSpec): string {
    const id = spec.id || `worker-${Date.now()}-${++counter}`
    specs.set(id, spec)
    workers.value.push({
      id,
      task_id: spec.id,
      description: spec.description,
      status: 'idle',
      progress: 'Queued',
      engineId: spec.engine.id,
      executorName: spec.engine.name,
      mode: spec.mode,
      cwd: spec.cwd,
    })
    void persist()
    pump()
    return id
  }

  /** Start as many idle workers as capacity allows. */
  function pump() {
    while (runningCount.value < maxWorkers.value) {
      const next = workers.value.find(w => w.status === 'idle')
      if (!next) break
      void runWorker(next)
    }
  }

  /**
   * Freeze the spec, start the run, and settle the worker row. A stop that
   * arrives before the driver handle exists still ends the task: the signal
   * aborts pre-spawn, and `startAgentTask` reports it as 'aborted'.
   */
  async function runWorker(worker: WorkerStatus) {
    const spec = specs.get(worker.id)
    if (!spec) {
      worker.status = 'failed'
      worker.error = 'Missing task spec'
      worker.completed_at = Date.now()
      void persist()
      onWorkerComplete?.(worker)
      return
    }

    worker.status = 'running'
    worker.started_at = Date.now()
    worker.progress = 'Starting…'
    void persist()

    const controller = new AbortController()
    const { signal } = controller
    signals.set(worker.id, controller)

    try {
      const toolsStore = useToolsStore()
      // Builtin runs resolve provider/model/key at start (old pool behavior);
      // external engines never touch the keyring — startAgentTask ignores the
      // builtin launch entirely and the driver uses the CLI's own login.
      let builtin: BuiltinLaunch | undefined
      if (spec.engine.tier === 'builtin') {
        const modelsDevStore = useModelsDevStore()
        const providerConfigStore = useProviderConfigStore()
        const provider = modelsDevStore.selectedProviderId || 'openai'
        const model = modelsDevStore.selectedModelId || 'gpt-4o-mini'
        const apiKeyInfo = await providerConfigStore.getApiKey(provider)
        if (!apiKeyInfo) {
          throw new Error(`API key not configured for provider: ${provider}`)
        }
        builtin = { provider, model, apiKey: apiKeyInfo.key, endpoint: apiKeyInfo.endpoint }
      }
      const task = await startAgentTask({
        engine: spec.engine,
        prompt: spec.prompt,
        sessionId: worker.id,
        cwd: spec.cwd,
        signal,
        builtin,
        // 后台任务无人值守：只有用户显式加入"始终允许"白名单的写/系统级
        // 操作放行，其余直接拒绝——denial 作为工具结果返回，模型可据此
        // 调整方案，而不是挂起等一个可能无人应答的确认。
        confirmTool: ({ toolId }) => Promise.resolve(toolsStore.isAlwaysAllowed(toolId)),
        hooks: withStatsHooks({
          onToolStart: ({ toolName }) => {
            if (signal.aborted) return
            worker.progress = `Using ${toolName}…`
          },
          onTextDelta: ({ fullContent }) => {
            if (signal.aborted) return
            partialTexts.set(worker.id, fullContent)
            worker.progress = fullContent.slice(-160)
          },
        }),
        // External engines: an idle watchdog so a hung CLI cannot pin a slot.
        idleTimeoutMs: spec.engine.tier === 'builtin' ? undefined : 5 * 60 * 1000,
      })
      // Live progress from driver events; the worker row itself is settled
      // exactly once, below, from the same awaited promise.
      const result = await task.done
      settle(worker, signal, () => ({
        status: 'completed',
        result: result.text,
      }))
      if (signal.aborted && result.text?.trim()) {
        // A stop raced with completion. Preserve the answer without reopening the row.
        worker.result = result.text
        void persist()
      }
    } catch (e) {
      settle(worker, signal, () => failurePatch(e, worker))
    } finally {
      partialTexts.delete(worker.id)
      signals.delete(worker.id)
      pump()
    }
  }

  /**
   * Keep the last streamed text on a row the user already stopped. Status is
   * never touched: 终态不反转, only the partial result is preserved.
   */
  function keepPartialResult(worker: WorkerStatus): void {
    if (worker.status !== 'stopped') return
    const text = partialTexts.get(worker.id)
    if (text?.trim()) worker.result = text
  }

  function failurePatch(e: unknown, worker: WorkerStatus): Partial<WorkerStatus> {
    const progress = undefined
    if (e instanceof StartTaskError) {
      if (e.code === 'aborted') {
        return {
          status: 'stopped',
          error: undefined,
          errorCode: 'aborted',
          progress,
          // Whatever streamed before the stop stays readable (A06 部分结果).
          result: partialTexts.get(worker.id),
        }
      }
      return {
        status: 'failed',
        error: e.message,
        errorCode: e.code,
        progress,
        completed_at: Date.now(),
      }
    }
    return {
      status: 'failed',
      error: e instanceof Error ? e.message : String(e),
      errorCode: 'run-failed',
      progress,
      completed_at: Date.now(),
    }
  }

  /**
   * Apply a terminal patch exactly once per attempt. Guards against the
   * double-settle race between the `task.done` continuation above and the
   * awaiting try/catch, and against a late stop() arriving after completion
   * (the terminal state never flips back to stopped).
   */
  function settle(
    worker: WorkerStatus,
    signal: AbortSignal,
    patch: () => Partial<WorkerStatus>
  ): void {
    if (worker.status !== 'running' && worker.status !== 'idle') return
    const applied = patch()
    Object.assign(worker, applied)
    if (applied.status && applied.status !== 'running' && applied.status !== 'idle') {
      worker.completed_at = worker.completed_at ?? Date.now()
      worker.progress = undefined
      if (signal.aborted && applied.status === 'failed') {
        // The user pressed stop; never surface a cancel as an engine failure.
        worker.status = 'stopped'
        worker.errorCode = 'aborted'
        worker.error = undefined
      }
      void persist()
      onWorkerComplete?.(worker)
    }
  }

  /** Abort a running worker. Idempotent; racing with completion keeps the terminal state. */
  function stop(id: string) {
    const worker = findWorker(id)
    if (!worker) return
    signals.get(id)?.abort()
    if (worker.status === 'running' || worker.status === 'idle') {
      worker.status = 'stopped'
      worker.completed_at = Date.now()
      worker.progress = undefined
      worker.errorCode = 'aborted'
      keepPartialResult(worker)
      void persist()
      onWorkerComplete?.(worker)
    }
    pump()
  }

  /** Remove a worker from the list (aborting it first if needed). */
  function remove(id: string) {
    stop(id)
    workers.value = workers.value.filter(w => w.id !== id)
    specs.delete(id)
    signals.delete(id)
    void persist()
  }

  /** Drop all finished (completed/failed/stopped/interrupted) workers. */
  function clearFinished() {
    workers.value = workers.value.filter(w => w.status === 'running' || w.status === 'idle')
    void persist()
  }

  /**
   * Persist the whole worker list (capped): finished rows are the readable
   * history, while rows still queued/running must be persisted too — they are
   * exactly what reload recovery reclassifies as interrupted.
   */
  async function persist(): Promise<void> {
    try {
      const { setItem } = useStorage()
      const history = workers.value.slice(-POOL_HISTORY_LIMIT).map(toStoredWorker)
      await setItem(POOL_STORAGE_KEY, history)
    } catch (e) {
      console.warn('Failed to persist agent pool history:', e)
    }
  }

  /**
   * Reload-time recovery: merge persisted history into the fresh worker list
   * and mark every previously active task as interrupted (the renderer that
   * owned it is gone; per architecture.md 已启动且无法确认结果的步骤标记中断).
   */
  async function loadPersisted(): Promise<void> {
    if (loadedFromStorage.value) return
    loadedFromStorage.value = true
    try {
      const { getItem } = useStorage()
      const stored = (await getItem<StoredWorker[]>(POOL_STORAGE_KEY)) ?? []
      const recovered: WorkerStatus[] = stored.map(row => ({
        ...row,
        status:
          row.status === 'running' || row.status === 'idle' ? ('interrupted' as const) : row.status,
        interrupted: row.status === 'running' || row.status === 'idle',
      }))
      workers.value = [...recovered, ...workers.value]
    } catch (e) {
      console.warn('Failed to restore agent pool history:', e)
    }
  }

  return {
    maxWorkers,
    workers,
    runningCount,
    hasUnfinished,
    schedule,
    stop,
    remove,
    clearFinished,
    setOnWorkerComplete,
    persist,
    loadPersisted,
  }
})
