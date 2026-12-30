// Offline replay for the Hosts conflict analyzer (useHostsConflict.ts).
//
// All scenarios are deterministic and fully offline: no system hosts file, no
// Tauri runtime, no network. The persist callback is injected, so "writing the
// system hosts" is just a spy / rejected promise inside this process.
//
// Covered contracts:
// - enabled-only, deterministic conflict analysis (order = scan order)
// - case-insensitive domain matching, same-IP duplicates are not conflicts
// - proposal targets only the second side; apply disables exactly that entry
// - pure apply (input untouched, null on missing/already-disabled targets)
// - remote-subscription sides are flagged and may only ever be disabled
// - hook flow: optimistic swap, single persist call, rollback on failure,
//   busy guard, proposal navigation and reset semantics

const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const vm = require('node:vm')
const ts = require('typescript')
const { ref } = require('vue')

function loadModule(relFile) {
  const file = path.join(__dirname, '..', relFile)
  const exports = {}
  vm.compileFunction(
    ts.transpileModule(fs.readFileSync(file, 'utf8'), {
      compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
    }).outputText,
    ['exports', 'require', 'console']
  )
  (exports, require, console)
  return exports
}

const entry = (ip, domain, disabled = false) => ({ ip, domain, disabled })
const group = (name, hosts) => ({ name, hosts })

function baseGroups() {
  return [
    group('本地开发', [entry('127.0.0.1', 'api.jedi.test'), entry('127.0.0.1', 'admin.jedi.test')]),
    group('集成测试', [entry('192.0.2.16', 'api.jedi.test')]),
    group('团队订阅', [entry('192.0.2.20', 'docs.jedi.test'), entry('192.0.2.8', 'static.jedi.test', true)]),
  ]
}

function runPureCases() {
  const {
    analyzeHostsConflicts,
    collectEnabledMappings,
    disableConflictTarget,
    formatConflictTarget,
    hasEnabledEntries,
    normalizeHostsDomain,
    resolveConflictTarget,
  } = loadModule('src/composables/useHostsConflict.ts')

  // clean: no shared domains, disabled entries never counted
  const distinct = baseGroups()
  distinct[1].hosts[0].domain = 'other.jedi.test'
  const clean = analyzeHostsConflicts(distinct)
  assert.deepEqual(clean, [], 'distinct domains must produce no conflict')
  const mappings = collectEnabledMappings(baseGroups(), ['团队订阅'])
  assert.equal(mappings.length, 4, 'only enabled entries participate')
  assert.equal(mappings.filter(m => m.remote).length, 1, 'remote flag follows the subscription group')
  assert.equal(mappings.some(m => m.domain === 'static.jedi.test'), false, 'disabled entries are excluded')

  // classic: same domain, different IPs, both enabled → exactly one conflict
  const conflicts = analyzeHostsConflicts(baseGroups())
  assert.equal(conflicts.length, 1)
  const [conflict] = conflicts
  assert.equal(conflict.domain, 'api.jedi.test')
  assert.deepEqual(
    conflict.sides.map(side => side.group),
    ['本地开发', '集成测试'],
    'sides keep scan order (group order → entry order)'
  )
  assert.deepEqual(
    conflict.sides.map(side => side.ip),
    ['127.0.0.1', '192.0.2.16'],
    'conflict carries both IP claims'
  )
  assert.equal(conflict.sides[0].remote, false)
  assert.equal(conflict.sides[1].remote, false)

  // proposal target = second side only, rendered as "group · ip"
  const target = resolveConflictTarget(conflict)
  assert.deepEqual(target, { group: '集成测试', domain: 'api.jedi.test', ip: '192.0.2.16' })
  assert.equal(formatConflictTarget(target), '集成测试 · 192.0.2.16')

  // disabled second side removes the conflict entirely
  const withDisabled = baseGroups()
  withDisabled[1].hosts[0].disabled = true
  assert.deepEqual(analyzeHostsConflicts(withDisabled), [], 'disabled entries cannot conflict')

  // same domain + same IP duplicated across groups is not a conflict
  const sameIp = [
    group('本地开发', [entry('127.0.0.1', 'api.jedi.test')]),
    group('集成测试', [entry('127.0.0.1', 'api.jedi.test')]),
  ]
  assert.deepEqual(analyzeHostsConflicts(sameIp), [], 'identical IP duplicates are harmless')

  // domains compare case-insensitively; display keeps the first-seen spelling
  const cased = [
    group('本地开发', [entry('127.0.0.1', 'API.Jedi.test')]),
    group('集成测试', [entry('192.0.2.16', 'api.jedi.test')]),
  ]
  const caseConflict = analyzeHostsConflicts(cased)
  assert.equal(caseConflict.length, 1)
  assert.equal(caseConflict[0].domain, 'API.Jedi.test', 'first-seen spelling wins')
  const mixed = disableConflictTarget(cased, resolveConflictTarget(caseConflict[0]))
  assert.equal(mixed[1].hosts[0].disabled, true)
  assert.equal(mixed[1].hosts[0].domain, 'api.jedi.test')
  const repeated = [cased[0], group('mirror', [entry('127.0.0.1', 'api.jedi.test')]), cased[1]]
  const different = resolveConflictTarget(analyzeHostsConflicts(repeated)[0])
  assert.equal(different.group, '集成测试')
  assert.deepEqual(disableConflictTarget(repeated, different).map(g => g.hosts[0].disabled), [
    false, false, true,
  ])
  assert.equal(normalizeHostsDomain('  API.Jedi.test '), 'api.jedi.test')

  // multiple conflicts keep first-occurrence order
  const multi = [
    group('a', [entry('10.0.0.1', 'zeta.test'), entry('10.0.0.2', 'alpha.test')]),
    group('b', [entry('10.0.0.9', 'zeta.test'), entry('10.0.0.3', 'alpha.test')]),
  ]
  const multiConflicts = analyzeHostsConflicts(multi)
  assert.deepEqual(
    multiConflicts.map(c => c.domain),
    ['zeta.test', 'alpha.test'],
    'conflicts are ordered by first occurrence'
  )
  assert.equal(resolveConflictTarget(multiConflicts[1]).group, 'b')

  // remote-subscription side is flagged when it takes part in a conflict
  const remoteSideConflicts = analyzeHostsConflicts(baseGroups(), ['集成测试'])
  assert.equal(remoteSideConflicts.length, 1)
  assert.equal(remoteSideConflicts[0].sides[0].remote, false)
  assert.equal(remoteSideConflicts[0].sides[1].remote, true, 'subscription group is flagged remote')
  const plainConflicts = analyzeHostsConflicts(baseGroups(), ['团队订阅'])
  assert.equal(plainConflicts.length, 1)
  assert.equal(plainConflicts[0].sides[0].remote, false)
  assert.equal(plainConflicts[0].sides[1].remote, false)

  // apply: pure, disables exactly the target entry
  const snapshot = baseGroups()
  const before = JSON.stringify(snapshot)
  const next = disableConflictTarget(snapshot, target)
  assert.ok(next, 'apply succeeds for a live target')
  assert.equal(JSON.stringify(snapshot), before, 'input groups stay untouched')
  const targetGroup = next.find(g => g.name === '集成测试')
  assert.equal(targetGroup.hosts[0].disabled, true, 'target entry is disabled')
  assert.equal(targetGroup.hosts.length, 1, 'no entry was added or removed')
  const keepGroup = next.find(g => g.name === '本地开发')
  assert.equal(keepGroup.hosts.every(h => !h.disabled), true, 'kept side stays enabled')
  assert.deepEqual(next.find(g => g.name === '团队订阅'), snapshot.find(g => g.name === '团队订阅'))
  assert.equal(hasEnabledEntries(next), true, 'other groups keep entries enabled')
  assert.deepEqual(analyzeHostsConflicts(next), [], 'disabling the target resolves the conflict')

  // remote target: disable is allowed (enabled state stays local), content untouched
  const remoteTarget = { group: '团队订阅', domain: 'docs.jedi.test', ip: '192.0.2.20' }
  const remoteNext = disableConflictTarget(snapshot, remoteTarget)
  assert.ok(remoteNext)
  const remoteGroup = remoteNext.find(g => g.name === '团队订阅')
  assert.equal(remoteGroup.hosts[0].disabled, true)
  assert.equal(remoteGroup.hosts[0].ip, '192.0.2.20', 'remote content is read-only, only disabled flips')

  // guards: unknown group / unknown entry / already disabled → null, no partial writes
  assert.equal(disableConflictTarget(snapshot, { group: 'ghost', domain: 'x', ip: '0.0.0.0' }), null)
  assert.equal(
    disableConflictTarget(snapshot, { group: '本地开发', domain: 'missing.test', ip: '127.0.0.1' }),
    null
  )
  const alreadyOff = baseGroups()
  alreadyOff[1].hosts[0].disabled = true
  assert.equal(
    disableConflictTarget(alreadyOff, { group: '集成测试', domain: 'api.jedi.test', ip: '192.0.2.16' }),
    null,
    'already-disabled targets are rejected'
  )

  // global switch helper
  assert.equal(hasEnabledEntries(snapshot), true)
  const allOff = baseGroups().map(g => ({
    name: g.name,
    hosts: g.hosts.map(h => ({ ...h, disabled: true })),
  }))
  assert.equal(hasEnabledEntries(allOff), false, 'all-disabled config turns the global switch off')

  console.log('PASS hosts conflict pure cases')
}

async function runHookCases() {
  const { disableConflictTarget, resolveConflictTarget, useHostsConflict } = loadModule(
    'src/composables/useHostsConflict.ts'
  )

  // success path: optimistic swap → single persist → proposal closed
  const groups = ref(baseGroups())
  const remoteGroupNames = ref([])
  const persisted = []
  let persistCalls = 0
  const ctl = useHostsConflict({
    groups,
    remoteGroupNames,
    persist: async next => {
      persistCalls += 1
      persisted.push(next)
    },
  })

  assert.equal(ctl.conflicts.value.length, 1, 'analysis is reactive over groups')
  assert.deepEqual(ctl.scanSummary.value, { groups: 3, entries: 4 })

  ctl.openPanel()
  assert.equal(ctl.panelOpen.value, true)
  assert.equal(ctl.proposalVisible.value, false)
  ctl.showProposal()
  assert.equal(ctl.proposalVisible.value, true)

  const target = resolveConflictTarget(ctl.activeConflict.value)
  const result = await ctl.applyResolution()
  assert.deepEqual(result, { ok: true })
  assert.equal(persistCalls, 1, 'exactly one system-hosts write per confirmation')
  assert.equal(persisted[0], groups.value, 'persist receives the swapped groups array')
  assert.equal(
    groups.value.find(g => g.name === '集成测试').hosts[0].disabled,
    true,
    'only the target entry got disabled'
  )
  assert.equal(ctl.conflicts.value.length, 0, 'conflict disappears after resolution')
  assert.equal(ctl.proposalVisible.value, false)
  assert.equal(ctl.activeConflict.value, null, 'active conflict clears with the list')
  assert.equal(ctl.panelOpen.value, true, 'panel stays open to show the clean state')

  // rollback: persist failure restores the pre-apply snapshot, nothing else moves
  const rollbackGroups = ref(baseGroups())
  const rollbackRemote = ref([])
  const before = JSON.stringify(rollbackGroups.value)
  const boom = new Error('hosts file is read-only')
  const rollbackCtl = useHostsConflict({
    groups: rollbackGroups,
    remoteGroupNames: rollbackRemote,
    persist: async () => {
      throw boom
    },
  })
  rollbackCtl.openPanel()
  rollbackCtl.showProposal()
  const failed = await rollbackCtl.applyResolution()
  assert.equal(failed.ok, false)
  assert.equal(failed.reason, 'persist-failed')
  assert.equal(failed.error, boom, 'the persist error is surfaced to the caller')
  assert.equal(JSON.stringify(rollbackGroups.value), before, 'snapshot fully restored on failure')
  assert.equal(
    rollbackGroups.value.find(g => g.name === '集成测试').hosts[0].disabled,
    false,
    'target entry is enabled again after rollback'
  )
  assert.equal(rollbackCtl.conflicts.value.length, 1, 'conflict is back after rollback')
  assert.equal(rollbackCtl.proposalVisible.value, true, 'proposal stays visible for a retry')

  // busy guard: a second confirm while the first persist is pending is rejected
  let releasePersist
  const busyGroups = ref(baseGroups())
  const busyCtl = useHostsConflict({
    groups: busyGroups,
    remoteGroupNames: ref([]),
    persist: async () => {
      await new Promise(resolve => {
        releasePersist = resolve
      })
    },
  })
  busyCtl.openPanel()
  busyCtl.showProposal()
  const pending = busyCtl.applyResolution()
  const busy = await busyCtl.applyResolution()
  assert.equal(busy.ok, false)
  assert.equal(busy.reason, 'busy')
  releasePersist()
  const settled = await pending
  assert.deepEqual(settled, { ok: true })
  assert.equal(busyGroups.value.find(g => g.name === '集成测试').hosts[0].disabled, true)

  // no-conflict guard
  const calmCtl = useHostsConflict({ groups: ref(baseGroups().slice(0, 1)), persist: async () => {} })
  calmCtl.openPanel()
  const calm = await calmCtl.applyResolution()
  assert.equal(calm.ok, false)
  assert.equal(calm.reason, 'no-conflict')

  // navigation: clamp + proposal reset, groups swap re-anchors the active index
  const navGroups = ref([
    group('a', [entry('10.0.0.1', 'alpha.test'), entry('10.0.0.1', 'zeta.test')]),
    group('b', [entry('10.0.0.2', 'alpha.test'), entry('10.0.0.2', 'zeta.test')]),
  ])
  const navCtl = useHostsConflict({ groups: navGroups, persist: async () => {} })
  navCtl.openPanel()
  assert.equal(navCtl.conflicts.value.length, 2)
  navCtl.goToConflict(1)
  assert.equal(navCtl.activeIndex.value, 1)
  navCtl.showProposal()
  navCtl.goToConflict(0)
  assert.equal(navCtl.proposalVisible.value, false, 'navigation closes the open proposal')
  navCtl.goToConflict(42)
  assert.equal(navCtl.activeIndex.value, 0, 'out-of-range navigation is ignored')
  navCtl.closePanel()
  assert.equal(navCtl.panelOpen.value, false)
  navCtl.openPanel()
  assert.equal(navCtl.activeIndex.value, 0, 'reopen re-anchors to the first conflict')

  // resolve the second conflict from the nav state: target comes from its own sides
  navCtl.goToConflict(1)
  navCtl.showProposal()
  const navTarget = resolveConflictTarget(navCtl.activeConflict.value)
  assert.deepEqual(navTarget, { group: 'b', domain: 'zeta.test', ip: '10.0.0.2' })
  const navNext = disableConflictTarget(navGroups.value, navTarget)
  assert.equal(navNext.find(g => g.name === 'b').hosts[1].disabled, true)
  assert.equal(navNext.find(g => g.name === 'b').hosts[0].disabled, false)
  assert.equal((await navCtl.applyResolution()).ok, true)
  assert.equal(navCtl.activeIndex.value, 0)
  assert.equal(navCtl.activeConflict.value.domain, 'alpha.test')

  let saves = 0
  const changed = useHostsConflict({ groups: navGroups, persist: async () => { saves++ } })
  changed.openPanel()
  changed.showProposal()
  navGroups.value[1].hosts[0].ip = '10.0.0.9'
  const stale = await changed.applyResolution()
  assert.equal(saves, 0, 'a refreshed mapping must not inherit the previous confirmation')
  assert.equal(stale.ok, false)
  assert.equal(changed.proposalVisible.value, false)
  changed.showProposal()
  changed.cancelProposal()
  assert.equal((await changed.applyResolution()).ok, false)
  assert.equal(saves, 0)
  changed.showProposal()
  assert.equal((await changed.applyResolution()).ok, true)
  assert.equal(saves, 1)

  console.log('PASS hosts conflict hook cases')
}

;(async () => {
  runPureCases()
  await runHookCases()
})().catch(error => {
  console.error(error)
  process.exitCode = 1
})
