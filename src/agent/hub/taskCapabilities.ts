// Task-level capability gate for the personal-agent unified entry (M0-cap2,
// fail-closed rework in M0-cap3).
//
// Pure decision functions for P0-01 (engine capability matrix) and P0-04
// (execution decision record): given an EngineDescriptor, its
// DriverCapabilities and the recorded probe evidence, decide whether a task
// may run as direct chat / group discussion / background / unattended
// automation, and return one stable reason code per capability
// (docs/personal-agent/requirements.md PA-01, PA-07; architecture.md
// "引擎能力按安装、版本、宿主和场景分别验证").
//
// Hard rules encoded here:
// - An explicit target is never substituted: evaluating any engine other
//   than the requested one yields 'fallback-forbidden' (A01 无隐式切换,
//   PA-01 绑定本地引擎时不得转入内置模型队列).
// - Unattended automation is fail closed (P0-04):
//   - only a native Codex binary qualifies: spawn kind 'windows-exe' on a
//     windows host or 'unix' on macos/linux. windows-cmd npm shims, WSL
//     launches, app-execution aliases and host/kind mismatches yield
//     'native-binary-required'; there is no downgrade path, and no evidence
//     quality can bless a refused shape.
//   - the detected installation exe must be an absolute path and must be
//     exactly what the spawn launches; probe evidence is bound to
//     engineId + agentId + host + exe and ignored otherwise (two installs
//     share "<agentId>@<host>", so an unbound exe would leak across them).
//   - the running engine's own installation version is mandatory: a missing
//     version is never replaced by probedVersion, the probe version must
//     match it exactly, and it must sit in an explicit nonempty
//     policy.verifiedVersions allowlist.
//   - evidence.verification must be exactly 'verified' and evidence.auth
//     exactly 'authenticated'; unknown runtime values fail closed as missing
//     evidence / missing auth.
//   - a real verified read-only run is mandatory. There is no policy flag
//     that waives it — relaxing that is a future code change to this gate,
//     never an input (the former automationReadOnlyRequired escape hatch was
//     removed for exactly that reason).
// - Simulated (仅模拟) evidence stays distinguishable from real verification
//   (已实测) through verdict.evidenceLevel: simulated evidence may back
//   user-attended runs but never the restricted group policy or automation.
//
// Type-only imports keep this module loadable by `node --strip-types` from
// replay scripts without a bundler; no third-party dependencies. M1's task
// service should call evaluateTaskCapabilities as its preflight and
// describeTaskCapabilities to render the same result — keep the reason codes
// stable when extending. The cwd predicate mirrors drivers/groupPolicy.ts
// validateDriverStart and must stay in sync with it.

import type { DriverCapabilities, EngineDescriptor, SpawnSpec } from './types'

/** Capability slots of the unified task entry, evaluated independently. */
export const TASK_CAPABILITY_KEYS = [
  'direct',
  'groupDiscussion',
  'background',
  'automation',
] as const

export type TaskCapabilityKey = (typeof TASK_CAPABILITY_KEYS)[number]

/**
 * Reason codes per capability. 'ok' when the capability may run; every other
 * code names the first blocking condition in a documented precedence order.
 * Codes are part of the M1 contract (task records, task center, i18n keys).
 */
export type TaskCapabilityReason =
  | 'ok'
  /** Task names an explicit engine; this evaluation is a different engine. */
  | 'fallback-forbidden'
  /** Tier B driver, no usable installation, or probe concluded unsupported. */
  | 'engine-unsupported'
  /** Detected installation exists but is broken (invalid path/spawn). */
  | 'invalid-installation'
  /** needs_auth installation or unauthenticated/unknown probe auth. */
  | 'auth-required'
  /** Driver does not declare the required group chat mode. */
  | 'mode-unsupported'
  /** Group/automation runs need a nonempty absolute working directory. */
  | 'cwd-required'
  /** Automation launches the native binary only (no cmd shim/WSL/alias). */
  | 'native-binary-required'
  /** No probe evidence for this installation, or evidence still pending. */
  | 'missing-runtime-evidence'
  /** Only simulated (仅模拟) evidence exists; not enough for this capability. */
  | 'evidence-simulated'
  /** Installed/probed CLI version does not match the verified version set. */
  | 'version-unverified'
  /** Restricted group/automation launch policy not confirmed by a probe. */
  | 'policy-unverified'
  /** Automation restricted to read-only, but no verified read-only run. */
  | 'read-only-unverified'
  /** Automation entry switched off by policy (P0-04 hard gate). */
  | 'automation-disabled'

/** Soft findings attached to allowed verdicts; they never block a run. */
export type TaskCapabilityWarning =
  | 'status-unconfirmed'
  | 'version-unverified'
  | 'evidence-simulated'
  | 'uses-jedi-key'

/** P0-01 matrix status of one installation: 已实测 / 仅模拟 / 不支持 / 待验证. */
export type ProbeVerification = 'verified' | 'simulated' | 'unsupported' | 'pending'

/** Recorded probe evidence for one engine installation (P0-01 matrix row). */
export interface EngineProbeEvidence {
  /** Must match the evaluated descriptor exactly; otherwise the evidence is ignored. */
  engineId: string
  agentId: string
  host: string
  /**
   * Absolute exe of the probed installation. Required whenever the engine has
   * an installation: installs share "<agentId>@<host>", so evidence bound to
   * another exe — or to no exe at all — is ignored for this engine.
   */
  exe?: string
  verification: ProbeVerification
  /** CLI version the probe actually ran against; null when not captured. */
  probedVersion?: string | null
  /** Auth state observed by the probe on this installation. */
  auth: 'authenticated' | 'unauthenticated' | 'unknown'
  /** Restricted group/automation launch policy confirmed on this installation+version. */
  restrictedGroupPolicyVerified?: boolean
  /** A real end-to-end run inside the declared read-only boundary completed. */
  readOnlyRunVerified?: boolean
  /** Probe timestamp (ISO 8601); staleness decisions stay with the caller. */
  probedAt?: string
}

/** Deployment-side gates the caller owns (version pin list, entry switches). */
export interface TaskCapabilityPolicy {
  /**
   * CLI versions the restricted group/automation policy was verified on.
   * Attended slots may fall back to evidence.probedVersion provenance when
   * absent; automation requires an explicit nonempty list that contains the
   * running version.
   */
  verifiedVersions?: readonly string[]
  /** Master switch of the automation entry (P0-04). Default: enabled. */
  automationEnabled?: boolean
}

export interface TaskCapabilityRequest {
  engine: EngineDescriptor
  /** Capabilities of the driver that would run this engine. */
  capabilities: DriverCapabilities
  /** Probe evidence for this engine; evidence for another engine is ignored. */
  evidence?: EngineProbeEvidence | null
  policy?: TaskCapabilityPolicy
  /**
   * Engine id the task explicitly targets (user pick, role binding or plan
   * target). Evaluating any other engine then yields 'fallback-forbidden'.
   */
  requestedEngineId?: string
  /** Working directory requested for the run; group/automation need it absolute. */
  cwd?: string
}

/** 'real' 已实测 · 'simulated' 仅模拟 · 'static' descriptor-only 待验证. */
export type EvidenceLevel = 'real' | 'simulated' | 'static'

export interface TaskCapabilityVerdict {
  capability: TaskCapabilityKey
  ok: boolean
  reason: TaskCapabilityReason
  evidenceLevel: EvidenceLevel
  /** Populated only when ok; blocked verdicts carry the reason instead. */
  warnings: TaskCapabilityWarning[]
}

export interface TaskCapabilityReport {
  engineId: string
  verdicts: Record<TaskCapabilityKey, TaskCapabilityVerdict>
}

/** Windows drive, UNC or POSIX-rooted absolute path. */
function isAbsolutePath(path: string): boolean {
  return /^[A-Za-z]:[\\/]/.test(path) || path.startsWith('/') || /^\\\\[^\\]+\\[^\\]+/.test(path)
}

/** Mirrors validateDriverStart's absolute-path rule; keep the two in sync. */
export function isAbsoluteTaskCwd(cwd: string | undefined): boolean {
  if (typeof cwd !== 'string' || !cwd.trim() || /[\0\r\n]/.test(cwd)) return false
  return isAbsolutePath(cwd)
}

/**
 * Evidence only counts when it describes exactly the evaluated installation:
 * agentId/host via the descriptor, plus the absolute exe — installs share
 * "<agentId>@<host>", so foreign or unbound exe evidence is ignored the same
 * way evidence for another engine is.
 */
function evidenceFor(
  engine: EngineDescriptor,
  evidence: EngineProbeEvidence | null | undefined
): EngineProbeEvidence | null {
  if (!evidence) return null
  if (
    evidence.engineId !== engine.id ||
    evidence.agentId !== engine.agentId ||
    evidence.host !== engine.host
  ) {
    return null
  }
  const exe = engine.installation?.exe
  if (
    exe !== undefined &&
    (typeof evidence.exe !== 'string' || !evidence.exe || evidence.exe !== exe)
  ) {
    return null
  }
  return evidence
}

function evidenceLevel(evidence: EngineProbeEvidence | null): EvidenceLevel {
  if (evidence?.verification === 'verified') return 'real'
  if (evidence?.verification === 'simulated') return 'simulated'
  return 'static'
}

/**
 * Loose version heuristic for warnings, the attended group gate and the
 * builtin engine (which has no CLI installation of its own). Automation never
 * relies on it — see automationVersionBlock for the fail-closed gate.
 */
function versionUnverified(
  engine: EngineDescriptor,
  evidence: EngineProbeEvidence | null,
  policy: TaskCapabilityPolicy | undefined
): boolean {
  const installed = engine.installation?.version ?? null
  const probed = evidence?.probedVersion ?? null
  // Probe evidence is tied to the version it ran on: an upgraded CLI invalidates it.
  if (installed && probed && installed !== probed) return true
  const version = installed ?? probed
  if (!version) return true
  const list = policy?.verifiedVersions
  if (list && list.length > 0) return !list.includes(version)
  // Without a version pin list, evidence must carry version provenance itself.
  return !probed
}

/**
 * Automation version gate (fail closed): the running engine's own version is
 * mandatory — probedVersion never substitutes it — must equal the probe's
 * version exactly, and must sit in an explicit nonempty allowlist. Runtime
 * junk (missing fields, empty or non-array lists) fails closed too.
 */
function automationVersionBlock(
  engine: EngineDescriptor,
  evidence: EngineProbeEvidence | null,
  policy: TaskCapabilityPolicy | undefined
): boolean {
  const installed = engine.installation?.version
  const probed = evidence?.probedVersion
  if (typeof installed !== 'string' || !installed) return true
  if (typeof probed !== 'string' || !probed || probed !== installed) return true
  const list = policy?.verifiedVersions
  if (!Array.isArray(list) || list.length === 0) return true
  return !list.includes(installed)
}

/**
 * Unattended runs launch the detected binary directly, so only native spawns
 * qualify: 'windows-exe' on a windows host, 'unix' on macos/linux.
 * windows-cmd npm shims, WSL launches, app-execution aliases ('windows-app')
 * and any host/kind mismatch are refused. No evidence quality downgrades
 * this gate; WSL keeps working for attended slots.
 */
const NATIVE_AUTOMATION_SPAWN_KINDS: ReadonlySet<SpawnSpec['kind']> = new Set([
  'windows-exe',
  'unix',
])

function nativeBinaryBlock(engine: EngineDescriptor): TaskCapabilityReason | null {
  if (engine.host === 'wsl' || engine.host.startsWith('wsl:')) return 'native-binary-required'
  const spawn = engine.installation?.spawn
  if (!spawn || !NATIVE_AUTOMATION_SPAWN_KINDS.has(spawn.kind)) return 'native-binary-required'
  if (spawn.kind === 'windows-exe' && engine.host !== 'windows') return 'native-binary-required'
  if (spawn.kind === 'unix' && engine.host !== 'macos' && engine.host !== 'linux') {
    return 'native-binary-required'
  }
  return null
}

/**
 * The probe evidence is bound to one absolute exe, and the spawn must launch
 * exactly that file: a relative path or a detection/spawn disagreement means
 * nobody can say what would actually run, so automation refuses.
 */
function automationExeBlock(engine: EngineDescriptor): TaskCapabilityReason | null {
  const exe = engine.installation?.exe
  const spawnExe = engine.installation?.spawn?.exe
  if (typeof exe !== 'string' || !isAbsolutePath(exe)) return 'invalid-installation'
  // spawnExe must equal exe, so its absoluteness is already settled above;
  // the exact-path match is the binding that matters.
  if (typeof spawnExe !== 'string' || spawnExe !== exe) {
    return 'invalid-installation'
  }
  return null
}

/**
 * Restricted slots (group discussion, automation) run only on real 已实测
 * evidence. Absent, pending and unknown runtime values fail closed as
 * missing; simulated stays an explicitly separate reason. commonBlock has
 * already rejected 'unsupported'.
 */
function verifiedEvidenceGate(evidence: EngineProbeEvidence | null): TaskCapabilityReason | null {
  if (!evidence) return 'missing-runtime-evidence'
  if (evidence.verification === 'verified') return null
  if (evidence.verification === 'simulated') return 'evidence-simulated'
  return 'missing-runtime-evidence'
}

/** The restricted native launch is version-specific; only `true` confirms it. */
function restrictedPolicyGate(evidence: EngineProbeEvidence | null): TaskCapabilityReason | null {
  return evidence?.restrictedGroupPolicyVerified === true ? null : 'policy-unverified'
}

/** Gates shared by every capability, in precedence order. */
function commonBlock(
  engine: EngineDescriptor,
  evidence: EngineProbeEvidence | null,
  requestedEngineId: string | undefined
): TaskCapabilityReason | null {
  if (requestedEngineId !== undefined && requestedEngineId !== engine.id) {
    return 'fallback-forbidden'
  }
  if (engine.tier === 'B') return 'engine-unsupported'
  if (evidence?.verification === 'unsupported') return 'engine-unsupported'
  if (engine.tier === 'builtin') return null
  const installation = engine.installation
  if (!installation || !installation.exe || !installation.spawn) return 'engine-unsupported'
  if (installation.status === 'invalid_path') return 'invalid-installation'
  if (installation.status === 'needs_auth' || evidence?.auth === 'unauthenticated') {
    return 'auth-required'
  }
  return null
}

function warningsFor(
  engine: EngineDescriptor,
  capabilities: DriverCapabilities,
  evidence: EngineProbeEvidence | null,
  policy: TaskCapabilityPolicy | undefined
): TaskCapabilityWarning[] {
  const warnings: TaskCapabilityWarning[] = []
  if (capabilities.usesJediKey) warnings.push('uses-jedi-key')
  if (engine.tier !== 'builtin' && (engine.installation?.status ?? 'unknown') === 'unknown') {
    warnings.push('status-unconfirmed')
  }
  if (versionUnverified(engine, evidence, policy)) warnings.push('version-unverified')
  if (evidenceLevel(evidence) === 'simulated') warnings.push('evidence-simulated')
  return warnings
}

function blockedVerdict(
  capability: TaskCapabilityKey,
  reason: TaskCapabilityReason,
  evidence: EngineProbeEvidence | null
): TaskCapabilityVerdict {
  return { capability, ok: false, reason, evidenceLevel: evidenceLevel(evidence), warnings: [] }
}

function allowedVerdict(
  capability: TaskCapabilityKey,
  engine: EngineDescriptor,
  capabilities: DriverCapabilities,
  evidence: EngineProbeEvidence | null,
  policy: TaskCapabilityPolicy | undefined
): TaskCapabilityVerdict {
  return {
    capability,
    ok: true,
    reason: 'ok',
    evidenceLevel: evidenceLevel(evidence),
    warnings: warningsFor(engine, capabilities, evidence, policy),
  }
}

function evaluateCapability(
  request: TaskCapabilityRequest,
  capability: TaskCapabilityKey
): TaskCapabilityVerdict {
  const { engine, capabilities, policy } = request
  const evidence = evidenceFor(engine, request.evidence)
  const common = commonBlock(engine, evidence, request.requestedEngineId)
  if (common) return blockedVerdict(capability, common, evidence)

  switch (capability) {
    case 'direct':
      // User-attended single chat: descriptor-level readiness is enough;
      // unconfirmed status and unverified versions surface as warnings and
      // the first real run confirms them (architecture: unknown 允许用户
      // 主动发起的受限验证).
      return allowedVerdict(capability, engine, capabilities, evidence, policy)

    case 'groupDiscussion': {
      if (!(capabilities.groupChatModes ?? []).includes('discussion')) {
        return blockedVerdict(capability, 'mode-unsupported', evidence)
      }
      if (!isAbsoluteTaskCwd(request.cwd)) {
        return blockedVerdict(capability, 'cwd-required', evidence)
      }
      // The restricted native launch (--tools/--permission-prompts none,
      // read-only sandbox) is version-specific; only a real probe on this
      // installation can confirm it, so simulated evidence is not enough.
      const evidenceReason = verifiedEvidenceGate(evidence)
      if (evidenceReason) return blockedVerdict(capability, evidenceReason, evidence)
      if (versionUnverified(engine, evidence, policy)) {
        return blockedVerdict(capability, 'version-unverified', evidence)
      }
      const policyReason = restrictedPolicyGate(evidence)
      if (policyReason) return blockedVerdict(capability, policyReason, evidence)
      return allowedVerdict(capability, engine, capabilities, evidence, policy)
    }

    case 'background': {
      // Hidden-window runs leave the user without a visible failure path
      // (P0-03), so they need at least a recorded probe; simulated evidence
      // is acceptable for the experiment and stays flagged as such.
      if (!evidence || evidence.verification === 'pending') {
        return blockedVerdict(capability, 'missing-runtime-evidence', evidence)
      }
      return allowedVerdict(capability, engine, capabilities, evidence, policy)
    }

    case 'automation': {
      // Unattended runs always use the restricted scoped launch (isolated
      // cwd), so the shape gates come first.
      if (!isAbsoluteTaskCwd(request.cwd)) {
        return blockedVerdict(capability, 'cwd-required', evidence)
      }
      if (policy?.automationEnabled === false) {
        return blockedVerdict(capability, 'automation-disabled', evidence)
      }
      if (engine.tier !== 'builtin') {
        // Fail closed on the binary itself: only a native Codex binary may
        // run unattended, the detected exe must be absolute and exactly what
        // the spawn launches, and no evidence quality downgrades these gates.
        const shapeReason = nativeBinaryBlock(engine)
        if (shapeReason) return blockedVerdict(capability, shapeReason, evidence)
        const exeReason = automationExeBlock(engine)
        if (exeReason) return blockedVerdict(capability, exeReason, evidence)
      }
      // P0-01/PA-07: real 已实测 evidence on the exact installation only —
      // simulated probes, unknown runtime values, unauthenticated probes,
      // version drift and unconfirmed restricted policies all block.
      const evidenceReason = verifiedEvidenceGate(evidence)
      if (evidenceReason) return blockedVerdict(capability, evidenceReason, evidence)
      if (evidence?.auth !== 'authenticated') {
        return blockedVerdict(capability, 'auth-required', evidence)
      }
      const drifted =
        engine.tier === 'builtin'
          ? versionUnverified(engine, evidence, policy)
          : automationVersionBlock(engine, evidence, policy)
      if (drifted) return blockedVerdict(capability, 'version-unverified', evidence)
      const policyReason = restrictedPolicyGate(evidence)
      if (policyReason) return blockedVerdict(capability, policyReason, evidence)
      // A real verified read-only run is mandatory and cannot be waived by
      // any policy input; relaxing this is a deliberate code change to this
      // gate (the former automationReadOnlyRequired escape hatch is gone).
      if (evidence?.readOnlyRunVerified !== true) {
        return blockedVerdict(capability, 'read-only-unverified', evidence)
      }
      return allowedVerdict(capability, engine, capabilities, evidence, policy)
    }
  }
}

/** Evaluate all four capability slots for one engine in one call. */
export function evaluateTaskCapabilities(request: TaskCapabilityRequest): TaskCapabilityReport {
  const verdicts = {} as Record<TaskCapabilityKey, TaskCapabilityVerdict>
  for (const capability of TASK_CAPABILITY_KEYS) {
    verdicts[capability] = evaluateCapability(request, capability)
  }
  return { engineId: request.engine.id, verdicts }
}

/** Evaluate a single capability slot (M1 preflight on one entry point). */
export function evaluateTaskCapability(
  request: TaskCapabilityRequest,
  capability: TaskCapabilityKey
): TaskCapabilityVerdict {
  return evaluateCapability(request, capability)
}

// ---------------------------------------------------------------------------
// Display projection: the task center renders detection/verdict results from
// these rows. Reason/warning codes above are the stable i18n contract; the
// labels below are ready-to-render defaults the UI may override.
// ---------------------------------------------------------------------------

export interface TaskCapabilityDisplayRow {
  capability: TaskCapabilityKey
  ok: boolean
  reason: TaskCapabilityReason
  evidenceLevel: EvidenceLevel
  warnings: TaskCapabilityWarning[]
  capabilityLabelZh: string
  capabilityLabelEn: string
  reasonLabelZh: string
  reasonLabelEn: string
  evidenceLevelLabelZh: string
  warningLabelsZh: string[]
}

const CAPABILITY_LABELS: Record<TaskCapabilityKey, { zh: string; en: string }> = {
  direct: { zh: '单聊', en: 'Direct chat' },
  groupDiscussion: { zh: '群聊讨论', en: 'Group discussion' },
  background: { zh: '后台运行', en: 'Background run' },
  automation: { zh: '无人值守自动化', en: 'Unattended automation' },
}

const REASON_LABELS: Record<TaskCapabilityReason, { zh: string; en: string }> = {
  ok: { zh: '可用', en: 'Available' },
  'fallback-forbidden': {
    zh: '不是任务指定的引擎，已阻止隐式切换',
    en: 'Not the engine this task targets; implicit switching is blocked',
  },
  'engine-unsupported': { zh: '引擎或宿主不受支持', en: 'Engine or host unsupported' },
  'invalid-installation': {
    zh: '安装无效（路径或启动配置不可用）',
    en: 'Installation is broken (invalid path or spawn)',
  },
  'auth-required': { zh: '需要登录或认证状态未确认', en: 'Login required or auth unconfirmed' },
  'mode-unsupported': {
    zh: '驱动未声明所需的群聊模式',
    en: 'Driver lacks the required group chat mode',
  },
  'cwd-required': {
    zh: '需要非空绝对工作目录',
    en: 'A nonempty absolute working directory is required',
  },
  'native-binary-required': {
    zh: '无人值守仅支持原生二进制安装',
    en: 'Unattended runs support native binary installs only',
  },
  'missing-runtime-evidence': {
    zh: '缺少该安装的实测证据',
    en: 'No probe evidence for this installation',
  },
  'evidence-simulated': {
    zh: '仅有模拟证据，不足以启用',
    en: 'Simulated evidence only; not sufficient here',
  },
  'version-unverified': {
    zh: '版本未通过与允许列表一致的实测验证',
    en: 'Version not verified against the allowlist',
  },
  'policy-unverified': {
    zh: '受限启动策略未经探针确认',
    en: 'Restricted launch policy not confirmed by a probe',
  },
  'read-only-unverified': {
    zh: '只读边界未经真实运行验证',
    en: 'Read-only boundary not proven by a real run',
  },
  'automation-disabled': { zh: '自动化入口已关闭', en: 'Automation entry is disabled' },
}

const WARNING_LABELS_ZH: Record<TaskCapabilityWarning, string> = {
  'status-unconfirmed': '安装状态未确认（首次运行确认）',
  'version-unverified': '版本未经实测验证',
  'evidence-simulated': '仅有模拟证据',
  'uses-jedi-key': '使用 Jedi 内置模型 Key',
}

const EVIDENCE_LEVEL_LABELS_ZH: Record<EvidenceLevel, string> = {
  real: '已实测',
  simulated: '仅模拟',
  static: '待验证',
}

/**
 * Project one verdict into a display row. Single-slot preflights (the
 * automation panel validates only the user's pick against the service
 * binding) call this directly instead of evaluating and labeling all four
 * slots to use one.
 */
export function describeTaskCapability(verdict: TaskCapabilityVerdict): TaskCapabilityDisplayRow {
  const reason = REASON_LABELS[verdict.reason]
  return {
    capability: verdict.capability,
    ok: verdict.ok,
    reason: verdict.reason,
    evidenceLevel: verdict.evidenceLevel,
    warnings: verdict.warnings,
    capabilityLabelZh: CAPABILITY_LABELS[verdict.capability].zh,
    capabilityLabelEn: CAPABILITY_LABELS[verdict.capability].en,
    reasonLabelZh: reason.zh,
    reasonLabelEn: reason.en,
    evidenceLevelLabelZh: EVIDENCE_LEVEL_LABELS_ZH[verdict.evidenceLevel],
    warningLabelsZh: verdict.warnings.map(warning => WARNING_LABELS_ZH[warning]),
  }
}

/** Project a report into display rows (task center / capability matrix). */
export function describeTaskCapabilities(report: TaskCapabilityReport): TaskCapabilityDisplayRow[] {
  return TASK_CAPABILITY_KEYS.map(key => describeTaskCapability(report.verdicts[key]))
}
