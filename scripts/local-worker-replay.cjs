// Offline replay for the M1 unified background-task entry (P1-02/P1-03).
//
// Exercises src/agent/hub/startTask.ts (preflight + frozen-engine launch over
// the real driver registry) and src/stores/agentPool.ts (pool scheduling,
// cancel/start race, persistence and reload recovery) with real Vue/Pinia,
// real hub drivers and a fully mocked procman IPC. No processes, no network,
// no model calls. Run: node scripts/local-worker-replay.cjs
//
// Covered scenarios:
//  1. builtin background launches through the builtin driver without any
//     probe evidence or engine substitution;
//  2. external Codex runs the restricted discussion launch with the frozen
//     engine and the user-supplied absolute cwd; missing/relative cwd fails
//     loudly (cwd-required) instead of starting; builtin credentials never
//     reach an external launch even when a caller mistakenly supplies them;
//  3. unavailable engines (needs_auth / tier B / invalid path / no discussion
//     mode) all fail with their specific reason, never falling back;
//  4. cancellation before the driver settles ends the task as aborted —
//     before start it never spawns a process, mid-run it tears the process
//     down and never surfaces as an engine failure;
//  5. pool persistence: completed history survives a simulated restart and
//     previously active tasks are restored as interrupted;
//  6. a user stop keeps the already-streamed text on the stopped row (A06
//     保留部分结果) — including a late driver rejection or a late completion,
//     which may add text but never flip the terminal state;
//  7. the /agent submit path (stores/agent.ts): a vanished selection fails
//     with engine-missing instead of silently running the builtin key, the
//     frozen dialog descriptor is scheduled regardless of later selection
//     changes, structural problems fail at submit (no doomed queue entry),
//     and a missing cwd still returns null for the dialog.

const assert = require('node:assert/strict')
const fs = require('node:fs')
const vm = require('node:vm')
const ts = require('typescript')
const { createPinia, setActivePinia } = require('pinia')

function load(file, mocks = {}) {
  const exports = {}
  vm.runInNewContext(
    ts.transpileModule(fs.readFileSync(file, 'utf8'), {
      compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
    }).outputText,
    {
      exports,
      require: name => mocks[name],
      console,
      setTimeout,
      clearTimeout,
      setInterval,
      clearInterval,
      crypto: require('node:crypto').webcrypto,
      AbortController,
    }
  )
  return exports
}

const tick = ms => new Promise(resolve => setTimeout(resolve, ms))

const diagnostics = load('src/agent/hub/agentError.ts', {})
const groupPolicy = load('src/agent/hub/drivers/groupPolicy.ts', {})
const paths = load('src/agent/hub/paths.ts', {})

/**
 * Load startTask.ts with the real registry and real external drivers over a
 * mocked procman. `ipc` controls the spawn/stdin/kill behavior per test.
 */
function loadStartTask(ipc) {
  const driverMocks = {}
  const driverFiles = ['claudeCode', 'codex', 'opencode', 'antigravity', 'pi', 'geminiCli']
  for (const name of driverFiles) {
    driverMocks['./' + name] = load(`src/agent/hub/drivers/${name}.ts`, {
      '../agentError': diagnostics,
      '../model': load('src/agent/hub/model.ts', {}),
      '../paths': paths,
      './groupPolicy': groupPolicy,
      './claudeCodeProtocol': load('src/agent/hub/drivers/claudeCodeProtocol.ts', {}),
      './codexProtocol': load('src/agent/hub/drivers/codexProtocol.ts', {}),
      './opencodeProtocol': load('src/agent/hub/drivers/opencodeProtocol.ts', {}),
      './antigravityProtocol': load('src/agent/hub/drivers/antigravityProtocol.ts', {}),
      './piProtocol': load('src/agent/hub/drivers/piProtocol.ts', {}),
      './geminiCliProtocol': load('src/agent/hub/drivers/geminiCliProtocol.ts', {}),
      '@tauri-apps/api/core': ipc(),
    })
  }
  return load('src/agent/hub/startTask.ts', {
    './registry': load('src/agent/hub/registry.ts', {
      './builtin': load('src/agent/hub/builtin.ts', {
        '@/agent/runAgent': {
          runAgent: async () => {
            throw new Error('replay: builtin runAgent must not stream here')
          },
        },
      }),
      './drivers/antigravity': driverMocks['./antigravity'],
      './drivers/claudeCode': driverMocks['./claudeCode'],
      './drivers/codex': driverMocks['./codex'],
      './drivers/geminiCli': driverMocks['./geminiCli'],
      './drivers/opencode': driverMocks['./opencode'],
      './drivers/pi': driverMocks['./pi'],
    }),
    './taskCapabilities': load('src/agent/hub/taskCapabilities.ts', {}),
    '@/agent/runAgent': {},
  })
}

function builtinEngine() {
  return {
    id: 'builtin',
    agentId: 'builtin',
    name: 'Jedi 内置',
    location: '',
    host: 'builtin',
    tier: 'builtin',
  }
}

function codexEngine(overrides = {}) {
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
      exe: 'C:\\Users\\test\\AppData\\Roaming\\npm\\codex.cmd',
      version: '0.171.0',
      status: 'ready',
      spawn: { kind: 'windows-cmd', exe: 'C:\\Users\\test\\AppData\\Roaming\\npm\\codex.cmd' },
    },
    ...overrides,
  }
}

function piEngine() {
  return {
    id: 'pi@linux',
    agentId: 'pi',
    name: 'pi',
    location: '本机',
    host: 'linux',
    tier: 'A',
    installation: { agentId: 'pi', host: 'linux', exe: '/usr/bin/pi', spawn: { kind: 'unix', exe: '/usr/bin/pi' } },
  }
}

/**
 * Codex app-server IPC: the MCP configuration probe (args start with '-c')
 * must exit 0 with a JSON list; the main app-server spawn (args start with
 * 'app-server') resolves with the canonical cwd. When replyRpc is set, JSON-RPC
 * requests receive an error reply so the driver settles immediately.
 */
function codexIpc(state, { replyRpc = false } = {}) {
  // The latest spawned channel (a plain instance; its `onmessage` own property
  // is assigned by the driver before the spawn call).
  let onEvent
  const emitLine = record => {
    if (onEvent?.onmessage) onEvent.onmessage({ type: 'line', line: JSON.stringify(record) })
  }
  const emitExit = code => {
    if (onEvent?.onmessage) onEvent.onmessage({ type: 'exit', code })
  }
  return {
    Channel: class {},
    invoke: async (cmd, args) => {
      if (cmd === 'agent_proc_spawn') {
        onEvent = args.onEvent
        if (args.args[0] === 'app-server') {
          state.mainSpawns++
          state.mainSpawnArgs = args
          return args.cwd
        }
        // MCP configuration probe: an empty server list, then a clean exit.
        emitLine([])
        emitExit(0)
        return null
      }
      if (cmd === 'agent_proc_stdin') {
        const request = JSON.parse(args.line)
        if (replyRpc && request.id) {
          emitLine({ id: request.id, error: { message: 'replay: rpc refused' } })
        }
        return
      }
      if (cmd === 'agent_proc_kill') {
        state.kills++
        return
      }
      return null
    },
  }
}

// ---------- Scenario 1+2: routing through startAgentTask ----------
async function testStartTaskRouting() {
  const state = { mainSpawns: 0, mainSpawnArgs: null, kills: 0 }
  const startTask = loadStartTask(() => codexIpc(state, { replyRpc: true }))

  // S1: builtin background — preflight passes without any probe evidence; the
  // builtin driver accepts the run with its own keyring contract.
  const builtinTask = await startTask.startAgentTask({
    engine: builtinEngine(),
    prompt: 'daily digest',
    sessionId: 's-builtin',
  })
  assert.equal(builtinTask.engineId, 'builtin')
  assert.equal(builtinTask.capabilities.usesJediKey, true)
  builtinTask.done.catch(() => {}) // the mocked runAgent refuses to stream
  builtinTask.abort() // must be safe even though the run already failed

  // S2: external Codex — the driver receives the discussion launch shape.
  const externalTask = await startTask.startAgentTask({
    engine: codexEngine(),
    prompt: 'summarize commits',
    sessionId: 's-codex',
    cwd: 'E:\\workspace\\sandbox',
  })
  assert.equal(externalTask.engineId, 'codex@windows')
  assert.equal(externalTask.capabilities.usesJediKey, false)
  await assert.rejects(
    externalTask.done,
    e => e instanceof startTask.StartTaskError && e.code === 'run-failed',
    'rpc refused settles the run without crashing'
  )
  assert.equal(state.mainSpawns, 1, 'exactly one app-server spawn')
  const spawnArgs = state.mainSpawnArgs.args
  assert.equal(spawnArgs[0], 'app-server')
  assert.ok(
    spawnArgs.join(' ').includes('sandbox_mode'),
    'discussion launch carries the native read-only sandbox config'
  )
  assert.equal(state.mainSpawnArgs.cwd, 'E:\\workspace\\sandbox')
  assert.ok(state.kills >= 1, 'settled runs tear their process down')
  console.log('PASS startTask routing (builtin no-key path + external frozen engine, discussion cwd)')

  // S2c: a caller mistakenly supplying builtin credentials beside an external
  // engine must not leak them into the external launch (A2 私钥转发).
  const leakyState = { mainSpawns: 0, mainSpawnArgs: null, kills: 0 }
  const startTaskLeak = loadStartTask(() => codexIpc(leakyState, { replyRpc: true }))
  const leakTask = await startTaskLeak.startAgentTask({
    engine: codexEngine(),
    prompt: 'no key forwarding',
    sessionId: 's-no-leak',
    cwd: 'E:\\workspace\\sandbox',
    builtin: { provider: 'openai', model: 'gpt-4o-mini', apiKey: 'sekrit-jedi-key' },
  })
  await assert.rejects(leakTask.done, () => true, 'external run settles without the builtin key')
  assert.ok(
    leakyState.mainSpawns === 1 &&
      !JSON.stringify(leakyState.mainSpawnArgs).includes('sekrit-jedi-key'),
    'builtin credentials never reach an external spawn'
  )
  console.log('PASS key boundary (builtin creds never forwarded to an external engine)')
}

// ---------- Scenario 2b: cwd shape ----------
async function testCwdRequired() {
  const state = { mainSpawns: 0, mainSpawnArgs: null, kills: 0 }
  const startTask = loadStartTask(() => codexIpc(state))
  for (const cwd of [undefined, '', 'workspace/sandbox', 'C:relative\\path']) {
    await assert.rejects(
      startTask.startAgentTask({
        engine: codexEngine(),
        prompt: 'x',
        sessionId: 's-cwd',
        cwd,
      }),
      e => e instanceof startTask.StartTaskError && e.code === 'cwd-required',
      `cwd ${JSON.stringify(cwd)} must be rejected preflight`
    )
  }
  assert.equal(state.mainSpawns, 0, 'cwd-required must refuse before any spawn')
  console.log('PASS cwd-required preflight (missing/relative directory never starts a run)')
}

// ---------- Scenario 3: unavailable engines fail with specific reasons ----------
async function testUnavailableEngines() {
  const state = { mainSpawns: 0, mainSpawnArgs: null, kills: 0 }
  const startTask = loadStartTask(() => codexIpc(state))
  const cwd = 'E:\\workspace\\sandbox'
  const cases = [
    [codexEngine({ installation: { ...codexEngine().installation, status: 'needs_auth' } }), 'auth-required', 'needs_auth blocks background runs'],
    [codexEngine({ tier: 'B', installation: undefined }), 'engine-unsupported', 'tier B blocks'],
    [codexEngine({ installation: { ...codexEngine().installation, status: 'invalid_path' } }), 'invalid-installation', 'invalid path blocks'],
    [piEngine(), 'mode-unsupported', 'driver without discussion mode blocks'],
  ]
  for (const [engine, code, label] of cases) {
    await assert.rejects(
      startTask.startAgentTask({ engine, prompt: 'x', sessionId: 's-unavail', cwd }),
      e => e instanceof startTask.StartTaskError && e.code === code,
      label
    )
  }
  assert.equal(state.mainSpawns, 0, 'unavailable engines never reach a driver spawn')
  console.log('PASS unavailable engines (auth/unsupported/invalid/mode) fail loudly, no substitute')
}

// ---------- Scenario 4: cancellation before start and mid-run ----------
async function testCancellation() {
  const state = { mainSpawns: 0, mainSpawnArgs: null, kills: 0 }
  const startTask = loadStartTask(() => codexIpc(state))
  const cwd = 'E:\\workspace\\sandbox'

  // Cancel before the app-server spawn: preflight passes, the MCP probe may
  // run, but the main process must never spawn and the task reads aborted.
  const controller = new AbortController()
  const preTask = startTask.startAgentTask({
    engine: codexEngine(),
    prompt: 'later',
    sessionId: 's-cancel-early',
    cwd,
    signal: controller.signal,
  })
  controller.abort()
  await assert.rejects(preTask, e => e instanceof startTask.StartTaskError && e.code === 'aborted')
  assert.equal(state.mainSpawns, 0, 'cancelled-before-start must not spawn app-server')

  // Mid-run cancel: abort tears the spawned process down and the task is
  // reported as aborted, not as an engine failure.
  const midController = new AbortController()
  const midTask = await startTask.startAgentTask({
    engine: codexEngine(),
    prompt: 'long work',
    sessionId: 's-cancel-mid',
    cwd,
    signal: midController.signal,
  })
  // Wait for the asynchronous MCP preflight before cancelling the live process.
  await new Promise(resolve => setImmediate(resolve))
  assert.equal(state.mainSpawns, 1)
  const midDone = assert.rejects(
    midTask.done,
    e => e instanceof startTask.StartTaskError && e.code === 'aborted'
  )
  midTask.abort()
  await midDone
  assert.ok(state.kills >= 1, 'abort tears down the spawned process tree')
  console.log('PASS cancellation before start (no spawn) and mid-run (aborted, process killed)')
}

// Shared store mocks for the pool / agent stores: real Vue/Pinia over an
// in-memory storage, no real IPC, no real keyring.
function poolStoreMocks(storage, getApiKey = async () => ({ key: 'replay-key' })) {
  return {
    vue: require('vue'),
    pinia: require('pinia'),
    '@/composables/useStorage': {
      useStorage: () => ({
        getItem: async key => storage.get(key) ?? null,
        setItem: async (key, value) => {
          storage.set(key, value)
        },
        removeItem: async key => {
          storage.delete(key)
        },
      }),
    },
    '@/agent/statsHooks': { withStatsHooks: hooks => hooks },
    './modelsDev': {
      useModelsDevStore: () => ({ selectedProviderId: 'openai', selectedModelId: 'gpt-4o-mini' }),
    },
    './providerConfig': {
      useProviderConfigStore: () => ({ getApiKey }),
    },
    './tools': { useToolsStore: () => ({ isAlwaysAllowed: () => false }) },
  }
}

// ---------- Scenario 5: pool schedule + storage persistence + recovery ----------
async function testPoolPersistence() {
  const storage = new Map()
  let keyReads = 0
  const storeMocks = poolStoreMocks(storage, async () => {
    keyReads++
    return null
  })
  const taskEntryMocks = controller => ({
    '@/agent/hub/startTask': {
      StartTaskError: class StartTaskError extends Error {
        constructor(code) {
          super(String(code))
          this.code = code
        }
      },
      startAgentTask: async () => {
        const done = new Promise((resolve, reject) => {
          controller.resolve = resolve
          controller.reject = reject
        })
        return { engineId: 'codex@windows', capabilities: {}, done, abort: () => controller.reject(new Error('aborted')) }
      },
    },
  })

  // Happy path: schedule a frozen codex task, complete it, check persistence.
  setActivePinia(createPinia())
  const finishA = {}
  const { useAgentPoolStore } = load('src/stores/agentPool.ts', {
    ...storeMocks,
    ...taskEntryMocks(finishA),
  })
  const pool = useAgentPoolStore()
  pool.schedule({
    id: 'task-1',
    description: 'codex daily',
    prompt: 'summarize',
    engine: codexEngine(),
    mode: 'discussion',
    cwd: 'E:\\workspace\\sandbox',
  })
  await tick(0)
  const running = pool.workers.find(w => w.id === 'task-1')
  assert.equal(running.status, 'running')
  assert.equal(running.engineId, 'codex@windows')
  assert.equal(running.executorName, 'Codex')
  finishA.resolve({ text: 'report body', reasoning: '', toolCount: 0, enabledToolNames: [] })
  await tick(10)
  assert.equal(running.status, 'completed')
  assert.equal(running.result, 'report body')
  assert.equal(keyReads, 0, 'external Codex task runs without querying the Jedi keyring')
  assert.ok(storage.get('agent-pool-history'), 'completed task persisted')

  // Reload recovery: a *running* task must come back interrupted, finished
  // history stays readable; recovery never relaunches anything.
  storage.set('agent-pool-history', [
    {
      id: 'task-2',
      description: 'interrupted work',
      status: 'running',
      engineId: 'codex@windows',
      executorName: 'Codex',
      mode: 'discussion',
      started_at: Date.now() - 1000,
    },
    {
      id: 'task-3',
      description: 'finished work',
      status: 'completed',
      result: 'kept',
      engineId: 'builtin',
      executorName: 'Jedi 内置',
    },
  ])
  setActivePinia(createPinia())
  const finishB = {}
  const reloaded = load('src/stores/agentPool.ts', {
    ...storeMocks,
    ...taskEntryMocks(finishB),
  }).useAgentPoolStore()
  await reloaded.loadPersisted()
  const interrupted = reloaded.workers.find(w => w.id === 'task-2')
  assert.ok(interrupted, 'active-at-restart task restored')
  assert.equal(interrupted.status, 'interrupted')
  assert.equal(interrupted.interrupted, true)
  const finished = reloaded.workers.find(w => w.id === 'task-3')
  assert.equal(finished.status, 'completed')
  assert.equal(finished.result, 'kept')

  // Cancel/start race: a user stop settles the row as stopped, and a late
  // engine completion cannot flip the terminal state back.
  setActivePinia(createPinia())
  const finishC = {}
  const race = load('src/stores/agentPool.ts', {
    ...storeMocks,
    ...taskEntryMocks(finishC),
  }).useAgentPoolStore()
  race.schedule({
    id: 'task-4',
    description: 'race',
    prompt: 'x',
    engine: codexEngine(),
    mode: 'discussion',
    cwd: 'E:\\workspace\\sandbox',
  })
  await tick(0)
  race.stop('task-4')
  assert.equal(race.workers.find(w => w.id === 'task-4').status, 'stopped')
  finishC.resolve({ text: 'late result', reasoning: '', toolCount: 0, enabledToolNames: [] })
  await tick(10)
  assert.equal(
    race.workers.find(w => w.id === 'task-4').status,
    'stopped',
    'late completion cannot overwrite a user stop'
  )
  console.log('PASS pool persistence, reload recovery (interrupted) and cancel/start race')
}

// ---------- Scenario 6: a user stop keeps the streamed text ----------
async function testPoolPartialText() {
  const storage = new Map()
  const storeMocks = poolStoreMocks(storage)
  const finish = {}
  let liveHooks = null
  class StartTaskError extends Error {
    constructor(code) {
      super(String(code))
      this.code = code
    }
  }
  const startTaskMock = {
    StartTaskError,
    startAgentTask: async options => {
      const done = new Promise((resolve, reject) => {
        finish.resolve = resolve
        finish.reject = reject
      })
      liveHooks = options.hooks
      return {
        engineId: 'codex@windows',
        capabilities: {},
        done,
        abort: () => finish.reject(new StartTaskError('aborted', 'cancelled')),
      }
    },
  }
  const loadPool = () =>
    load('src/stores/agentPool.ts', {
      ...storeMocks,
      '@/agent/hub/startTask': startTaskMock,
    }).useAgentPoolStore()
  const spec = (id, description) => ({
    id,
    description,
    prompt: 'x',
    engine: codexEngine(),
    mode: 'discussion',
    cwd: 'E:\\workspace\\sandbox',
  })

  // Stop mid-stream: the streamed text stays readable on the stopped row and
  // a late driver rejection removes neither the text nor the terminal state.
  setActivePinia(createPinia())
  const pool = loadPool()
  const id = pool.schedule(spec('task-pt1', 'stream'))
  await tick(0)
  assert.equal(pool.workers.find(w => w.id === id).status, 'running')
  liveHooks.onTextDelta({ fullContent: 'the usable partial answer' })
  pool.stop(id)
  const stopped = pool.workers.find(w => w.id === id)
  assert.equal(stopped.status, 'stopped')
  assert.equal(stopped.result, 'the usable partial answer', 'stop keeps the streamed text')
  liveHooks.onTextDelta({ fullContent: 'stale progress' })
  liveHooks.onToolStart({ toolName: 'stale tool' })
  assert.equal(stopped.progress, undefined, 'late driver events cannot reopen progress')
  finish.reject(new StartTaskError('aborted', 'late settle'))
  await tick(10)
  assert.equal(stopped.status, 'stopped', 'late rejection cannot flip the terminal state')
  assert.equal(stopped.result, 'the usable partial answer')

  // Stop before any output: no fabricated text.
  const id2 = pool.schedule(spec('task-pt2', 'silent'))
  await tick(0)
  pool.stop(id2)
  assert.equal(pool.workers.find(w => w.id === id2).result, undefined)
  finish.reject(new StartTaskError('aborted', 'late settle'))
  await tick(10)

  // A completion that races past a stop may upgrade the kept text; the status
  // still never flips back (迟到覆盖 forbidden for the state, not the text).
  const id3 = pool.schedule(spec('task-pt3', 'race'))
  await tick(0)
  liveHooks.onTextDelta({ fullContent: 'streamed partial' })
  pool.stop(id3)
  assert.equal(pool.workers.find(w => w.id === id3).result, 'streamed partial')
  finish.resolve({ text: 'full late text', reasoning: '', toolCount: 0, enabledToolNames: [] })
  await tick(10)
  const raced = pool.workers.find(w => w.id === id3)
  assert.equal(raced.status, 'stopped', 'late completion cannot flip a user stop')
  assert.equal(raced.result, 'full late text', 'late completion keeps its usable text')
  console.log('PASS partial-text preservation on stop (late rejection/completion keep text, state frozen)')
}

// ---------- Scenario 7: /agent submit routing in stores/agent.ts ----------
async function testAgentStoreSubmitRouting() {
  const storage = new Map()
  const storeMocks = poolStoreMocks(storage)
  const real = loadStartTask(() => codexIpc({ mainSpawns: 0, mainSpawnArgs: null, kills: 0 }))

  // Pool-side start is a controllable fake; submit-time preflight stays real,
  // so the store-level gating below is the production gate.
  const finish = {}
  const hybrid = Object.assign({}, real, {
    startAgentTask: async options => {
      const done = new Promise((resolve, reject) => {
        finish.resolve = resolve
        finish.reject = reject
      })
      finish.hooks = options.hooks
      return {
        engineId: options.engine.id,
        capabilities: {},
        done,
        abort: () => finish.reject(new real.StartTaskError('aborted', 'cancelled')),
      }
    },
  })

  const loadStores = hub => {
    const poolModule = load('src/stores/agentPool.ts', {
      ...storeMocks,
      '@/agent/hub/startTask': hybrid,
    })
    const agentModule = load('src/stores/agent.ts', {
      vue: require('vue'),
      pinia: require('pinia'),
      './agentHub': { useAgentHubStore: () => hub },
      './agentPool': { useAgentPoolStore: poolModule.useAgentPoolStore },
      '@/agent/hub/startTask': hybrid,
      '@/agent/hub/taskCapabilities': load('src/agent/hub/taskCapabilities.ts', {}),
    })
    return { poolModule, agentModule }
  }

  // a) The selected engine vanished (hub recovers to builtin): submit must
  //    fail with engine-missing instead of silently running the Jedi key.
  setActivePinia(createPinia())
  const vanished = loadStores({
    selectedEngineId: 'codex@windows',
    engines: [builtinEngine()],
    selectedEngine: builtinEngine(),
  })
  const vanishedAgent = vanished.agentModule.useAgentStore()
  const vanishedPool = vanished.poolModule.useAgentPoolStore()
  assert.throws(
    () => vanishedAgent.runWithPool('/agent work', 'work'),
    e => e instanceof real.StartTaskError && e.code === 'engine-missing',
    'vanished selection fails loudly'
  )
  assert.equal(vanishedPool.workers.length, 0, 'no implicit builtin fallback task')

  // b) Structural problems are preflighted at submit — nothing enters the
  //    queue just to fail again at start.
  setActivePinia(createPinia())
  const auth = loadStores({
    selectedEngineId: 'codex@windows',
    engines: [
      builtinEngine(),
      codexEngine({ installation: { ...codexEngine().installation, status: 'needs_auth' } }),
    ],
    selectedEngine: codexEngine({
      installation: { ...codexEngine().installation, status: 'needs_auth' },
    }),
  })
  assert.throws(
    () => auth.agentModule.useAgentStore().runWithPool('/agent x', 'x', 'E:\\workspace\\sandbox'),
    e => e instanceof real.StartTaskError && e.code === 'auth-required',
    'needs_auth engine is refused at submit'
  )
  assert.equal(auth.poolModule.useAgentPoolStore().workers.length, 0, 'no doomed queue entry')

  // c) The frozen dialog descriptor is scheduled even though the live
  //    selection changed meanwhile — no re-resolution, no substitution.
  setActivePinia(createPinia())
  const dialog = loadStores({
    selectedEngineId: 'builtin',
    engines: [builtinEngine()],
    selectedEngine: builtinEngine(),
  })
  const dialogAgent = dialog.agentModule.useAgentStore()
  const dialogPool = dialog.poolModule.useAgentPoolStore()
  const workerId = dialogAgent.runWithPool(
    '/agent report',
    'report',
    'E:\\workspace\\sandbox',
    codexEngine()
  )
  assert.ok(workerId, 'frozen dialog engine schedules')
  await tick(0)
  const row = dialogPool.workers.find(w => w.id === workerId)
  assert.equal(row.engineId, 'codex@windows')
  assert.equal(row.mode, 'discussion')
  finish.resolve({ text: 'done', reasoning: '', toolCount: 0, enabledToolNames: [] })
  await tick(10)
  assert.equal(row.status, 'completed')

  // d) Builtin selection keeps the builtin-background queue path.
  setActivePinia(createPinia())
  const builtinStores = loadStores({
    selectedEngineId: 'builtin',
    engines: [builtinEngine()],
    selectedEngine: builtinEngine(),
  })
  const builtinId = builtinStores.agentModule.useAgentStore().runWithPool('/agent digest', 'digest')
  assert.ok(builtinId, 'builtin task schedules without a cwd')
  await tick(0)
  const builtinRow = builtinStores.poolModule.useAgentPoolStore().workers.find(w => w.id === builtinId)
  assert.equal(builtinRow.engineId, 'builtin')
  assert.equal(builtinRow.mode, 'builtin-background')

  // e) External engine without a cwd still returns null for the dialog; the
  //    preflight cwd-required error never replaces that contract.
  setActivePinia(createPinia())
  const cwdless = loadStores({
    selectedEngineId: 'codex@windows',
    engines: [builtinEngine(), codexEngine()],
    selectedEngine: codexEngine(),
  })
  assert.equal(
    cwdless.agentModule.useAgentStore().runWithPool('/agent x', 'x'),
    null,
    'missing cwd yields null for the dialog'
  )
  assert.equal(cwdless.poolModule.useAgentPoolStore().workers.length, 0)
  console.log('PASS /agent submit routing (vanished engine, submit preflight, frozen dialog engine)')
}

;(async () => {
  await testStartTaskRouting()
  await testCwdRequired()
  await testUnavailableEngines()
  await testCancellation()
  await testPoolPersistence()
  await testPoolPartialText()
  await testAgentStoreSubmitRouting()
  console.log('\nALL LOCAL WORKER REPLAY CHECKS PASSED')
})().catch(e => {
  console.error(e)
  process.exitCode = 1
})
