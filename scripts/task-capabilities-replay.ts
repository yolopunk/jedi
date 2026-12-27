// P0-01/P0-04 offline replay for the task capability gate
// (src/agent/hub/taskCapabilities.ts). Exercises the positive paths
// (fully verified native Codex binary, explicit-target match, builtin keyring
// engine) and every fail-closed rule: forbidden fallback, unsupported tier,
// broken or relative installation, non-native automation spawns
// (windows-cmd / windows-app / WSL / host mismatch), exe binding drift,
// missing auth, missing/simulated/unknown evidence, strict version allowlist
// (no probedVersion substitution, no absent/empty list), unconfirmed
// restricted policy, missing cwd, disabled automation entry and the
// mandatory read-only proof with no policy bypass. No model calls, no
// processes. Run: node scripts/task-capabilities-replay.ts

import {
  describeTaskCapabilities,
  describeTaskCapability,
  evaluateTaskCapabilities,
  evaluateTaskCapability,
  isAbsoluteTaskCwd,
  TASK_CAPABILITY_KEYS,
} from '../src/agent/hub/taskCapabilities.ts'
import type {
  EngineProbeEvidence,
  ProbeVerification,
  TaskCapabilityKey,
  TaskCapabilityPolicy,
  TaskCapabilityReason,
  TaskCapabilityRequest,
  TaskCapabilityVerdict,
} from '../src/agent/hub/taskCapabilities.ts'
import type {
  AgentInstallation,
  DriverCapabilities,
  EngineDescriptor,
} from '../src/agent/hub/types.ts'

let failures = 0
function check(name: string, cond: boolean, detail = '') {
  if (cond) console.log(`  ok  ${name}`)
  else {
    failures++
    console.error(`FAIL  ${name} ${detail}`)
  }
}

/** Expect every capability to be blocked with one specific reason code. */
function expectAllBlocked(
  name: string,
  report: ReturnType<typeof evaluateTaskCapabilities>,
  reason: TaskCapabilityReason
) {
  for (const key of TASK_CAPABILITY_KEYS) {
    const v = report.verdicts[key]
    check(`${name} → ${key} blocked (${reason})`, !v.ok && v.reason === reason, `got ${v.reason}`)
  }
}

function expectReason(v: TaskCapabilityVerdict, key: TaskCapabilityKey, reason: TaskCapabilityReason) {
  check(`${key} → ${reason}`, v.capability === key && !v.ok && v.reason === reason, `got ${v.reason}`)
}

const CODEX_EXE = String.raw`C:\Tools\codex\codex.exe`

const codexCapabilities: DriverCapabilities = {
  steering: false,
  compaction: true,
  images: false,
  resume: true,
  models: true,
  approval: 'native',
  usesJediKey: false,
  groupChatModes: ['discussion'],
}

const builtinCapabilities: DriverCapabilities = {
  steering: false,
  compaction: true,
  images: true,
  resume: true,
  models: false,
  approval: 'builtin',
  usesJediKey: true,
}

const codexPolicy: TaskCapabilityPolicy = { verifiedVersions: ['0.166.0', '0.171.0'] }

function codexEngine(overrides: Partial<EngineDescriptor> = {}): EngineDescriptor {
  return {
    id: 'codex@windows',
    agentId: 'codex',
    name: 'Codex',
    location: '本机',
    host: 'windows',
    tier: 'A',
    installation: {
      agentId: 'codex',
      host: 'windows',
      exe: CODEX_EXE,
      version: '0.171.0',
      status: 'ready',
      spawn: { kind: 'windows-exe', exe: CODEX_EXE },
    },
    ...overrides,
  }
}

/** Patch only the installation of the default engine (common scenario shape). */
function installationPatch(patch: Partial<AgentInstallation>): { engine: EngineDescriptor } {
  return { engine: codexEngine({ installation: { ...codexEngine().installation!, ...patch } }) }
}

function builtinEngine(): EngineDescriptor {
  return {
    id: 'builtin',
    agentId: 'builtin',
    name: 'Jedi 内置',
    location: '',
    host: 'builtin',
    tier: 'builtin',
  }
}

function verifiedEvidence(overrides: Partial<EngineProbeEvidence> = {}): EngineProbeEvidence {
  return {
    engineId: 'codex@windows',
    agentId: 'codex',
    host: 'windows',
    exe: CODEX_EXE,
    verification: 'verified',
    probedVersion: '0.171.0',
    auth: 'authenticated',
    restrictedGroupPolicyVerified: true,
    readOnlyRunVerified: true,
    probedAt: '2026-12-24T09:00:00+08:00',
    ...overrides,
  }
}

function request(overrides: Partial<TaskCapabilityRequest> = {}): TaskCapabilityRequest {
  return {
    engine: codexEngine(),
    capabilities: codexCapabilities,
    evidence: verifiedEvidence(),
    policy: codexPolicy,
    requestedEngineId: 'codex@windows',
    cwd: String.raw`E:\workspace\sandbox`,
    ...overrides,
  }
}

// ---------- Scenario 1: fully verified native Codex — all four slots open ----------
{
  const report = evaluateTaskCapabilities(request())
  check('S1 all capabilities allowed', TASK_CAPABILITY_KEYS.every(k => report.verdicts[k].ok))
  check('S1 engine id echoed', report.engineId === 'codex@windows')
  check('S1 automation evidence level real', report.verdicts.automation.evidenceLevel === 'real')
  check('S1 direct has no warnings', report.verdicts.direct.warnings.length === 0)
  check('S1 group evidence level real', report.verdicts.groupDiscussion.evidenceLevel === 'real')
}

// ---------- Scenario 2: explicit target — different engine is a forbidden fallback ----------
{
  const report = evaluateTaskCapabilities(
    request({
      engine: builtinEngine(),
      capabilities: builtinCapabilities,
      evidence: null,
      cwd: undefined,
    })
  )
  expectAllBlocked('S2 evaluating builtin while codex requested', report, 'fallback-forbidden')
  // Same engine id as requestedEngineId: no false fallback block.
  const matched = evaluateTaskCapabilities(request({ requestedEngineId: 'codex@windows' }))
  check('S2 matching explicit target passes', TASK_CAPABILITY_KEYS.every(k => matched.verdicts[k].ok))
  // No explicit target at all: engine evaluated on its own merits.
  const untargeted = evaluateTaskCapabilities(request({ requestedEngineId: undefined }))
  check('S2 untargeted evaluation passes', TASK_CAPABILITY_KEYS.every(k => untargeted.verdicts[k].ok))
}

// ---------- Scenario 3: builtin keyring engine — key warning, no group modes ----------
{
  const report = evaluateTaskCapabilities(
    request({
      engine: builtinEngine(),
      capabilities: builtinCapabilities,
      evidence: {
        engineId: 'builtin',
        agentId: 'builtin',
        host: 'builtin',
        verification: 'verified',
        probedVersion: '0.10.9',
        auth: 'authenticated',
        restrictedGroupPolicyVerified: true,
        readOnlyRunVerified: true,
      },
      policy: {},
      requestedEngineId: 'builtin',
      cwd: String.raw`E:\workspace\sandbox`,
    })
  )
  check('S3 builtin direct allowed', report.verdicts.direct.ok)
  check('S3 builtin carries uses-jedi-key warning', report.verdicts.direct.warnings.includes('uses-jedi-key'))
  expectReason(report.verdicts.groupDiscussion, 'groupDiscussion', 'mode-unsupported')
  check('S3 builtin background allowed', report.verdicts.background.ok)
  check('S3 builtin automation allowed with verified evidence', report.verdicts.automation.ok)
}

// ---------- Scenario 4: login invalid — everything fails explicitly, no substitute ----------
{
  const report = evaluateTaskCapabilities(request(installationPatch({ status: 'needs_auth' })))
  expectAllBlocked('S4 needs_auth blocks all', report, 'auth-required')
  const probeUnauth = evaluateTaskCapabilities(
    request({ evidence: verifiedEvidence({ auth: 'unauthenticated' }) })
  )
  expectAllBlocked('S4 unauthenticated probe blocks all', probeUnauth, 'auth-required')
}

// ---------- Scenario 5: unknown status without evidence — attended only ----------
{
  const report = evaluateTaskCapabilities(
    request({
      ...installationPatch({ status: 'unknown', version: null }),
      evidence: null,
    })
  )
  const direct = report.verdicts.direct
  check('S5 direct allowed with unknown status', direct.ok)
  check(
    'S5 direct warns status-unconfirmed + version-unverified',
    direct.warnings.includes('status-unconfirmed') && direct.warnings.includes('version-unverified')
  )
  expectReason(report.verdicts.groupDiscussion, 'groupDiscussion', 'missing-runtime-evidence')
  expectReason(report.verdicts.background, 'background', 'missing-runtime-evidence')
  expectReason(report.verdicts.automation, 'automation', 'missing-runtime-evidence')
}

// ---------- Scenario 6: simulated-only evidence — attended/background yes, policy/automation no ----------
{
  const report = evaluateTaskCapabilities(
    request({
      evidence: verifiedEvidence({
        verification: 'simulated',
        restrictedGroupPolicyVerified: false,
        readOnlyRunVerified: false,
      }),
    })
  )
  const direct = report.verdicts.direct
  check('S6 direct allowed on simulated evidence', direct.ok && direct.evidenceLevel === 'simulated')
  check('S6 direct warns evidence-simulated', direct.warnings.includes('evidence-simulated'))
  const background = report.verdicts.background
  check(
    'S6 background allowed but flagged simulated',
    background.ok && background.evidenceLevel === 'simulated' && background.warnings.includes('evidence-simulated')
  )
  expectReason(report.verdicts.groupDiscussion, 'groupDiscussion', 'evidence-simulated')
  expectReason(report.verdicts.automation, 'automation', 'evidence-simulated')
}

// ---------- Scenario 7: version drift — direct still works, restricted modes block ----------
{
  const report = evaluateTaskCapabilities(request(installationPatch({ version: '0.180.0' })))
  const direct = report.verdicts.direct
  check('S7 direct allowed with version warning', direct.ok && direct.warnings.includes('version-unverified'))
  expectReason(report.verdicts.groupDiscussion, 'groupDiscussion', 'version-unverified')
  expectReason(report.verdicts.automation, 'automation', 'version-unverified')
  // Evidence probed a different version than installed: same verdict.
  const stale = evaluateTaskCapabilities(
    request({ evidence: verifiedEvidence({ probedVersion: '0.166.0' }) })
  )
  expectReason(stale.verdicts.automation, 'automation', 'version-unverified')
  // Unknown installed version without pin list and without probe version.
  const unversioned = evaluateTaskCapabilities(
    request({
      ...installationPatch({ version: null }),
      policy: {},
      evidence: verifiedEvidence({ probedVersion: null }),
    })
  )
  expectReason(unversioned.verdicts.automation, 'automation', 'version-unverified')
}

// ---------- Scenario 8: restricted policy not confirmed by the probe ----------
{
  const report = evaluateTaskCapabilities(
    request({ evidence: verifiedEvidence({ restrictedGroupPolicyVerified: false }) })
  )
  expectReason(report.verdicts.groupDiscussion, 'groupDiscussion', 'policy-unverified')
  expectReason(report.verdicts.automation, 'automation', 'policy-unverified')
  check('S8 direct/background unaffected', report.verdicts.direct.ok && report.verdicts.background.ok)
  const missing = evaluateTaskCapabilities(
    request({ evidence: verifiedEvidence({ restrictedGroupPolicyVerified: undefined }) })
  )
  expectReason(missing.verdicts.automation, 'automation', 'policy-unverified')
}

// ---------- Scenario 9: cwd shape — group/automation require an absolute directory ----------
{
  for (const cwd of [undefined, '', 'workspace/sandbox', 'C:relative\\path']) {
    const report = evaluateTaskCapabilities(request({ cwd }))
    expectReason(report.verdicts.groupDiscussion, 'groupDiscussion', 'cwd-required')
    expectReason(report.verdicts.automation, 'automation', 'cwd-required')
    check(`S9 direct/background unaffected by cwd ${JSON.stringify(cwd)}`, report.verdicts.direct.ok)
  }
  check('S9 UNC path accepted', isAbsoluteTaskCwd(String.raw`\\server\share\repo`))
  check('S9 WSL path accepted', isAbsoluteTaskCwd('/mnt/e/workspace/sandbox'))
  check('S9 control characters rejected', !isAbsoluteTaskCwd('E:\repo\nul'))
}

// ---------- Scenario 10: automation entry switched off (P0-04) ----------
{
  const report = evaluateTaskCapabilities(
    request({ policy: { ...codexPolicy, automationEnabled: false } })
  )
  expectReason(report.verdicts.automation, 'automation', 'automation-disabled')
  check('S10 other slots unaffected', report.verdicts.direct.ok && report.verdicts.groupDiscussion.ok)
}

// ---------- Scenario 11: read-only boundary unproven — mandatory, no policy bypass ----------
{
  const report = evaluateTaskCapabilities(
    request({ evidence: verifiedEvidence({ readOnlyRunVerified: false }) })
  )
  expectReason(report.verdicts.automation, 'automation', 'read-only-unverified')
  // The former automationReadOnlyRequired:false escape hatch is gone; an
  // unknown extra policy field must not bypass the gate either.
  const bypass = evaluateTaskCapabilities(
    request({
      evidence: verifiedEvidence({ readOnlyRunVerified: false }),
      policy: { ...codexPolicy, automationReadOnlyRequired: false } as unknown as TaskCapabilityPolicy,
    })
  )
  expectReason(bypass.verdicts.automation, 'automation', 'read-only-unverified')
  // Only a proven read-only run opens the slot.
  const proven = evaluateTaskCapabilities(request())
  check('S11 proven read-only run opens automation', proven.verdicts.automation.ok)
}

// ---------- Scenario 12: unsupported/broken installations ----------
{
  const tierB = evaluateTaskCapabilities(
    request({ engine: codexEngine({ tier: 'B', installation: undefined }) })
  )
  expectAllBlocked('S12 tier B blocks all', tierB, 'engine-unsupported')
  const noInstall = evaluateTaskCapabilities(
    request({ engine: codexEngine({ installation: undefined }) })
  )
  expectAllBlocked('S12 missing installation blocks all', noInstall, 'engine-unsupported')
  const invalid = evaluateTaskCapabilities(request(installationPatch({ status: 'invalid_path' })))
  expectAllBlocked('S12 invalid_path blocks all', invalid, 'invalid-installation')
  const probeUnsupported = evaluateTaskCapabilities(
    request({ evidence: verifiedEvidence({ verification: 'unsupported' }) })
  )
  expectAllBlocked('S12 probe concluded unsupported', probeUnsupported, 'engine-unsupported')
  const pending = evaluateTaskCapabilities(
    request({ evidence: verifiedEvidence({ verification: 'pending' }) })
  )
  expectReason(pending.verdicts.automation, 'automation', 'missing-runtime-evidence')
  expectReason(pending.verdicts.background, 'background', 'missing-runtime-evidence')
}

// ---------- Scenario 13: evidence for another engine/host does not count ----------
{
  const report = evaluateTaskCapabilities(
    request({
      evidence: verifiedEvidence({ engineId: 'codex@wsl:ArchLinux', host: 'wsl:ArchLinux' }),
    })
  )
  expectReason(report.verdicts.groupDiscussion, 'groupDiscussion', 'missing-runtime-evidence')
  expectReason(report.verdicts.automation, 'automation', 'missing-runtime-evidence')
  check('S13 direct unaffected by foreign evidence', report.verdicts.direct.ok)
}

// ---------- Scenario 14: probe auth unknown — attended ok, unattended blocked ----------
{
  const report = evaluateTaskCapabilities(
    request({ evidence: verifiedEvidence({ auth: 'unknown' }) })
  )
  check('S14 direct allowed with unknown probe auth', report.verdicts.direct.ok)
  expectReason(report.verdicts.automation, 'automation', 'auth-required')
}

// ---------- Scenario 15: single-slot preflight matches the full report ----------
{
  const req = request({ evidence: verifiedEvidence({ verification: 'simulated' }) })
  const full = evaluateTaskCapabilities(req)
  for (const key of TASK_CAPABILITY_KEYS) {
    const single = evaluateTaskCapability(req, key)
    check(`S15 ${key} matches full report`, JSON.stringify(single) === JSON.stringify(full.verdicts[key]))
  }
}

// ---------- Scenario 16: automation launches the native binary only ----------
{
  // npm .cmd shim downgraded to a shell launch: refused even with verified evidence.
  const shim = evaluateTaskCapabilities(
    request(installationPatch({ spawn: { kind: 'windows-cmd', exe: CODEX_EXE } }))
  )
  expectReason(shim.verdicts.automation, 'automation', 'native-binary-required')
  check('S16 cmd shim keeps attended slots open', shim.verdicts.direct.ok && shim.verdicts.groupDiscussion.ok)
  const appAlias = evaluateTaskCapabilities(
    request(installationPatch({ spawn: { kind: 'windows-app', exe: CODEX_EXE } }))
  )
  expectReason(appAlias.verdicts.automation, 'automation', 'native-binary-required')
  const wslSpawn = evaluateTaskCapabilities(
    request(installationPatch({ spawn: { kind: 'wsl', distro: 'ArchLinux', exe: CODEX_EXE } }))
  )
  expectReason(wslSpawn.verdicts.automation, 'automation', 'native-binary-required')
  // WSL host with a posix spawn: attended slots fine, automation refused.
  const wslHost = evaluateTaskCapabilities(
    request({
      engine: codexEngine({
        host: 'wsl:ArchLinux',
        location: 'WSL:ArchLinux',
        installation: {
          agentId: 'codex',
          host: 'wsl:ArchLinux',
          exe: '/usr/local/bin/codex',
          version: '0.171.0',
          status: 'ready',
          spawn: { kind: 'unix', exe: '/usr/local/bin/codex' },
        },
      }),
      evidence: verifiedEvidence({ host: 'wsl:ArchLinux', exe: '/usr/local/bin/codex' }),
    })
  )
  expectReason(wslHost.verdicts.automation, 'automation', 'native-binary-required')
  check('S16 WSL direct chat unaffected', wslHost.verdicts.direct.ok)
  // Host/kind mismatch cannot pass by dressing up the spawn.
  const mismatch = evaluateTaskCapabilities(
    request({
      engine: codexEngine({
        host: 'linux',
        installation: {
          agentId: 'codex',
          host: 'linux',
          exe: '/opt/codex/codex',
          version: '0.171.0',
          status: 'ready',
          spawn: { kind: 'windows-exe', exe: '/opt/codex/codex' },
        },
      }),
      evidence: verifiedEvidence({ host: 'linux', exe: '/opt/codex/codex' }),
    })
  )
  expectReason(mismatch.verdicts.automation, 'automation', 'native-binary-required')
}

// ---------- Scenario 17: automation version gate is exact and allowlist-bound ----------
{
  // Missing installed version is never replaced by probedVersion.
  const uninstalled = evaluateTaskCapabilities(
    request({ ...installationPatch({ version: null }), policy: { verifiedVersions: ['0.171.0'] } })
  )
  expectReason(uninstalled.verdicts.automation, 'automation', 'version-unverified')
  // A probe that captured no version provides no provenance either.
  const unprobed = evaluateTaskCapabilities(
    request({ evidence: verifiedEvidence({ probedVersion: null }) })
  )
  expectReason(unprobed.verdicts.automation, 'automation', 'version-unverified')
  // An absent allowlist is not an explicit allowlist; group still works on
  // probe provenance, automation does not.
  const noList = evaluateTaskCapabilities(request({ policy: {} }))
  expectReason(noList.verdicts.automation, 'automation', 'version-unverified')
  check('S17 group relies on provenance without a list', noList.verdicts.groupDiscussion.ok)
  const emptyList = evaluateTaskCapabilities(request({ policy: { verifiedVersions: [] } }))
  expectReason(emptyList.verdicts.automation, 'automation', 'version-unverified')
  // Runtime junk in the list fails closed.
  const junkList = evaluateTaskCapabilities(
    request({ policy: { verifiedVersions: '0.171.0' } as unknown as TaskCapabilityPolicy })
  )
  expectReason(junkList.verdicts.automation, 'automation', 'version-unverified')
}

// ---------- Scenario 18: evidence binds to this exe; the exe must be absolute ----------
{
  // Evidence about a different install on the same host does not count.
  const foreignExe = evaluateTaskCapabilities(
    request({ evidence: verifiedEvidence({ exe: String.raw`C:\Other\codex\codex.exe` }) })
  )
  expectReason(foreignExe.verdicts.automation, 'automation', 'missing-runtime-evidence')
  expectReason(foreignExe.verdicts.groupDiscussion, 'groupDiscussion', 'missing-runtime-evidence')
  check('S18 direct unaffected by foreign exe evidence', foreignExe.verdicts.direct.ok)
  // Legacy evidence without an exe binding cannot automate either.
  const unbound = evaluateTaskCapabilities(
    request({ evidence: verifiedEvidence({ exe: undefined }) })
  )
  expectReason(unbound.verdicts.automation, 'automation', 'missing-runtime-evidence')
  // Detection and spawn must name the same file.
  const spawnDrift = evaluateTaskCapabilities(
    request(installationPatch({ spawn: { kind: 'windows-exe', exe: String.raw`C:\Other\codex\codex.exe` } }))
  )
  expectReason(spawnDrift.verdicts.automation, 'automation', 'invalid-installation')
  check('S18 direct unaffected by spawn drift', spawnDrift.verdicts.direct.ok)
  // Relative install paths refuse automation.
  const relativeExe = String.raw`Tools\codex\codex.exe`
  const relative = evaluateTaskCapabilities(
    request({
      ...installationPatch({ exe: relativeExe, spawn: { kind: 'windows-exe', exe: relativeExe } }),
      evidence: verifiedEvidence({ exe: relativeExe }),
    })
  )
  expectReason(relative.verdicts.automation, 'automation', 'invalid-installation')
  check('S18 direct unaffected by relative exe', relative.verdicts.direct.ok)
}

// ---------- Scenario 19: unknown runtime values fail closed ----------
{
  const fakeVerified = evaluateTaskCapabilities(
    request({
      evidence: verifiedEvidence({ verification: 'verified-by-vendor' as unknown as ProbeVerification }),
    })
  )
  expectReason(fakeVerified.verdicts.automation, 'automation', 'missing-runtime-evidence')
  expectReason(fakeVerified.verdicts.groupDiscussion, 'groupDiscussion', 'missing-runtime-evidence')
  check('S19 direct unaffected by unknown verification', fakeVerified.verdicts.direct.ok)
  const oddAuth = evaluateTaskCapabilities(
    request({ evidence: verifiedEvidence({ auth: 'sso' as unknown as EngineProbeEvidence['auth'] }) })
  )
  expectReason(oddAuth.verdicts.automation, 'automation', 'auth-required')
  check('S19 direct unaffected by unknown auth', oddAuth.verdicts.direct.ok)
  // Truthy but not `true` never confirms a policy flag.
  const truthyPolicy = evaluateTaskCapabilities(
    request({
      evidence: verifiedEvidence({ restrictedGroupPolicyVerified: 'yes' as unknown as boolean }),
    })
  )
  expectReason(truthyPolicy.verdicts.automation, 'automation', 'policy-unverified')
  expectReason(truthyPolicy.verdicts.groupDiscussion, 'groupDiscussion', 'policy-unverified')
  const truthyReadOnly = evaluateTaskCapabilities(
    request({ evidence: verifiedEvidence({ readOnlyRunVerified: 1 as unknown as boolean }) })
  )
  expectReason(truthyReadOnly.verdicts.automation, 'automation', 'read-only-unverified')
}

// ---------- Scenario 20: display projection for the task center ----------
{
  const s20 = evaluateTaskCapabilities(request())
  const rows = describeTaskCapabilities(s20)
  check(
    'S20 single-row projection matches describeTaskCapabilities',
    rows.every(
      row => JSON.stringify(describeTaskCapability(s20.verdicts[row.capability])) === JSON.stringify(row)
    )
  )
  check(
    'S20 one labeled row per capability, in order',
    rows.length === TASK_CAPABILITY_KEYS.length &&
      rows.every((row, i) => row.capability === TASK_CAPABILITY_KEYS[i])
  )
  check(
    'S20 open rows carry labels and evidence level',
    rows.every(
      row =>
        row.ok &&
        row.reason === 'ok' &&
        !!row.capabilityLabelZh &&
        !!row.capabilityLabelEn &&
        !!row.reasonLabelZh &&
        !!row.reasonLabelEn &&
        !!row.evidenceLevelLabelZh
    )
  )
  const blocked = describeTaskCapabilities(evaluateTaskCapabilities(request({ cwd: 'relative/path' })))
  const automationRow = blocked.find(row => row.capability === 'automation')!
  check(
    'S20 blocked row explains the reason',
    !automationRow.ok && automationRow.reason === 'cwd-required' && automationRow.reasonLabelZh.length > 0
  )
  // Clear call example: what the task center renders per capability.
  console.log('\n  展示示例 describeTaskCapabilities(evaluateTaskCapabilities(request)):')
  for (const row of blocked) {
    const state = row.ok ? '可用' : row.reasonLabelZh
    const warnings = row.warningLabelsZh.length > 0 ? ` · 提示: ${row.warningLabelsZh.join('、')}` : ''
    console.log(`    ${row.capabilityLabelZh}（${row.capability}）: ${state} · 证据: ${row.evidenceLevelLabelZh}${warnings}`)
  }
}

console.log(failures === 0 ? '\nALL REPLAY CHECKS PASSED' : `\n${failures} CHECKS FAILED`)
if (failures > 0) {
  throw new Error(`${failures} replay checks failed`)
}
