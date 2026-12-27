// Exercise the chat store with real Vue/Pinia and a controlled external driver.
const assert = require('node:assert/strict')
const fs = require('node:fs')
const vm = require('node:vm')
const ts = require('typescript')
const { createPinia, setActivePinia } = require('pinia')

function load(file, mocks) {
  const exports = {}
  vm.runInNewContext(ts.transpileModule(fs.readFileSync(file, 'utf8'), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
  }).outputText, {
    exports, require: name => mocks[name], console: { ...console, error() {} },
    AbortController, setInterval, clearInterval,
  })
  return exports
}

// Routing modes (A01/A14 offline regression, pure mocks — no real driver,
// no real account, no network): the mutable hub stand-in is mutated through
// the invoke mock at the same point the .zcode reproduction script uses, so
// each run drives the store against an engine list that changes mid-turn:
// reselect / vanished / vanished-early / builtin / first-input, the A14
// binding rechecks refreshed / rebound / revoked, and the B5 edge cases
// cancel (stop while the user message persists) / mutated (in-place spawn
// swap on the frozen engine object) / equivalent (same fields, other key
// order — must pass).

async function run(mode) {
  setActivePinia(createPinia())
  const persisted = []
  let store
  let receivedSession
  const exe = 'C:\\sandbox\\codex.exe'
  const engine = {
    id: 'codex@windows',
    tier: 'A',
    name: 'Codex',
    agentId: 'codex',
    host: 'windows',
    installation: {
      status: 'ready',
      exe,
      agentId: 'codex',
      host: 'windows',
      spawn: { kind: 'windows-exe', exe },
    },
  }
  const wsl = { ...engine, id: 'codex@wsl:Ubuntu', host: 'wsl:Ubuntu' }
  const builtin = { id: 'builtin', tier: 'builtin', name: 'Jedi' }
  const hub = {
    builtinEngine: builtin,
    selectedEngineId: mode === 'builtin' ? builtin.id : engine.id,
    engines: mode === 'vanished-early' ? [builtin] : [engine, wsl, builtin],
  }
  const diagnostics = load('src/agent/hub/agentError.ts', {})
  const { agentError } = diagnostics
  const calls = []
  let keys = 0
  let sessionsCreated = 0
  let mutated = false
  const driver = {
    capabilities: { usesJediKey: false },
    async start(spec, hooks) {
      calls.push({ engine: spec.engine.id, key: !!spec.apiKey })
      receivedSession = spec.nativeSessionId
      hooks.onTextDelta({ fullContent: 'partial answer', delta: 'partial answer' })
      if (mode === 'stop') store.stopGeneration()
      return {
        capabilities: {},
        done: mode === 'error'
          ? Promise.reject(agentError('network', 'Codex', 'connection reset'))
          : Promise.resolve({ text: 'partial answer', nativeSessionId: 'new-thread' }),
      }
    },
  }
  const builtinDriver = {
    capabilities: { usesJediKey: true },
    async start(spec) {
      calls.push({ engine: spec.engine.id, key: !!spec.apiKey })
      return { capabilities: {}, done: Promise.resolve({ text: 'builtin answer' }) }
    },
  }
  const noop = () => {}
  const { useAiChatStore } = load('src/stores/aiChat.ts', {
    pinia: require('pinia'), vue: require('vue'),
    '@tauri-apps/api/core': { invoke: async (cmd, args) => {
      if (cmd === 'create_session') {
        sessionsCreated += 1
        return {
          id: 'created', title: '新对话', provider: 'openai', model: 'gpt-4o-mini',
          created_at: '', updated_at: '', messages: [],
        }
      }
      if (cmd === 'append_message') {
        if (args.request.role === 'user' && !mutated) {
          mutated = true
          if (mode === 'reselect') hub.selectedEngineId = wsl.id
          if (mode === 'vanished') hub.engines = [builtin]
          // A14 同 id 换绑：刷新（同内容新对象）/ 换 exe / 登录失效。
          if (mode === 'refreshed') hub.engines = [structuredClone(engine), wsl, builtin]
          if (mode === 'rebound') {
            const otherExe = 'D:\\other\\codex.exe'
            hub.engines = [
              {
                ...engine,
                installation: {
                  ...engine.installation,
                  exe: otherExe,
                  spawn: { kind: 'windows-exe', exe: otherExe },
                },
              },
              builtin,
            ]
          }
          if (mode === 'revoked') {
            hub.engines = [
              { ...engine, installation: { ...engine.installation, status: 'needs_auth' } },
              builtin,
            ]
          }
          // B5 边界：落盘时点停止 / 原对象 spawn 被就地改写 / 字段等值但键序
          // 不同的全新安装对象。
          if (mode === 'cancel') store.stopGeneration()
          if (mode === 'mutated') engine.installation.spawn.exe = 'D:/sandbox/replaced.exe'
          if (mode === 'equivalent') {
            hub.engines = [
              {
                ...engine,
                installation: { ...engine.installation, spawn: { exe, kind: 'windows-exe' } },
              },
              wsl,
              builtin,
            ]
          }
        }
        persisted.push(args.request)
      }
    } },
    '@/agent/hub/agentError': diagnostics,
    '@/agent/hub/registry': { driverFor: e => (e.tier === 'builtin' ? builtinDriver : driver) },
    '@/agent/runAgent': {
      DEFAULT_STEP_LIMIT: 10, summarizeValue: value => String(value),
    },
    '@/agent/statsHooks': { withStatsHooks: hooks => hooks },
    '@/agent/tools/registry': { toolRegistry: { listEnabled: () => [] } },
    './agent': { useAgentStore: () => ({
      reset: noop, setStatus: noop, startStep: () => ({}), completeStep: noop,
    }) },
    './agentHub': { useAgentHubStore: () => hub },
    './modelsDev': { useModelsDevStore: () => ({}) },
    './providerConfig': { useProviderConfigStore: () => ({
      getApiKey: async () => {
        keys += 1
        return { key: 'jedi-key' }
      },
    }) },
  })
  store = useAiChatStore()
  const messages = [
    { role: 'assistant', content: 'older', metadata: { run: {
      engine: 'codex@windows', nativeSessionId: 'windows-thread',
    } } },
    { role: 'assistant', content: 'newer', metadata: { run: {
      engine: 'codex@wsl:Ubuntu', nativeSessionId: 'wsl-thread',
    } } },
    { role: 'assistant', content: 'latest', metadata: { run: {
      engine: 'claude-code@windows', nativeSessionId: 'claude-session',
    } } },
  ]
  if (mode === 'fresh') messages.shift()
  if (mode === 'first-input') {
    store.sessions = []
    store.currentSessionId = null
  } else {
    store.sessions = [{ id: 'chat', title: 'Existing chat', messages }]
    store.currentSessionId = 'chat'
  }

  if (mode === 'vanished-early') {
    await assert.rejects(store.sendMessage('hello'))
    assert.equal(calls.length, 0, 'frozen preflight must fail before any driver start')
    assert.equal(keys, 0, 'vanished engine must not spend a Jedi key lookup')
    assert.equal(store.currentSession.messages.length, messages.length, 'no doomed bubble')
    assert.equal(store.isLoading, false)
    console.log('PASS chat agent vanished-early')
    return
  }

  const send = store.sendMessage('hello')
  if (['error', 'vanished', 'rebound', 'revoked', 'mutated'].includes(mode)) {
    await assert.rejects(send)
  } else {
    await send
  }

  if (mode === 'vanished') {
    assert.equal(calls.length, 0, 'mid-turn vanish must block the driver start')
    assert.equal(keys, 0, 'no engine swap means no builtin key lookup')
    const answer = store.currentSession.messages.at(-1)
    assert.equal(answer.metadata.run.phase, 'failed')
    assert.equal(answer.metadata.run.errorKind, 'not_found')
    assert.equal(store.isLoading, false)
    console.log('PASS chat agent vanished')
    return
  }
  if (mode === 'refreshed') {
    assert.equal(calls.length, 1)
    assert.equal(calls[0].engine, engine.id, 'same-content refresh keeps the frozen executor')
    assert.equal(calls[0].key, false)
    assert.equal(keys, 0)
    console.log('PASS chat agent refreshed')
    return
  }
  if (mode === 'rebound') {
    assert.equal(calls.length, 0, 'exe swap under the same id must block the driver start')
    assert.equal(keys, 0)
    assert.equal(store.currentSession.messages.at(-1).metadata.run.errorKind, 'not_found')
    assert.equal(store.isLoading, false)
    console.log('PASS chat agent rebound')
    return
  }
  if (mode === 'revoked') {
    assert.equal(calls.length, 0, 'needs_auth under the same id must block the driver start')
    assert.equal(keys, 0)
    assert.equal(store.currentSession.messages.at(-1).metadata.run.errorKind, 'auth')
    assert.equal(store.isLoading, false)
    console.log('PASS chat agent revoked')
    return
  }
  if (mode === 'cancel') {
    await send
    assert.equal(calls.length, 0, 'stop while persisting must not reach driver.start')
    assert.equal(keys, 0)
    const answer = store.currentSession.messages.at(-1)
    assert.equal(answer.metadata.run.phase, 'stopped', 'stop stays the terminal state')
    assert.equal(answer.content, '（已停止生成）')
    assert.equal(answer.isStreaming, false)
    assert.equal(store.isLoading, false)
    console.log('PASS chat agent cancel')
    return
  }
  if (mode === 'mutated') {
    assert.equal(calls.length, 0, 'in-place spawn swap under the same id must block the start')
    assert.equal(keys, 0)
    assert.equal(store.currentSession.messages.at(-1).metadata.run.errorKind, 'not_found')
    assert.equal(store.isLoading, false)
    console.log('PASS chat agent mutated')
    return
  }
  if (mode === 'equivalent') {
    assert.equal(calls.length, 1)
    assert.equal(
      calls[0].engine,
      engine.id,
      'field-equal spawn with a different key order keeps the frozen executor'
    )
    assert.equal(calls[0].key, false)
    assert.equal(keys, 0)
    // No return: falls through to the common done-path asserts below so the
    // turn is also checked for phase / persisted metadata.
  }
  if (mode === 'reselect') {
    assert.equal(calls.length, 1)
    assert.equal(calls[0].engine, engine.id, 'turn kept the executor frozen at send time')
    assert.equal(calls[0].key, false)
    assert.equal(keys, 0)
    await store.sendMessage('again')
    assert.equal(calls.length, 2)
    assert.equal(calls[1].engine, wsl.id, 'reselection only affects the next turn')
    assert.equal(keys, 0)
    console.log('PASS chat agent reselect')
    return
  }
  if (mode === 'builtin') {
    assert.equal(calls.length, 1)
    assert.equal(calls[0].engine, 'builtin')
    assert.equal(calls[0].key, true, 'explicit builtin passes the Jedi key to its driver')
    assert.equal(keys, 1)
    const answer = store.currentSession.messages.at(-1)
    assert.equal(answer.metadata.run.phase, 'done')
    assert.equal(answer.content, 'builtin answer')
    console.log('PASS chat agent builtin')
    return
  }
  if (mode === 'first-input') {
    assert.equal(sessionsCreated, 1, 'exactly one session for the first input')
    assert.equal(calls.length, 1)
    assert.equal(calls[0].engine, engine.id)
    assert.equal(calls[0].key, false)
    assert.equal(keys, 0)
    const userMessages = store.currentSession.messages.filter(m => m.role === 'user')
    assert.equal(userMessages.length, 1)
    console.log('PASS chat agent first-input')
    return
  }

  assert.equal(receivedSession, mode === 'fresh' ? undefined : 'windows-thread')
  const answer = store.currentSession.messages.at(-1)
  assert.equal(answer.metadata.run.phase, mode === 'stop' ? 'stopped' : mode === 'error' ? 'failed' : 'done')
  assert.ok(answer.content.startsWith('partial answer'))
  assert.equal(answer.isStreaming, false)
  assert.equal(store.isLoading, false)
  const saved = persisted.at(-1)
  assert.equal(saved.content, answer.content)
  assert.equal(JSON.parse(saved.metadata).run.phase, answer.metadata.run.phase)
  if (mode === 'error') {
    assert.ok(answer.error)
    assert.equal(answer.metadata.run.errorKind, 'network')
    assert.ok(answer.content.includes('\n\n'))
  }
  console.log('PASS chat agent', mode)
}

;(async () => {
  const modes = ['resume', 'fresh', 'stop', 'error',
    'reselect', 'vanished', 'vanished-early', 'builtin', 'first-input',
    'refreshed', 'rebound', 'revoked', 'cancel', 'mutated', 'equivalent']
  for (const mode of modes) await run(mode)
})().catch(error => { console.error(error); process.exitCode = 1 })
