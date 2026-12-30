const assert = require('node:assert/strict')
const fs = require('node:fs')
const vm = require('node:vm')
const ts = require('typescript')
const { createPinia, setActivePinia } = require('pinia')
const { nextTick } = require('vue')

const pending = new Map()
const writes = []
const storage = {
  getItem(key) {
    assert.ok(!pending.has(key), 'duplicate read: ' + key)
    return new Promise(resolve => pending.set(key, resolve))
  },
  setItem: async (key, value) => writes.push([key, value]),
  removeItem: async key => writes.push([key, null]),
}
const tool = { id: 'terminal', enabled: true }
const modules = {
  '@mdi/js': require('@mdi/js'),
  '@/composables/useStorage': { useStorage: () => storage },
  '@/agent/tools/registry': { toolRegistry: {
    get: () => tool, list: () => [tool], setEnabled: (_, enabled) => { tool.enabled = enabled },
  } },
  '@/api/ai-chat': {},
  '@tauri-apps/api/core': { invoke: async () => ({ reports: [] }) },
  vue: require('vue'),
  pinia: require('pinia'),
}
function load(name) {
  const source = fs.readFileSync('src/stores/' + name + '.ts', 'utf8')
  const code = ts.transpileModule(source, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
  }).outputText
  const api = {}
  vm.compileFunction(code, ['exports', 'require'])(api, id => {
    assert.ok(modules[id], id)
    return modules[id]
  })
  return api
}

async function check() {
  setActivePinia(createPinia())
  modules['./agentHub'] = load('agentHub')
  const hub = modules['./agentHub'].useAgentHubStore()
  const prefs = load('assistantPrefs').useAssistantPrefsStore()
  const tools = load('tools').useToolsStore()
  const first = prefs.init()
  const second = prefs.init()
  const permissions = [tools.loadToolsConfig(), tools.loadToolsConfig()]
  await nextTick()
  assert.equal(prefs.loaded, false)
  assert.equal(tools.loaded, false)
  pending.get('desktop.assistant-prefs')({ enabled: true, memo: 'fixture', silent: true })
  pending.get('tools-config')({ terminal: { enabled: false } })
  await nextTick()
  pending.get('agent-hub-engine')('codex@linux')
  await Promise.all([first, second, ...permissions])
  await nextTick()
  assert.equal(prefs.loaded && tools.loaded, true)
  assert.equal(prefs.memo, 'fixture')
  assert.equal(tools.isToolEnabled('terminal'), false)
  assert.deepEqual(writes, [])
  assert.equal(prefs.engine, 'codex@linux')
  hub.selectEngine('builtin')
  assert.equal(prefs.engine, 'builtin')
  prefs.setEngine('')
  assert.equal(prefs.engine, '')
  assert.equal(hub.selectedEngineId, 'builtin')
  assert.deepEqual(writes, [['agent-hub-engine', 'builtin'], ['agent-hub-engine', null]])
  prefs.enabled = false
  await nextTick()
  assert.equal(writes.at(-1)[1].memo, 'fixture')
  assert.equal(writes.at(-1)[1].silent, true)
  writes.length = 0
  const desktop = load('desktop').useDesktopStore()
  const startup = Promise.all([desktop.init(), desktop.init()])
  pending.get('desktop.app-order')(['hosts', 'hosts', 'obsolete', 'podcast'])
  pending.get('desktop.pinned-apps')(['hosts', 'hosts', 'obsolete'])
  pending.get('desktop.apps-expanded')(false)
  pending.get('desktop.sidebar-collapsed')(false)
  await startup
  await nextTick()
  assert.deepEqual(desktop.appOrder, ['hosts', 'podcast', 'screenshot', 'wallpapers'])
  assert.deepEqual(desktop.pinnedApps.map(app => app.id), ['hosts'])
  assert.deepEqual(writes, [])
  desktop.togglePin('podcast')
  desktop.moveApp(1, 0)
  await nextTick()
  assert.deepEqual(desktop.pinnedApps.map(app => app.id), ['podcast', 'hosts'])
  assert.deepEqual(Object.fromEntries(writes), {
    'desktop.app-order': ['podcast', 'hosts', 'screenshot', 'wallpapers'],
    'desktop.pinned-apps': ['hosts', 'podcast'],
  })
  console.log('PASS concurrent sidebar restore, unique app order and pin persistence')
  console.log('PASS shared settings restore, permissions, memory and default engine')
}
check().catch(error => { console.error(error); process.exitCode = 1 })
