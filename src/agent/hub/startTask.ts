// Unified background-task launcher (M1 P1-02/P1-03).
//
// The single entry the worker pool uses to start a run, no matter which
// engine backs it. The caller freezes the selected engine descriptor at
// submit time (docs/personal-agent/architecture.md: "每次执行冻结配置。禁止
// 以当前 UI 选中项或默认服务替换缺失安装"); this module preflights the frozen
// target and drives the run through the matching hub driver — builtin
// included, so a background task and the foreground chat share one execution
// path instead of runAgent being called ad hoc.
//
// Hard rules encoded here:
// - An explicit engine is never substituted: a missing driver or a failed
//   preflight is a loud failure (A01 无隐式切换), never a builtin fallback.
// - External engines launch with the restricted 'discussion' policy and an
//   explicit absolute cwd supplied by the user; their own login is used and
//   the Jedi API key is never queried (capabilities.usesJediKey false).
// - Builtin background runs keep the keyring path but never auto-allow
//   write/system tools: the pool passes a confirmTool that only admits tools
//   on the user's explicit "always allow" list, so an unattended run can
//   never sit waiting for a confirmation no one will give.
// - Cancellation works before the driver handle exists (pre-spawn) and races
//   with settlement resolve in favor of the user's stop (aborted).
//
// Evidence note: the taskCapabilities slots 'background'/'groupDiscussion'
// additionally require recorded probe evidence (P0-01 matrix). That store
// does not exist in the app yet; evaluating them here would permanently block
// every external engine and silently push users back to the builtin path —
// the exact substitution P1-03 forbids. This preflight therefore enforces the
// evidence-independent structural gates ('direct' common block: tier,
// installation, auth status; plus restricted-mode declaration and absolute
// cwd) and leaves evidence-gated slot evaluation to callers that own the
// probe matrix.

import type { ConfirmToolRequest, RunAgentHooks, RunAgentResult } from '@/agent/runAgent'
import { driverFor } from './registry'
import type { TaskCapabilityRequest } from './taskCapabilities'
import { evaluateTaskCapability, isAbsoluteTaskCwd } from './taskCapabilities'
import type {
  AgentDriver,
  DriverHandle,
  DriverStartOpts,
  EngineDescriptor,
  GroupChatMode,
} from './types'

export type StartTaskFailureCode =
  | 'engine-missing'
  | 'driver-missing'
  | 'auth-required'
  | 'engine-unsupported'
  | 'invalid-installation'
  | 'cwd-required'
  | 'mode-unsupported'
  | 'missing-runtime-evidence'
  | 'aborted'
  | 'timeout'
  | 'run-failed'

/** Stable, user-presentable failure; `code` feeds i18n lookups. */
export class StartTaskError extends Error {
  constructor(
    public code: StartTaskFailureCode,
    message: string,
    public engineId?: string
  ) {
    super(message)
    this.name = 'StartTaskError'
  }
}

/** Builtin launch credentials resolved by the pool from its own stores. */
export interface BuiltinLaunch {
  provider: string
  model: string
  apiKey: string
  endpoint?: string
}

/** Options accepted by startAgentTask. Everything identity-related is frozen. */
export interface StartAgentTaskOptions {
  /** The engine that runs this task; never re-resolved from live UI state. */
  engine: EngineDescriptor
  prompt: string
  sessionId: string
  /** Absolute working directory; required for external (discussion) runs. */
  cwd?: string
  signal?: AbortSignal
  /** Builtin-only credentials and tool gate; ignored for external engines. */
  builtin?: BuiltinLaunch
  confirmTool?: (req: ConfirmToolRequest) => Promise<boolean>
  /** Forwarded to the driver after wrapping with idle-activity tracking. */
  hooks?: RunAgentHooks
  /** Idle timeout for external engines; builtin runs stream via runAgent. */
  idleTimeoutMs?: number
}

export interface StartedAgentTask {
  engineId: string
  /** Capabilities of the driver that accepted the run. */
  capabilities: DriverHandle['capabilities']
  /** Settles with the run result; rejects with StartTaskError on any failure. */
  done: Promise<RunAgentResult>
  /** Abort the run, keeping partial output; safe before/after settlement. */
  abort: () => void
}

function failureCodeFromReason(reason: string): StartTaskFailureCode | null {
  switch (reason) {
    case 'fallback-forbidden':
    case 'engine-unsupported':
      return 'engine-unsupported'
    case 'invalid-installation':
      return 'invalid-installation'
    case 'auth-required':
      return 'auth-required'
    case 'cwd-required':
      return 'cwd-required'
    case 'mode-unsupported':
      return 'mode-unsupported'
    default:
      // Evidence-driven codes ('missing-runtime-evidence', ...) cannot result
      // from the structural 'direct' evaluation used below.
      return null
  }
}

/** External engines are pinned to the group discussion policy; builtin keeps
 * its own keyring executor without a group mode. */
function modeForEngine(engine: EngineDescriptor): GroupChatMode | undefined {
  if (engine.tier === 'builtin') return undefined
  return 'discussion'
}

/**
 * Preflight the frozen engine; throws StartTaskError and never substitutes.
 * Only the identity fields are read, so callers may preflight at submit time
 * with a partial options object before a run exists.
 */
export function preflightAgentTask(
  options: Pick<StartAgentTaskOptions, 'engine' | 'cwd'>
): AgentDriver {
  const { engine } = options
  if (!engine) throw new StartTaskError('engine-missing', 'No engine was frozen for this task')
  if (engine.tier === 'B') throw new StartTaskError('engine-unsupported', engine.name, engine.id)
  const driver = driverFor(engine)
  if (!driver) {
    throw new StartTaskError(
      'driver-missing',
      `Agent adapter unavailable: ${engine.name}`,
      engine.id
    )
  }
  if (engine.tier === 'builtin') return driver

  const structural: TaskCapabilityRequest = {
    engine,
    capabilities: driver.capabilities,
    requestedEngineId: engine.id,
    cwd: options.cwd,
    evidence: null,
  }
  const verdict = evaluateTaskCapability(structural, 'direct')
  if (!verdict.ok) {
    const code = failureCodeFromReason(verdict.reason) ?? 'engine-unsupported'
    throw new StartTaskError(code, `${engine.name}: ${verdict.reason}`, engine.id)
  }
  if (!isAbsoluteTaskCwd(options.cwd)) {
    throw new StartTaskError(
      'cwd-required',
      `${engine.name} background tasks require an explicit absolute working directory`,
      engine.id
    )
  }
  if (!(driver.capabilities.groupChatModes ?? []).includes('discussion')) {
    throw new StartTaskError(
      'mode-unsupported',
      `${engine.name} does not support the restricted discussion execution path`,
      engine.id
    )
  }
  return driver
}

/**
 * Start one background run on the frozen engine. Resolves when the driver
 * settles; rejects with StartTaskError for preflight failures, aborts and
 * idle timeouts. External engines keep partial output inside the result the
 * caller observes through the aborted rejection path (pool maps it to
 * 'stopped', preserving whatever streamed before the stop).
 */
export async function startAgentTask(options: StartAgentTaskOptions): Promise<StartedAgentTask> {
  const driver = preflightAgentTask(options)
  const { engine, signal } = options
  const engineMode = modeForEngine(engine)

  const controller = new AbortController()
  const cancelled = () => new StartTaskError('aborted', 'Task was cancelled', engine.id)
  await Promise.resolve()
  if (signal?.aborted) throw cancelled()

  // 私钥边界：builtin 凭据只允许进入内置驱动。外部引擎一律以空凭据构建
  // 启动参数——即使调用方误传了 builtin，Jedi Key 也不可能出现在外部 CLI
  // 的启动配置里（A2 私钥转发；外部引擎只用自己的登录）。
  const builtin = engine.tier === 'builtin' ? options.builtin : undefined
  const opts: DriverStartOpts = {
    provider: builtin?.provider ?? '',
    model: builtin?.model ?? '',
    apiKey: builtin?.apiKey ?? '',
    endpoint: builtin?.endpoint,
    messages: [{ role: 'user', content: options.prompt }],
    sessionId: options.sessionId,
    confirmTool: options.confirmTool,
    signal: controller.signal,
    engine,
    ...(options.cwd !== undefined ? { cwd: options.cwd } : {}),
    ...(engineMode !== undefined ? { executionMode: engineMode } : {}),
  }

  let handle: DriverHandle | null = null
  let watchdog: ReturnType<typeof setInterval> | undefined

  const abort = () => {
    if (!controller.signal.aborted) {
      controller.abort()
      handle?.abort?.()
    }
  }

  signal?.addEventListener('abort', abort, { once: true })
  let lastActivityAt = Date.now()
  const done = (async (): Promise<RunAgentResult> => {
    const callerHooks = options.hooks ?? {}
    // Wrap every caller hook so any driver activity resets the idle watchdog.
    const hooks: RunAgentHooks = new Proxy(callerHooks, {
      get: (target, property) => {
        if (typeof property !== 'string') return undefined
        const value = (target as Record<string, unknown>)[property]
        if (typeof value !== 'function') return undefined
        return (...args: unknown[]) => {
          lastActivityAt = Date.now()
          return (value as (...fnArgs: unknown[]) => unknown)(...args)
        }
      },
    })
    const timeout = options.idleTimeoutMs
    const stalled = timeout
      ? new Promise<never>((_, reject) => {
          watchdog = setInterval(
            () => {
              if (Date.now() - lastActivityAt < timeout) return
              reject(new StartTaskError('timeout', engine.name + ' idle timeout', engine.id))
              abort()
            },
            Math.min(timeout, 5000)
          )
        })
      : null
    const run = async () => {
      handle = await driver.start(opts, hooks)
      if (controller.signal.aborted) {
        void handle.done.catch(() => {})
        handle.abort?.()
        throw cancelled()
      }
      return handle.done
    }
    try {
      const result = await (stalled ? Promise.race([run(), stalled]) : run())
      if (controller.signal.aborted) throw cancelled()
      return result
    } catch (error) {
      if (error instanceof StartTaskError) throw error
      if (controller.signal.aborted) throw cancelled()
      throw new StartTaskError(
        'run-failed',
        error instanceof Error ? error.message : String(error),
        engine.id
      )
    } finally {
      clearInterval(watchdog)
      signal?.removeEventListener('abort', abort)
    }
  })()
  return { engineId: engine.id, capabilities: driver.capabilities, done, abort }
}
