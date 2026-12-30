// Offline replay for Hosts entry mutations (useHostsData.ts), work order 17-18.
//
// Deterministic and fully offline: no system hosts file, no Tauri runtime, no
// network. @/api/hosts is replaced by an in-process spy, so "writing the system
// hosts" is a counter plus a snapshot of the payload that was about to be written.
//
// Covered contracts:
// - a disabled mapping is written disabled in one write (add and edit), never
//   enabled-then-disabled; ip / domain / switch share that single write
// - a duplicate domain is rejected without touching the existing row or the file
// - failed add / edit / delete roll back to the exact original position; an
//   emptied group and the selection come back too
// - a repeated trigger (double click) of the same in-flight mutation is ignored
// - remote subscription groups are read-only: add / edit / toggle / delete are refused
// - an edit opened in one group is committed to that group after the selection moves
// - addGroup rejects duplicate names and rolls back by identity

const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const vm = require('node:vm')
const ts = require('typescript')
const { toRaw } = require('vue')

function compile(relFile) {
  const file = path.join(__dirname, '..', relFile)
  return ts.transpileModule(fs.readFileSync(file, 'utf8'), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
  }).outputText
}

// In-process stand-in for @/api/hosts: every "system write" is recorded, never performed.
const api = {
  writes: [],
  sources: [],
  writeImpl: async () => {},
  async updateHostsWithGroups(groups) {
    api.writes.push(JSON.parse(JSON.stringify(groups)))
    await api.writeImpl()
  },
  async revertHosts() {},
  async readSystemHosts() {
    return []
  },
  async saveHostsSource(source) {
    api.sources = [...api.sources.filter(s => s.name !== source.name), source]
    return api.sources
  },
  async getHostsSources() {
    return api.sources
  },
  async removeHostsSource(name) {
    api.sources = api.sources.filter(s => s.name !== name)
    return api.sources
  },
  async fetchRemoteConfig() {
    return []
  },
  async initializeDefaultConfig() {},
}

function loadModule(relFile) {
  const exports = {}
  const requireShim = name => {
    if (name === 'vue') return require('vue')
    if (name === '@/api/hosts') return api
    if (name === '@/utils/hostsUtils') return loadModule('src/utils/hostsUtils.ts')
    if (name === '@tauri-apps/plugin-shell') return { open: async () => {} }
    throw new Error('unexpected import: ' + name)
  }
  vm.compileFunction(compile(relFile), ['exports', 'require', 'console'])(exports, requireShim, console)
  return exports
}

const entry = (ip, domain, disabled = false) => ({ ip, domain, disabled })
const group = (name, hosts) => ({ name, hosts })
const domainsOf = hosts => hosts.map(host => host.domain)

/** Fresh composable with two local groups; `dev` is selected. */
function freshCtl() {
  api.writes = []
  api.writeImpl = async () => {}
  const notices = []
  const { useHostsData } = loadModule('src/composables/useHostsData.ts')
  const ctl = useHostsData((text, color) => notices.push({ text, color }))
  ctl.groups.value = [
    group('dev', [entry('127.0.0.1', 'api.dev.test'), entry('127.0.0.2', 'web.dev.test'), entry('127.0.0.3', 'old.dev.test', true)]),
    group('qa', [entry('10.0.0.1', 'api.qa.test')]),
  ]
  ctl.selectedGroup.value = 'dev'
  ctl.hostsResolveSwitch.value = true
  return { ctl, notices }
}

async function runCases() {
  const { ctl } = freshCtl()
  const dev = () => ctl.groups.value.find(g => g.name === 'dev')

  // --- single write: a disabled mapping is added disabled, never enabled first ---
  const added = await ctl.addHost({ groupName: 'dev', ip: '127.0.0.9', domain: 'new.dev.test', enabled: false })
  assert.equal(added.ok, true, 'add succeeds')
  assert.equal(api.writes.length, 1, 'adding a disabled mapping is exactly one write')
  const writtenAdd = api.writes[0].find(g => g.name === 'dev').hosts.find(h => h.domain === 'new.dev.test')
  assert.equal(writtenAdd.disabled, true, 'the only write already carries the disabled state')
  assert.equal(toRaw(dev().hosts[3]), added.host, 'the result points at the real entry in the group')
  assert.equal(ctl.hostsResolveSwitch.value, true, 'global switch still on')

  // enabled add (default) keeps the old behaviour
  api.writes = []
  const enabledAdd = await ctl.addHost({ groupName: 'dev', ip: '127.0.0.10', domain: 'on.dev.test' })
  assert.equal(enabledAdd.ok, true)
  assert.equal(api.writes.length, 1)
  assert.equal(api.writes[0].find(g => g.name === 'dev').hosts.find(h => h.domain === 'on.dev.test').disabled, false)

  // --- duplicate domain: rejected, the existing row is untouched, nothing is written ---
  api.writes = []
  const beforeDup = JSON.stringify(ctl.groups.value)
  const dupSameIp = await ctl.addHost({ groupName: 'dev', ip: '127.0.0.1', domain: 'api.dev.test', enabled: false })
  assert.equal(dupSameIp.ok, false, 'duplicate domain is rejected')
  assert.equal(dupSameIp.host, null, 'a rejected add never hands back an entry (the old UI used to grab the existing row)')
  const dupCase = await ctl.addHost({ groupName: 'dev', ip: '127.0.0.1', domain: 'API.Dev.Test' })
  assert.equal(dupCase.ok, false, 'domains compare case-insensitively like hosts does')
  assert.equal(api.writes.length, 0, 'rejected adds never write')
  assert.equal(JSON.stringify(ctl.groups.value), beforeDup, 'the existing row is untouched')
  assert.equal(dev().hosts.find(h => h.domain === 'api.dev.test').disabled, false, 'the existing same-domain row keeps its state')

  // --- edit: ip + domain + switch in one write, entry stays in place ---
  api.writes = []
  const target = dev().hosts[1]
  const edited = await ctl.editHost({
    groupName: 'dev',
    originalHost: target,
    ip: '127.0.0.22',
    domain: 'web2.dev.test',
    enabled: false,
  })
  assert.equal(edited.ok, true, 'edit succeeds')
  assert.equal(api.writes.length, 1, 'ip / domain / switch are a single write')
  const writtenEdit = api.writes[0].find(g => g.name === 'dev').hosts
  assert.deepEqual(
    { domain: writtenEdit[1].domain, ip: writtenEdit[1].ip, disabled: writtenEdit[1].disabled },
    { domain: 'web2.dev.test', ip: '127.0.0.22', disabled: true },
    'the single write carries the new ip, domain and disabled state'
  )
  assert.equal(toRaw(dev().hosts[1]), edited.host, 'the entry is replaced in place, not moved to the end')
  assert.equal(domainsOf(dev().hosts)[1], 'web2.dev.test')

  // edit to a duplicate domain: rejected, original untouched, nothing written
  api.writes = []
  const beforeEditDup = JSON.stringify(ctl.groups.value)
  const editDup = await ctl.editHost({ groupName: 'dev', originalHost: edited.host, ip: '127.0.0.2', domain: 'api.dev.test' })
  assert.equal(editDup.ok, false)
  assert.equal(api.writes.length, 0)
  assert.equal(JSON.stringify(ctl.groups.value), beforeEditDup, 'a rejected edit changes nothing')

  // --- edit failure: the original entry comes back at the same index ---
  api.writeImpl = async () => {
    throw new Error('hosts file is read-only')
  }
  api.writes = []
  const beforeEdit = dev().hosts[1]
  const editFailed = await ctl.editHost({ groupName: 'dev', originalHost: beforeEdit, ip: '10.9.9.9', domain: 'moved.dev.test', enabled: true })
  assert.equal(editFailed.ok, false)
  assert.equal(editFailed.host, null)
  assert.equal(toRaw(dev().hosts[1]), toRaw(beforeEdit), 'the original entry object is restored at its index')
  assert.equal(dev().hosts[1].domain, 'web2.dev.test', 'restored entry keeps its previous values')

  // --- add failure: rollback removes exactly the added entry, not a concurrent one ---
  api.writeImpl = async () => {
    // a concurrent change lands after the optimistic add, then the write fails
    ctl.groups.value.find(g => g.name === 'dev').hosts.push(entry('127.0.0.77', 'other.dev.test'))
    throw new Error('denied')
  }
  const addFailed = await ctl.addHost({ groupName: 'dev', ip: '127.0.0.5', domain: 'added.dev.test' })
  assert.equal(addFailed.ok, false)
  assert.equal(domainsOf(dev().hosts).includes('added.dev.test'), false, 'the failed add is rolled back')
  assert.equal(domainsOf(dev().hosts).includes('other.dev.test'), true, 'the entry appended meanwhile is not the one removed')

  // --- delete failure at an index: reinserted at the same index ---
  const victim = dev().hosts[2]
  const victimIndex = domainsOf(dev().hosts).indexOf('old.dev.test')
  const deleteFailed = await ctl.confirmDeleteHost(victim, 'dev')
  assert.equal(deleteFailed.ok, false)
  assert.equal(domainsOf(dev().hosts)[victimIndex], 'old.dev.test', 'deleted entry returns to its index')
  assert.equal(toRaw(dev().hosts[victimIndex]), toRaw(victim), 'the very same entry object is back')

  // --- delete failure that emptied a group: group and selection restored ---
  const only = entry('127.0.0.1', 'only.solo.test')
  ctl.groups.value.push(group('solo', [only]))
  ctl.selectedGroup.value = 'solo'
  const soloDelete = await ctl.confirmDeleteHost(only, 'solo')
  assert.equal(soloDelete.ok, false)
  assert.equal(ctl.groups.value.some(g => g.name === 'solo'), true, 'the emptied group is restored')
  assert.equal(toRaw(ctl.groups.value.find(g => g.name === 'solo').hosts[0]), toRaw(only))
  assert.equal(ctl.selectedGroup.value, 'solo', 'the selection is restored')
  ctl.groups.value.splice(ctl.groups.value.findIndex(g => g.name === 'solo'), 1)
  ctl.selectedGroup.value = 'dev'

  // --- delete success: exactly one write, entry gone ---
  api.writeImpl = async () => {}
  api.writes = []
  const deleteOk = await ctl.confirmDeleteHost(dev().hosts[victimIndex], 'dev')
  assert.equal(deleteOk.ok, true)
  assert.equal(api.writes.length, 1)
  assert.equal(domainsOf(dev().hosts).includes('old.dev.test'), false)

  // --- double click: a second trigger of the same in-flight mutation is ignored ---
  // 写入有 500ms 防抖：先卡住真正的那次写入，再触发第二次，断言它被忽略
  let releaseWrite
  const blockWrite = () =>
    new Promise(resolve => {
      releaseWrite = resolve
    })
  const untilWriteStarts = () => new Promise(resolve => setTimeout(resolve, 650))
  api.writeImpl = blockWrite
  api.writes = []
  const toggleTarget = dev().hosts[0]
  const firstToggle = ctl.updateHostStatus(toggleTarget, false, 'dev')
  const secondToggle = await ctl.updateHostStatus(toggleTarget, false, 'dev')
  assert.equal(secondToggle.ok, false, 'the repeated trigger is ignored while the first is in flight')
  await untilWriteStarts()
  assert.equal(api.writes.length, 1, 'one intention, one write')
  releaseWrite()
  const toggleDone = await firstToggle
  assert.equal(toggleDone.ok, true)
  assert.equal(dev().hosts[0].disabled, true, 'the entry ends disabled once')
  assert.equal(domainsOf(dev().hosts).filter(d => d === 'api.dev.test').length, 1)

  // double click on save: the second edit is dropped silently (no misleading "not found")
  api.writeImpl = blockWrite
  api.writes = []
  const saveTarget = dev().hosts[1]
  const firstSave = ctl.editHost({ groupName: 'dev', originalHost: saveTarget, ip: '127.0.0.23', domain: 'web3.dev.test' })
  const secondSave = await ctl.editHost({ groupName: 'dev', originalHost: saveTarget, ip: '127.0.0.24', domain: 'web9.dev.test' })
  assert.equal(secondSave.ok, false, 'the second save of the same entry is ignored')
  await untilWriteStarts()
  assert.equal(api.writes.length, 1)
  releaseWrite()
  const saveDone = await firstSave
  assert.equal(saveDone.ok, true)
  assert.equal(dev().hosts[1].domain, 'web3.dev.test', 'the first save wins; the second never lands')
  assert.equal(domainsOf(dev().hosts).includes('web9.dev.test'), false)

  // --- remote subscription group is read-only ---
  api.writeImpl = async () => {}
  api.writes = []
  ctl.remoteSources.value = [{ name: 'sub', url: 'https://example.invalid/hosts.json', lastSyncedAt: 0 }]
  ctl.groups.value.push(group('sub', [entry('192.0.2.1', 'docs.test')]))
  const remoteEntry = ctl.groups.value.find(g => g.name === 'sub').hosts[0]
  const beforeRemote = JSON.stringify(ctl.groups.value)
  const remoteAdd = await ctl.addHost({ groupName: 'sub', ip: '192.0.2.2', domain: 'extra.test' })
  const remoteEdit = await ctl.editHost({ groupName: 'sub', originalHost: remoteEntry, ip: '192.0.2.9', domain: 'docs.test' })
  const remoteToggle = await ctl.updateHostStatus(remoteEntry, false, 'sub')
  const remoteDelete = await ctl.confirmDeleteHost(remoteEntry, 'sub')
  assert.deepEqual(
    [remoteAdd.ok, remoteEdit.ok, remoteToggle.ok, remoteDelete.ok],
    [false, false, false, false],
    'add / edit / toggle / delete are all refused on a remote group'
  )
  assert.equal(api.writes.length, 0, 'nothing is written for a remote group')
  assert.equal(JSON.stringify(ctl.groups.value), beforeRemote, 'remote data stays untouched')
  assert.equal(ctl.isRemoteGroup('sub'), true)
  assert.equal(ctl.isRemoteGroup('dev'), false)

  // Local overrides never replace subscription data, even after a refresh.
  api.writeImpl = async () => {}
  const stale = await ctl.setSubscriptionOverride('sub', 'docs.test', '192.0.2.9', false)
  assert.equal(stale.ok, false)
  assert.equal(api.writes.length, 0)
  const local = await ctl.setSubscriptionOverride('sub', 'docs.test', '192.0.2.1', false)
  assert.equal(local.ok, true)
  assert.equal(remoteEntry.disabled, true)
  assert.equal(remoteEntry.ip, '192.0.2.1')
  assert.equal(remoteEntry.domain, 'docs.test')
  assert.equal(api.writes.length, 1)

  // --- group switch: the edit is committed to the group it was opened in ---
  api.writeImpl = async () => {}
  api.writes = []
  const switchTarget = dev().hosts[1]
  ctl.selectedGroup.value = 'qa'
  const switched = await ctl.editHost({ groupName: 'dev', originalHost: switchTarget, ip: '127.0.0.44', domain: 'web4.dev.test', enabled: true })
  assert.equal(switched.ok, true)
  assert.equal(dev().hosts[1].domain, 'web4.dev.test', 'committed to the group named by the editor')
  assert.deepEqual(
    { d: ctl.groups.value.find(g => g.name === 'qa').hosts[0].domain, ip: ctl.groups.value.find(g => g.name === 'qa').hosts[0].ip },
    { d: 'api.qa.test', ip: '10.0.0.1' },
    'the newly selected group is not touched'
  )
  assert.equal(api.writes.length, 1)
  // without an explicit group the edit resolves against the current group and is refused there
  const strayWrites = api.writes.length
  const stray = await ctl.editHost({ originalHost: switchTarget, ip: '127.0.0.45', domain: 'web5.dev.test' })
  assert.equal(stray.ok, false, 'an entry that is not in the current group cannot be edited')
  assert.equal(api.writes.length, strayWrites, 'nothing is written')

  // --- global switch follows the data: last enabled entry off → switch off ---
  // 全局开关看的是所有分组：先移走远程分组（它不可改），再把本地条目逐条停用
  ctl.remoteSources.value = []
  ctl.groups.value = ctl.groups.value.filter(g => g.name !== 'sub')
  for (const g of ctl.groups.value) {
    for (const host of [...g.hosts]) {
      if (!host.disabled) await ctl.updateHostStatus(host, false, g.name)
    }
  }
  assert.equal(ctl.groups.value.every(g => g.hosts.every(h => h.disabled)), true)
  assert.equal(ctl.hostsResolveSwitch.value, false, 'no enabled entry left means the global switch is off')
  await ctl.updateHostStatus(dev().hosts[0], true, 'dev')
  assert.equal(ctl.hostsResolveSwitch.value, true, 're-enabling an entry turns the switch back on')

  // --- addGroup: duplicate names rejected, failure rolls back by identity ---
  api.writes = []
  const dupGroup = await ctl.addGroup({ name: 'dev', isRemote: false })
  assert.equal(dupGroup, false, 'a duplicate group name is rejected')
  assert.equal(api.writes.length, 0)
  api.writeImpl = async () => {
    throw new Error('denied')
  }
  const failedGroup = await ctl.addGroup({ name: 'tmp', isRemote: false })
  assert.equal(failedGroup, false)
  assert.equal(ctl.groups.value.some(g => g.name === 'tmp'), false, 'the failed group is rolled back')
  assert.equal(ctl.groups.value.some(g => g.name === 'qa'), true, 'other groups are not popped by mistake')

  console.log('PASS hosts entry mutation cases')
}

;(async () => {
  await runCases()
})().catch(error => {
  console.error(error)
  process.exitCode = 1
})
