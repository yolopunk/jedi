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
  let lateConfirmation
  const deletions = []
  const steering = []
  let finishRun
  let mutated = false
  const driver = {
    capabilities: { usesJediKey: false },
    async start(spec, hooks) {
      calls.push({ engine: spec.engine.id, key: !!spec.apiKey })
      if (mode === 'reselect') assert.equal(spec.cwd, 'C:/isolated')
      if (mode === 'approval') {
        const request = { toolId:'edit', toolName:'Write', args:{}, risk:'write' }
        lateConfirmation = () => spec.confirmTool(request)
        const first = spec.confirmTool(request)
        const second = spec.confirmTool({ ...request, toolId:'delete' })
        assert.equal(store.pendingConfirmation.sessionId, 'chat')
        assert.equal(store.pendingConfirmation.engineName, 'Codex')
        const firstId = store.pendingConfirmation.requestId
        store.currentSessionId = 'another'
        await store.deleteSession('chat')
        assert.deepEqual(deletions, [], 'cannot delete the session awaiting authorization')
        store.resolveConfirmation(true, firstId)
        store.resolveConfirmation(false, firstId)
        assert.equal(store.pendingConfirmation.toolId, 'edit')
        store.currentSessionId = 'chat'
        store.resolveConfirmation(false, firstId)
        assert.equal(await first, false)
        assert.equal(store.pendingConfirmation.toolId, 'delete')
        const secondId = store.pendingConfirmation.requestId
        store.resolveConfirmation(true, firstId)
        assert.equal(store.pendingConfirmation?.toolId, 'delete', 'stale approval cannot advance the queue')
        assert.notEqual(firstId, secondId)
        store.resolveConfirmation(true, secondId)
        assert.equal(await second, true)
        assert.equal(store.pendingConfirmation, null)
      }
      receivedSession = spec.nativeSessionId
      hooks.onTextDelta({ fullContent: 'partial answer', delta: 'partial answer' })
      if (mode === 'stop') {
        const request = {toolId:'write',toolName:'Write',risk:'write',args:{}}
        const pending = [spec.confirmTool(request), spec.confirmTool(request)]
        store.currentSessionId = 'another'
        store.stopGeneration()
        assert.equal(store.pendingConfirmation, null, 'stop must drain requests before driver completion')
        assert.deepEqual(await Promise.all(pending), [false, false])
        const late = spec.confirmTool(request)
        assert.equal(store.pendingConfirmation, null, 'cancelled driver cannot enqueue a new request')
        assert.equal(await late, false)
        store.currentSessionId = 'chat'
      }
      if (mode === 'steering') return {
        capabilities: { steering: true },
        steer: async text => steering.push(text),
        done: new Promise(resolve => { finishRun = () => resolve({text:'partial answer'}) }),
      }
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
      assert.ok(spec.messages.some(m => m.role === 'system' && m.content.includes('compact replies')))
      calls.push({ engine: spec.engine.id, key: !!spec.apiKey })
      return { capabilities: {}, done: Promise.resolve({ text: 'builtin answer' }) }
    },
  }
  const noop = () => {}
  const { useAiChatStore } = load('src/stores/aiChat.ts', {
    pinia: require('pinia'), vue: require('vue'),
    '@tauri-apps/api/core': { invoke: async (cmd, args) => {
      if (cmd === 'delete_session') {
        deletions.push(structuredClone(args))
        return
      }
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
    './tools': { useToolsStore: () => ({ isAlwaysAllowed: () => false }) },
    './assistantPrefs': { useAssistantPrefsStore: () => ({ enabled: true, memo: 'compact replies' }) },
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

  if (mode === 'handoff') {
    store.addPendingAttachment('other-draft.png')
    const first = store.sendMessage('new project', 'C:/isolated', {})
    await assert.rejects(store.sendMessage('duplicate', undefined, {}))
    await first
    assert.equal(sessionsCreated, 1)
    assert.equal(calls.length, 1)
    assert.equal(receivedSession, undefined)
    assert.equal(store.currentSession.id, 'created')
    assert.equal(store.currentSession.messages[0].metadata.workspace, 'C:/isolated')
    assert.equal(store.currentSession.messages[0].metadata.attachments, undefined)
    assert.equal(store.pendingAttachments.join(), 'other-draft.png')
    assert.equal(store.draftAttachments.length, 0)
    store.currentSessionId = 'chat'
    assert.equal(store.draftAttachments.join(), 'other-draft.png')
    assert.equal(messages.length, 3)
    console.log('PASS desktop handoff isolates sessions and attachments')
    return
  }
  if (mode === 'attachment-isolation') {
    assert.equal(store.holdPrompt(null,{text:'one',workspace:'C:/first'},'first'),true)
    assert.equal(store.holdPrompt(null,{text:'two',imagePath:'two.png'},'second'),false)
    store.currentSessionId = null
    await store.createSession()
    assert.equal(store.heldPrompts.get('created').workspace,'C:/first')
    assert.equal(store.queuedPrompts.get('created').length,1)
    store.advancePrompt('created','review')
    assert.equal(store.heldPrompts.get('created').imagePath,'two.png')
    assert.equal(store.heldPrompts.get('created').workspace,undefined)
    assert.equal(store.queuedPrompts.has('created'),false)
    store.advancePrompt('created','review')
    assert.equal(store.heldPrompts.has('created'),false)
    assert.equal(calls.length,0)
    store.currentSessionId = 'chat'
    await store.deleteSession('created')
    store.sessions.push({id:'other',title:'Other',messages:[]})
    store.addPendingAttachment('same.png')
    store.addPendingAttachment('same.png')
    store.heldPrompts.set('chat', {text:'draft',workspace:'C:/isolated',imagePath:'held.png'})
    store.composeNotices.set('chat','review')
    store.currentSessionId = 'other'
    assert.equal(store.draftAttachments.length, 0)
    store.addPendingAttachment('same.png')
    store.removePendingAttachment('same.png')
    assert.equal(store.draftAttachments.length, 0)
    store.addPendingAttachment('second.png')
    store.currentSessionId = 'chat'
    assert.equal(store.draftAttachments.join(), 'same.png')
    await store.deleteSession('chat')
    assert.equal(store.heldPrompts.has('chat'), false)
    assert.equal(store.composeNotices.has('chat'), false)
    assert.equal(store.draftAttachments.join(), 'second.png')
    assert.equal(store.pendingAttachments.join(), 'second.png')
    console.log('PASS attachment isolation and deletion cleanup')
    return
  }
  if (mode === 'switch-create') {
    store.sessions.push({id:'other',title:'Another chat',messages:[]})
    let destination
    const first = store.sendMessage('project request', 'C:/isolated', {}, id => { destination = id })
    store.currentSessionId = 'other'
    await first
    assert.equal(destination, 'created')
    assert.equal(store.currentSessionId, 'other')
    assert.equal(store.currentSession.messages.length, 0)
    assert.equal(store.sessions.find(s => s.id === destination).messages[0].content, 'project request')
    console.log('PASS late session creation keeps selection and original destination')
    return
  }
  if (mode === 'switch-session') {
    store.sessions.push({ id: 'different', title: 'Other chat', messages: [] })
    const first = store.sendMessage('original')
    store.currentSessionId = 'different'
    store.addPendingAttachment('next.png')
    await store.loadSessions()
    assert.equal(store.currentSession.id, 'different')
    await first
    assert.equal(receivedSession, 'windows-thread')
    assert.equal(store.currentSession.messages.length, 0)
    assert.equal(messages[3].content, 'original')
    assert.equal(messages[3].metadata?.attachments, undefined)
    assert.equal(store.pendingAttachments.join(), 'next.png')
    console.log('PASS switched chat does not redirect in-flight send')
    return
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

  const send = store.sendMessage('hello', mode === 'reselect' ? 'C:/isolated' : undefined)
  if (mode === 'steering') {
    await new Promise(resolve => setImmediate(resolve))
    assert.equal(store.canSteer, true)
    store.sessions.push({id:'other',title:'Other',messages:[]})
    store.currentSessionId = 'other'
    assert.equal(store.canSteer, false)
    await store.steerActiveEngine('private draft')
    assert.deepEqual(steering, [])
    await store.deleteSession('chat')
    assert.deepEqual(deletions, [])
    await store.deleteSession('other')
    assert.deepEqual(deletions, [{sessionId:'other'}])
    assert.equal(store.currentSessionId, 'chat')
    await store.steerActiveEngine('correct destination')
    assert.deepEqual(steering, ['correct destination'])
    finishRun()
    await send
    assert.equal(store.activeSessionId, null)
    await store.deleteSession('chat')
    assert.deepEqual(deletions, [{sessionId:'other'},{sessionId:'chat'}])
    console.log('PASS steering and deletion isolation')
    return
  }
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
  if (mode === 'approval') {
    const late = lateConfirmation()
    assert.equal(store.pendingConfirmation, null, 'completed driver cannot enqueue another approval')
    assert.equal(await late, false)
  }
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
  const modes = ['attachment-isolation', 'steering', 'approval', 'handoff', 'switch-create', 'switch-session', 'resume', 'fresh', 'stop', 'error',
    'reselect', 'vanished', 'vanished-early', 'builtin', 'first-input',
    'refreshed', 'rebound', 'revoked', 'cancel', 'mutated', 'equivalent']
  for (const mode of modes) await run(mode)
})().catch(error => { console.error(error); process.exitCode = 1 })
