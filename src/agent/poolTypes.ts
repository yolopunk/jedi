// Background task data model shared by the pool store and its UI.
//
// `TaskSpec` is frozen at submit time (P1-02): the engine descriptor, the
// working directory and the permission shape travel with the task, so a
// later engine switch or model change never rewires a queued/running run.
// `WorkerStatus` is the reactive projection the pool panel renders; it also
// persists to local storage so reopening the app restores history and marks
// previously active tasks as interrupted (P1-03 恢复语义).

import type { EngineDescriptor } from '@/agent/hub/types'

export type WorkerStatusKind =
  | 'idle'
  | 'running'
  | 'completed'
  | 'failed'
  | 'stopped'
  | 'interrupted'

/**
 * How the task is allowed to execute:
 * - 'builtin-background': builtin keyring path, write/system tools denied
 *   unless on the user's explicit always-allow list (no unattended prompts).
 * - 'discussion': external engine through the restricted discussion policy;
 *   requires an absolute cwd supplied by the user.
 */
export type TaskExecMode = 'builtin-background' | 'discussion'

/** Preclassified failure of a task that never reached a driver handle. */
export type TaskPreflightCode =
  | 'engine-missing'
  | 'driver-missing'
  | 'auth-required'
  | 'engine-unsupported'
  | 'invalid-installation'
  | 'cwd-required'
  | 'mode-unsupported'
  | 'missing-runtime-evidence'

export interface TaskSpec {
  id: string
  description: string
  prompt: string
  /** Frozen at submit; the pool never re-resolves the live UI selection. */
  engine: EngineDescriptor
  mode: TaskExecMode
  /** Absolute working directory for external (discussion) tasks. */
  cwd?: string
  /** Legacy field kept for callers that predate engine freezing. */
  abort_on_error?: boolean
}

export interface WorkerStatus {
  id: string
  task_id?: string
  description: string
  status: WorkerStatusKind
  /** Engine id the task was frozen to ("builtin" | "<agentId>@<host>"). */
  engineId?: string
  /** Display name of the executor at freeze time. */
  executorName?: string
  mode?: TaskExecMode
  cwd?: string
  progress?: string
  started_at?: number
  completed_at?: number
  result?: string
  error?: string
  /** i18n key suffix (agentPool.errors.<code>) for preflight failures. */
  errorCode?: TaskPreflightCode | 'aborted' | 'timeout' | 'run-failed'
  /** True when the run was ended by an app restart rather than the user. */
  interrupted?: boolean
}

export interface WorkerResult {
  worker_id: string
  task_id: string
  status: WorkerStatusKind
  result?: string
  error?: string
  duration_ms?: number
}
