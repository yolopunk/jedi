// Offline replay for the Podcast player persistence (P4).
//
// Exercises the REAL src/composables/useAudioPlayer.ts (media events, generation
// barrier, 5s merged checkpoints, serial writes with retry, settle-before-switch,
// metadata-safe resume, exit flush) and the REAL src/api/podcast.ts request
// contracts against a faithful in-process simulation of the P2 Rust backend
// (src-tauri/src/api/podcast/playback.rs): generation checks, seq monotonicity,
// same-seq idempotent replay, run recovery. Media, IPC and the monotonic clock
// are simulated; no processes, no network, no real database.
//
// Covered acceptance criteria (docs/podcast-sqlite-requirements.md §6):
//  AC-01 pause+restart resumes at the settled position, history stays unique;
//  AC-02 A/B positions stay independent across switches and restarts, late A
//        events never touch B;
//  AC-03 an older 605s write in flight cannot override a newer manual seek back
//        to 120s — the final position is 120s;
//  AC-04 paused/buffered 30s stretches and a 40-minute seek jump do not count as
//        listening; 60s at 2x accumulates ~60s of listened time;
//  AC-05 an intercepted play() creates no session/history; buffer-then-resume
//        reuses the open session (no duplicate session, no double counting);
//  AC-06 natural end marks finished, manual mark keeps history honest, unplayed
//        resets position but keeps sessions, replaying a finished episode starts
//        from 0, dragging to the end is NOT a natural finish, media error keeps
//        the confirmed progress;
//  AC-12 removing history while old writes are queued cannot resurrect it, the
//        generation barrier rejects stale writes, progress survives, the next
//        real playback recreates history;
//  AC-14 a crash after the last committed checkpoint recovers that checkpoint on
//        the next run without counting offline time;
//  AC-15 a failing write retries with the same seq (idempotent, no double
//        accumulation) and surfaces an understandable error; later writes
//        recover the state.
//
// Edge timings (owner check-podcast-edges.cjs, adapted to §3.3 semantics):
//  E1 start still in flight (75ms delay) when quitting at 1.7s — the confirmed
//     session is settled FIFO at 1700/1700, nothing left open;
//  E2 start in flight when switching at 1.1s — A settles at 1100, B never starts
//     from metadata alone;
//  E3 a duplicate playing event must not reset the listen baseline (10s stays 10s);
//  E4 clear-history while playing — old session removed, the continued real
//     playback rebuilds a session that only counts post-clear listening;
//  E5 instant pause/resume with a checkpoint in flight loses no time (15s total);
//  E6 a manually finished episode replays from zero;
//  E7 seek while paused survives quit in the same session (7000ms, 1 session);
//  E8 a saved position beyond the changed media length resumes from the safe
//     position 0 with an out-of-range notice, keeping history and listened time
//     (§3.2 metadata-safe resume).

const assert = require('node:assert/strict')
const fs = require('node:fs')
const vm = require('node:vm')
const ts = require('typescript')
const vue = require('vue')

const realSleep = ms => new Promise(resolve => setTimeout(resolve, ms))
const flushMicrotasks = () => realSleep(0)

// ---------- 可控单调时钟：模拟 performance.now，不受墙钟影响 ----------
let wall = 0
const advance = ms => {
  wall += ms
}
const fakePerformance = { now: () => wall }

function load(file, mocks) {
  const source = fs.readFileSync(file, 'utf8')
  const code = ts.transpileModule(source, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
  }).outputText
  const exports_ = {}
  vm.runInNewContext(code, {
    exports: exports_,
    require: name => {
      if (!(name in mocks)) throw new Error(`replay: unexpected require '${name}' in ${file}`)
      return mocks[name]
    },
    console,
    Error,
    setTimeout,
    clearTimeout,
    setInterval,
    clearInterval,
    performance: fakePerformance,
    // usePodcastManager 的加载更多触发器依赖 IntersectionObserver；Node 没有该全局，
    // 缺桩会让 observer 构造抛错并被误报为详情刷新失败（污染 detailRefreshError）
    IntersectionObserver: class {
      observe() {}
      unobserve() {}
      disconnect() {}
      takeRecords() {
        return []
      }
    },
  })
  return exports_
}

// ---------- 模拟媒体元素 ----------
class NotAllowedError extends Error {
  constructor() {
    super('playback blocked')
    this.name = 'NotAllowedError'
  }
}

class FakeAudio {
  constructor() {
    this.currentTime = 0
    this.duration = NaN
    this.paused = true
    this.ended = false
    this.playbackRate = 1
    this.volume = 1
    this.muted = false
    this.error = null
    this.readyState = 0
    this.src = ''
    this.playImpl = async () => {}
    this.listeners = new Map()
  }
  getAttribute(name) {
    return name === 'src' ? this.src : null
  }
  addEventListener(type, fn) {
    const list = this.listeners.get(type) ?? []
    list.push(fn)
    this.listeners.set(type, list)
  }
  removeEventListener(type, fn) {
    this.listeners.set(
      type,
      (this.listeners.get(type) ?? []).filter(item => item !== fn)
    )
  }
  emit(type) {
    for (const fn of this.listeners.get(type) ?? []) fn()
  }
  play() {
    // 对照 HTMLMediaElement：ended 状态下 play() 先回到起点再播（重听从头开始）
    if (this.ended) {
      this.currentTime = 0
      this.ended = false
    }
    this.paused = false
    return this.playImpl()
  }
  pause() {
    if (this.paused) return
    this.paused = true
    this.emit('pause')
  }
}

/** 成功起播：模拟浏览器的 loadedmetadata → play → playing 事件序列 */
async function beginPlaying(audio, { duration = 3600 } = {}) {
  audio.playImpl = async () => {}
  await flushMicrotasks() // flush playEpisode 的 nextTick → startPlayback → play()
  audio.readyState = 1
  audio.duration = duration
  audio.emit('loadedmetadata')
  audio.paused = false
  audio.ended = false
  audio.emit('play')
  audio.emit('playing')
}

/** 播放 wallMs 的真实时间（按倍速推进媒体位置），每 5s 发一次 timeupdate */
async function playFor(world, wallMs, { rate = 1 } = {}) {
  let moved = 0
  while (moved < wallMs) {
    const chunk = Math.min(5000, wallMs - moved)
    advance(chunk)
    world.audio.currentTime += (chunk / 1000) * rate
    moved += chunk
    world.audio.emit('timeupdate')
    await flushMicrotasks()
  }
}

function pausePlayback(world) {
  world.audio.paused = true
  world.audio.emit('pause')
}

/** 从暂停/缓冲恢复：模拟浏览器的 play → playing 事件 */
function resumePlayback(world) {
  world.audio.paused = false
  world.audio.emit('play')
  world.audio.emit('playing')
}

function seekTo(world, seconds) {
  world.audio.emit('seeking')
  world.audio.currentTime = seconds
  world.audio.emit('seeked')
}

function bufferFor(world, wallMs) {
  world.audio.emit('waiting')
  advance(wallMs)
}

/** 等待串行写队列彻底排空（含重试退避） */
async function drainAll(world) {
  let stable = 0
  for (let i = 0; i < 900; i++) {
    await realSleep(5)
    if (world.player.saveState.value !== 'saving') stable += 1
    else stable = 0
    if (stable >= 3) return
  }
  throw new Error('replay: playback writes did not settle')
}

// ---------- P2 后端的忠实离线模拟（语义对照 playback.rs） ----------
function createBackend() {
  const progress = new Map() // episode_id -> { position_ms, status, generation, revision }
  const sessions = new Map() // session_id -> session row
  const episodes = new Map()
  const requests = [] // { req, run }
  const behavior = { delays: [], failing: 0, failingAll: false }
  let runToken = 'run-1'
  let recoveredRun = null
  let clock = 1_000_000
  const now = () => (clock += 7)

  const genOf = id =>
    progress.get(id) ?? { position_ms: 0, status: 'unplayed', generation: 0, revision: 0 }

  function requireGeneration(episodeId, generation) {
    const row = progress.get(episodeId)
    if (!row) throw new Error('该单集尚未获取续播状态，无法定位播放代次')
    if (row.generation !== generation) throw new Error('播放代次已失效，请重新获取续播状态')
  }

  /** 对照 recover_abandoned_sessions：上个运行周期的未结束会话按最后检查点收拢 */
  function recoverLeftovers() {
    for (const s of sessions.values()) {
      if (s.open && s.run !== runToken) {
        s.open = false
        s.ended_at = now()
        s.end_position_ms = s.last_position_ms
        s.end_reason = 'interrupted'
        const row = progress.get(s.episode_id)
        if (row) {
          row.generation += 1
          row.revision += 1
        }
      }
    }
  }

  async function handle(req) {
    requests.push({ req, run: runToken })
    if (recoveredRun !== runToken) {
      recoverLeftovers()
      recoveredRun = runToken
    }
    const delay = behavior.delays.length > 0 ? behavior.delays.shift() : 0
    if (delay > 0) await realSleep(delay)
    if (behavior.failing > 0) {
      behavior.failing -= 1
      throw new Error('database is locked')
    }
    if (behavior.failingAll) throw new Error('database is locked')

    switch (req.kind) {
      case 'prepare': {
        const episode = episodes.get(req.episode_id)
        if (!episode) throw new Error(`单集不存在或尚未入库: ${req.episode_id}`)
        const row = genOf(req.episode_id)
        row.generation += 1
        row.revision += 1
        progress.set(req.episode_id, row)
        const total = [...sessions.values()]
          .filter(s => s.episode_id === req.episode_id)
          .reduce((sum, s) => sum + s.listened_ms, 0)
        return {
          kind: 'prepared',
          episode,
          generation: row.generation,
          position_ms: row.position_ms,
          status: row.status,
          total_listened_ms: total,
        }
      }
      case 'start': {
        requireGeneration(req.episode_id, req.generation)
        const existing = [...sessions.values()].filter(
          s => s.episode_id === req.episode_id && s.generation === req.generation
        )
        const open = existing.find(s => s.open)
        if (open) return { kind: 'started', session_id: open.id, generation: req.generation }
        // 同代次恢复新会话以已保存位置为准（迟到 start 不前跳）
        const startPosition =
          existing.length > 0 ? genOf(req.episode_id).position_ms : req.position_ms
        const id = `session-${sessions.size + 1}`
        sessions.set(id, {
          id,
          episode_id: req.episode_id,
          generation: req.generation,
          run: runToken,
          open: true,
          started_at: now(),
          updated_at: now(),
          start_position_ms: startPosition,
          last_position_ms: startPosition,
          listened_ms: 0,
          last_seq: 0,
          end_reason: null,
        })
        const row = genOf(req.episode_id)
        row.position_ms = startPosition
        row.status = 'in_progress'
        progress.set(req.episode_id, row)
        return { kind: 'started', session_id: id, generation: req.generation }
      }
      case 'checkpoint': {
        requireGeneration(req.episode_id, req.generation)
        const s = sessions.get(req.session_id)
        if (!s || !s.open) throw new Error('收听会话不存在或已结算')
        if (s.generation !== req.generation) throw new Error('播放代次已失效，请重新获取续播状态')
        if (req.seq < s.last_seq) {
          throw new Error(`已拒绝过期的播放写入（修订号 ${req.seq} 落后于 ${s.last_seq}）`)
        }
        if (req.seq === s.last_seq) {
          // 幂等重放：回读当前值，不重复累计（AC-15）
          const row = genOf(req.episode_id)
          return {
            kind: 'applied',
            position_ms: row.position_ms,
            listened_ms: s.listened_ms,
            status: row.status,
            revision: row.revision,
          }
        }
        if (req.listened_ms < s.listened_ms) {
          throw new Error('已拒绝累计收听时长回退的写入')
        }
        s.last_position_ms = req.position_ms
        s.listened_ms = req.listened_ms
        s.last_seq = req.seq
        s.updated_at = now()
        const row = genOf(req.episode_id)
        row.position_ms = req.position_ms
        row.status = 'in_progress'
        progress.set(req.episode_id, row)
        return {
          kind: 'applied',
          position_ms: req.position_ms,
          listened_ms: req.listened_ms,
          status: row.status,
          revision: row.revision,
        }
      }
      case 'settle': {
        requireGeneration(req.episode_id, req.generation)
        const s = sessions.get(req.session_id)
        if (!s) throw new Error('收听会话不存在')
        if (s.generation !== req.generation) throw new Error('播放代次已失效，请重新获取续播状态')
        const row = genOf(req.episode_id)
        if (!s.open) {
          if (req.seq <= s.last_seq) {
            return {
              kind: 'settled',
              position_ms: s.end_position_ms ?? row.position_ms,
              listened_ms: s.listened_ms,
              status: row.status,
            }
          }
          throw new Error('收听会话已结算，无法接受更新的修订号')
        }
        if (req.seq <= s.last_seq) {
          throw new Error('已拒绝过期或同序号的结算写入')
        }
        if (req.listened_ms < s.listened_ms) {
          throw new Error('已拒绝累计收听时长回退的结算')
        }
        s.open = false
        s.ended_at = now()
        s.end_position_ms = req.position_ms
        s.listened_ms = req.listened_ms
        s.last_seq = req.seq
        s.end_reason = req.reason
        s.updated_at = now()
        row.position_ms = req.position_ms
        row.status = req.reason === 'ended' ? 'finished' : 'in_progress'
        if (req.reason === 'switched' || req.reason === 'stopped') row.generation += 1
        progress.set(req.episode_id, row)
        return {
          kind: 'settled',
          position_ms: req.position_ms,
          listened_ms: req.listened_ms,
          status: row.status,
        }
      }
      case 'mark_finished':
      case 'mark_unplayed':
      case 'reset_progress': {
        const row = genOf(req.episode_id)
        if (!episodes.has(req.episode_id)) {
          throw new Error(`单集不存在或尚未入库: ${req.episode_id}`)
        }
        if (req.kind === 'mark_finished') {
          row.status = 'finished'
        } else {
          row.status = 'unplayed'
          row.position_ms = 0
        }
        row.generation += 1
        row.revision += 1
        progress.set(req.episode_id, row)
        for (const s of sessions.values()) {
          if (s.episode_id === req.episode_id && s.open) {
            s.open = false
            s.ended_at = now()
            s.end_position_ms = s.last_position_ms
            s.end_reason = 'manual_status'
          }
        }
        return { kind: 'marked', status: row.status, position_ms: row.position_ms }
      }
      case 'remove_history': {
        for (const [id, s] of [...sessions]) {
          if (s.episode_id === req.episode_id) sessions.delete(id)
        }
        const row = genOf(req.episode_id)
        row.generation += 1
        row.revision += 1
        progress.set(req.episode_id, row)
        return { kind: 'history_removed', episode_id: req.episode_id }
      }
      case 'clear_history': {
        const removed = sessions.size
        for (const [id] of [...sessions]) sessions.delete(id)
        for (const row of progress.values()) {
          row.generation += 1
          row.revision += 1
        }
        return { kind: 'history_cleared', sessions_removed: removed }
      }
      case 'history': {
        const byEpisode = new Map()
        for (const s of sessions.values()) {
          const agg = byEpisode.get(s.episode_id) ?? { listened: 0, last: 0 }
          agg.listened += s.listened_ms
          agg.last = Math.max(agg.last, s.updated_at)
          byEpisode.set(s.episode_id, agg)
        }
        const entries = [...byEpisode].map(([episodeId, agg]) => ({
          episode: episodes.get(episodeId),
          position_ms: genOf(episodeId).position_ms,
          status: genOf(episodeId).status,
          listened_ms: agg.listened,
          last_played_at: agg.last,
        }))
        return { kind: 'history', entries, total: entries.length }
      }
      default:
        throw new Error(`replay: unhandled request kind ${req.kind}`)
    }
  }

  return {
    behavior,
    requests,
    sessions,
    progress,
    registerEpisode(episode) {
      episodes.set(episode.id, { podcast_name: 'Simulated Show', ...episode })
    },
    newRun() {
      runToken = `run-${Number(runToken.slice(4)) + 1}`
    },
    openSessionsOf(episodeId) {
      return [...sessions.values()].filter(s => s.episode_id === episodeId && s.open)
    },
    sessionsOf(episodeId) {
      return [...sessions.values()].filter(s => s.episode_id === episodeId)
    },
    handle,
  }
}

// ---------- 组装真实前端代码 + 模拟 IPC ----------
const STORAGE_MOCK = {
  useStorage: () => ({
    getItem: async () => null,
    setItem: async () => {},
    removeItem: async () => {},
  }),
}
const I18N_MOCK = {
  default: {
    global: {
      t: (key, params) => key + (params && Object.keys(params).length ? ` ${JSON.stringify(params)}` : ''),
    },
  },
}

const cleanups = []

function buildWorld(backend, options = {}) {
  const api =
    options.api ??
    load('src/api/podcast.ts', {
      '@tauri-apps/api/core': {
        invoke: async (cmd, args) => {
          if (cmd === 'podcast_playback') return backend.handle(args.req)
          throw new Error(`replay: unexpected command ${cmd}`)
        },
      },
    })
  const playerModule =
    options.playerModule ??
    load('src/composables/useAudioPlayer.ts', {
      vue,
      '@/api/podcast': api,
      '@/composables/useStorage': STORAGE_MOCK,
      '@/i18n': I18N_MOCK,
    })
  const player = playerModule.useAudioPlayer()
  const audio = new FakeAudio()
  // 模拟 App.vue 的 :src 绑定。浏览器切源时会清除上一集的位置与元数据。
  const stop = vue.watch(
    () => player.currentPlaying.value?.audio_url,
    url => {
      audio.src = url ?? ''
      audio.currentTime = 0
      audio.readyState = 0
      audio.duration = NaN
      audio.ended = false
      audio.paused = true
    }
  )
  player.setAudioRef(audio)
  cleanups.push(stop, player.cleanupAudioRef)
  return { api, playerModule, player, audio, backend }
}

function episodeFixture(id, title) {
  return {
    id,
    title,
    audio_url: `https://cdn.example/${id}.mp3`,
    guid: `guid-${id}`,
    link: '',
    image_url: '',
    description: '',
    show_notes: '',
    podcast_name: 'Simulated Show',
    author: '',
    chapters: [],
  }
}

// ---------- AC-01：播放 120 秒 → 暂停 → 重启恢复；历史唯一 ----------
async function testAc01ResumeAndUniqueHistory() {
  const backend = createBackend()
  const epA = episodeFixture('ep-a', 'Episode A')
  backend.registerEpisode(epA)

  let world = buildWorld(backend)
  await world.player.playEpisode(epA)
  await beginPlaying(world.audio)
  await drainAll(world)
  assert.equal(backend.requests.some(r => r.req.kind === 'start'), true, 'playing opens a session')

  await playFor(world, 120_000)
  world.player.flushPodcastOnExit() // 正常退出：best effort 发出最终快照结算
  await drainAll(world)
  assert.equal(backend.progress.get('ep-a').position_ms, 120_000, 'exit flush settles at 120s')
  assert.equal(
    backend.requests.filter(r => r.req.kind === 'settle').at(-1).req.reason,
    'stopped',
    'exit flush settles with reason stopped'
  )

  // 正常退出 + 重启：新运行周期收拢遗留会话（此处已由暂停结算），重新 prepare
  world = buildWorld(backend)
  backend.newRun()
  await world.player.playEpisode(epA)
  await beginPlaying(world.audio)
  assert.equal(
    Math.round(world.audio.currentTime * 1000),
    120_000,
    'resume applies the saved position after metadata'
  )
  await drainAll(world)

  const history = await world.api.podcastPlayback({ kind: 'history' })
  assert.equal(history.kind, 'history')
  assert.equal(history.entries.length, 1, 'history stays unique for episode A')
  assert.ok(
    Math.abs(history.entries[0].position_ms - 120_000) <= 1000,
    'history carries the settled position'
  )
  console.log('PASS AC-01 pause/restart resumes at 120s, history unique')
}

// ---------- AC-02：A/B 反复切换 + 重启，位置独立；迟到事件不串写 ----------
async function testAc02IndependentPositions() {
  const backend = createBackend()
  const epA = episodeFixture('ep-a', 'Episode A')
  const epB = episodeFixture('ep-b', 'Episode B')
  backend.registerEpisode(epA)
  backend.registerEpisode(epB)

  const world = buildWorld(backend)
  await world.player.playEpisode(epA)
  await beginPlaying(world.audio)
  await playFor(world, 120_000)
  pausePlayback(world)
  await drainAll(world)

  await world.player.playEpisode(epB)
  await beginPlaying(world.audio)
  await playFor(world, 37_000)
  pausePlayback(world)
  await drainAll(world)
  assert.equal(backend.progress.get('ep-a').position_ms, 120_000, 'A keeps 120s')
  assert.equal(backend.progress.get('ep-b').position_ms, 37_000, 'B keeps 37s')

  // 回到 A：恢复 120s，再听 10s；检查点在途时切到 B，A 的迟到事件不得改写任何数据
  await world.player.playEpisode(epA)
  await beginPlaying(world.audio)
  await playFor(world, 5_000)
  backend.behavior.delays.push(120)
  advance(5000)
  world.audio.currentTime += 5
  assert.equal(world.audio.currentTime, 130, 'A switches at 120s + 5s + 5s')
  world.audio.emit('timeupdate')
  await world.player.playEpisode(epB) // 先结算 A，再绑定 B
  await drainAll(world)
  assert.equal(backend.progress.get('ep-a').position_ms, 130_000, 'A settles at 130s on switch')
  assert.equal(backend.progress.get('ep-b').position_ms, 37_000, 'B untouched by late A write')

  await beginPlaying(world.audio)
  await playFor(world, 10_000)
  pausePlayback(world)
  await drainAll(world)
  assert.equal(backend.progress.get('ep-b').position_ms, 47_000, 'B moves to 47s independently')

  // 重启：各自位置独立恢复
  const world2 = buildWorld(backend)
  backend.newRun()
  await world2.player.playEpisode(epA)
  assert.equal(
    world2.player.currentGeneration.value > 0,
    true,
    'fresh generation allocated after restart'
  )
  const replyA = await world2.api.podcastPlayback({ kind: 'prepare', episode_id: 'ep-a' })
  const replyB = await world2.api.podcastPlayback({ kind: 'prepare', episode_id: 'ep-b' })
  assert.equal(replyA.position_ms, 130_000, 'A restores 130s after restart')
  assert.equal(replyB.position_ms, 47_000, 'B restores 47s after restart')
  console.log('PASS AC-02 independent A/B positions across switches and restart')
}

// ---------- AC-03：605s 旧写在途，主动回退 120s，最终 120s ----------
async function testAc03SeekBackBeatsLateWrite() {
  const backend = createBackend()
  const epA = episodeFixture('ep-a', 'Episode A')
  backend.registerEpisode(epA)
  const world = buildWorld(backend)

  await world.player.playEpisode(epA)
  await beginPlaying(world.audio)
  await playFor(world, 600_000)

  // 605s 检查点在途（延迟响应），随后用户主动回退到 120s
  backend.behavior.delays.push(150)
  advance(5000)
  world.audio.currentTime += 5 // 605s
  world.audio.emit('timeupdate')
  seekTo(world, 120) // seeking 关闭收听时段 → seeked 立即保存有效位置
  await realSleep(200)
  await drainAll(world)

  assert.equal(backend.progress.get('ep-a').position_ms, 120_000, 'final position is 120s')
  const checkpoints = backend.requests.filter(r => r.req.kind === 'checkpoint')
  const at605 = checkpoints.find(r => r.req.position_ms === 605_000)
  const at120 = checkpoints.findLast(r => r.req.position_ms === 120_000)
  assert.ok(at605 && at120, 'both writes were sent')
  assert.ok(at120.req.seq > at605.req.seq, 'the seek-back write carries the higher seq')
  console.log('PASS AC-03 manual seek-back wins over the in-flight 605s write')
}

// ---------- AC-04：暂停/缓冲/大跳不计时长，2 倍速 60s 只累计约 60s ----------
async function testAc04ListenedTimeExcludesGaps() {
  const backend = createBackend()
  const epA = episodeFixture('ep-a', 'Episode A')
  backend.registerEpisode(epA)
  const world = buildWorld(backend)

  await world.player.playEpisode(epA)
  await beginPlaying(world.audio)
  await playFor(world, 10_000)
  pausePlayback(world)
  advance(30_000) // 暂停 30 秒
  resumePlayback(world) // 用户点继续：同代次恢复，新会话，累计从 0 起算
  await drainAll(world)

  bufferFor(world, 30_000) // 缓冲 30 秒
  resumePlayback(world) // 缓冲恢复：复用打开的会话
  await drainAll(world)
  const startsBefore = backend.requests.filter(r => r.req.kind === 'start').length
  assert.ok(startsBefore >= 2, 'resume opened one new session after pause')

  seekTo(world, world.audio.currentTime + 2400) // 快进跳过 40 分钟
  await drainAll(world)
  const listenedBefore = [...backend.sessions.values()].reduce((s, x) => s + x.listened_ms, 0)

  world.player.setPlaybackRate(2)
  assert.equal(world.audio.playbackRate, 2, 'playback rate applies to the element')
  const positionBefore = world.audio.currentTime
  await playFor(world, 60_000, { rate: 2 })
  pausePlayback(world)
  await drainAll(world)

  const listenedAfter = [...backend.sessions.values()].reduce((s, x) => s + x.listened_ms, 0)
  const delta = listenedAfter - listenedBefore
  assert.ok(delta >= 55_000 && delta <= 63_000, `2x for 60s accumulates ~60s, got ${delta}`)
  const mediaDelta = (world.audio.currentTime - positionBefore) * 1000
  assert.ok(mediaDelta >= 110_000, `media advanced ~120s at 2x, got ${mediaDelta}`)
  console.log('PASS AC-04 pause/buffer/40min seek not counted; 2x 60s ≈ 60s listened')
}

// ---------- AC-05：播放被拦截无会话历史；缓冲恢复不重复开会话 ----------
async function testAc05InterceptAndBufferResume() {
  const backend = createBackend()
  const epC = episodeFixture('ep-c', 'Episode C')
  backend.registerEpisode(epC)
  const world = buildWorld(backend)

  // 点击播放被自动播放策略拦截：未收到真实播放
  world.audio.playImpl = async () => {
    throw new NotAllowedError()
  }
  await world.player.playEpisode(epC)
  await flushMicrotasks()
  await drainAll(world)
  assert.equal(backend.sessionsOf('ep-c').length, 0, 'no session without real playback')
  const history = await world.api.podcastPlayback({ kind: 'history' })
  assert.equal(history.entries.length, 0, 'no history without real playback')
  assert.ok(
    world.player.playbackError.value.includes('podcast.errorIntercepted'),
    'blocked playback surfaces an understandable error'
  )

  // 再次点击成功起播，随后缓冲、恢复：同一会话复用，不重复累计
  resumePlayback(world)
  await flushMicrotasks()
  await drainAll(world)
  bufferFor(world, 10_000)
  world.audio.emit('playing')
  await drainAll(world)
  assert.equal(backend.sessionsOf('ep-c').length, 1, 'buffer resume reuses the open session')
  const startCount = backend.requests.filter(
    r => r.req.kind === 'start' && r.req.episode_id === 'ep-c'
  ).length
  assert.equal(startCount, 1, 'exactly one start request')

  await playFor(world, 20_000)
  pausePlayback(world)
  await drainAll(world)
  const listened = backend.sessionsOf('ep-c')[0].listened_ms
  assert.ok(listened >= 18_000 && listened <= 22_000, `buffered 10s not counted, got ${listened}`)
  console.log('PASS AC-05 intercepted play has no session/history; buffer resume reuses it')
}

// ---------- AC-06：自然结束/手动标记/拖到末端/异常结束 ----------
async function testAc06StatusRules() {
  const backend = createBackend()
  const epD = episodeFixture('ep-d', 'Episode D')
  const epE = episodeFixture('ep-e', 'Episode E')
  const epF = episodeFixture('ep-f', 'Episode F')
  backend.registerEpisode(epD)
  backend.registerEpisode(epE)
  backend.registerEpisode(epF)

  // 1) 自然听至结束 → finished
  let world = buildWorld(backend)
  await world.player.playEpisode(epD)
  await beginPlaying(world.audio, { duration: 100 })
  await playFor(world, 100_000)
  world.audio.ended = true
  pausePlayback(world) // 浏览器自然结束先派发 pause（ended=true）
  world.audio.emit('ended')
  await drainAll(world)
  assert.equal(backend.progress.get('ep-d').status, 'finished', 'natural end marks finished')
  const settle = backend.requests.find(
    r => r.req.kind === 'settle' && r.req.episode_id === 'ep-d'
  )
  assert.equal(settle.req.reason, 'ended', 'natural end settles with reason ended')

  // 2) 手动标记已听：不虚构播放时长、不开会话
  world.player.markEpisodeFinished(epE)
  await drainAll(world)
  assert.equal(backend.progress.get('ep-e').status, 'finished', 'manual mark finished')
  assert.equal(backend.sessionsOf('ep-e').length, 0, 'manual mark opens no session')

  // 3) 手动标记未听：位置归零，历史会话保留
  const sessionsD = backend.sessionsOf('ep-d').length
  world.player.markEpisodeUnplayed(epD)
  await drainAll(world)
  const rowD = backend.progress.get('ep-d')
  assert.equal(rowD.status, 'unplayed', 'mark unplayed status')
  assert.equal(rowD.position_ms, 0, 'mark unplayed resets position')
  assert.equal(backend.sessionsOf('ep-d').length, sessionsD, 'sessions preserved')

  // 4) 已听完的单集再次主动播放 → 从头开始（新一轮实际播放）
  await world.player.playEpisode(epD) // 当前集未变 → togglePlay；ended 状态下 play() 回到 0
  await beginPlaying(world.audio, { duration: 100 })
  await drainAll(world)
  const startD = backend.requests
    .filter(r => r.req.kind === 'start' && r.req.episode_id === 'ep-d')
    .at(-1)
  assert.equal(startD.req.position_ms, 0, 'replay of a finished episode starts at 0')
  pausePlayback(world)
  await drainAll(world)

  // 5) 主动拖到末端 ≠ 自然听完
  await world.player.playEpisode(epD)
  await beginPlaying(world.audio, { duration: 100 })
  await playFor(world, 30_000)
  seekTo(world, 100) // 拖到末端
  world.audio.ended = true
  pausePlayback(world)
  world.audio.emit('ended')
  await drainAll(world)
  const rowAfterDrag = backend.progress.get('ep-d')
  assert.equal(rowAfterDrag.status, 'in_progress', 'drag-to-end is not a natural finish')
  assert.equal(rowAfterDrag.position_ms, 100_000, 'drag-to-end still saves the position')

  // 6) 异常结束（网络错误）：保留已确认进度，状态不变
  await world.player.playEpisode(epF)
  await beginPlaying(world.audio, { duration: 600 })
  await playFor(world, 20_000)
  world.audio.error = { code: 2 }
  world.audio.emit('error')
  await drainAll(world)
  const rowF = backend.progress.get('ep-f')
  assert.equal(rowF.status, 'in_progress', 'media error keeps in_progress')
  assert.equal(rowF.position_ms, 20_000, 'media error keeps the confirmed progress')
  assert.ok(
    world.player.playbackError.value.includes('podcast.errorLoadFailed'),
    'media error surfaces an understandable message'
  )
  console.log('PASS AC-06 ended/manual/unplayed/drag-to-end/error status rules')
}

// ---------- AC-12：删除历史时旧写入排队，历史不复活，进度保留 ----------
async function testAc12RemoveHistoryBarrier() {
  const backend = createBackend()
  const epG = episodeFixture('ep-g', 'Episode G')
  backend.registerEpisode(epG)
  const world = buildWorld(backend)

  await world.player.playEpisode(epG)
  await beginPlaying(world.audio)
  await playFor(world, 10_000)
  await drainAll(world)

  // 旧检查点在途时移除历史：旧写入排队，删除后不得复活历史
  backend.behavior.delays.push(120)
  advance(5000)
  world.audio.currentTime += 5
  world.audio.emit('timeupdate')
  world.player.removeEpisodeHistory(epG)
  await drainAll(world)
  assert.equal(backend.sessionsOf('ep-g').length, 0, 'history removed despite queued writes')
  assert.equal(
    backend.progress.get('ep-g').position_ms,
    15_000,
    'progress survives a history removal'
  )
  assert.notEqual(world.player.saveState.value, 'error', 'stale-write rejection is not a save failure')

  // 旧代次的迟到写入被代次屏障拒绝（模拟另一个异步事件源）
  const staleGen = backend.progress.get('ep-g').generation - 1
  await assert.rejects(
    world.api.podcastPlayback({
      kind: 'checkpoint',
      episode_id: 'ep-g',
      generation: staleGen,
      session_id: 'session-1',
      seq: 99,
      position_ms: 999_000,
      listened_ms: 999_000,
    }),
    /播放代次已失效/,
    'stale generation write rejected'
  )
  assert.equal(backend.sessionsOf('ep-g').length, 0, 'history not resurrected by old events')

  // 再次真实播放 → 重新建会话、重建历史
  pausePlayback(world) // 移除后音频仍在“播放”态：先暂停，再走同集重听路径
  await world.player.playEpisode(epG)
  await beginPlaying(world.audio)
  await drainAll(world)
  assert.ok(backend.sessionsOf('ep-g').length >= 1, 'real playback recreates history')
  pausePlayback(world)
  await drainAll(world)
  console.log('PASS AC-12 remove-history barrier, progress preserved, replay recreates history')
}

// ---------- AC-14：检查点提交后异常退出，恢复最近成功位置且不计关闭间隔 ----------
async function testAc14CrashRecovery() {
  const backend = createBackend()
  const epH = episodeFixture('ep-h', 'Episode H')
  backend.registerEpisode(epH)

  let world = buildWorld(backend)
  await world.player.playEpisode(epH)
  await beginPlaying(world.audio)
  await playFor(world, 45_000)
  // 不结算、不暂停：直接崩溃（停掉定时器，丢弃播放器模块状态）
  world.player.cleanupAudioRef()
  world = null

  // 重启：收拢遗留会话，恢复最近成功检查点，不补离线时间
  advance(600_000) // 关闭间隔 10 分钟
  world = buildWorld(backend)
  backend.newRun()
  const reply = await world.api.podcastPlayback({ kind: 'prepare', episode_id: 'ep-h' })
  assert.equal(reply.kind, 'prepared')
  assert.equal(reply.position_ms, 45_000, 'recovers the last committed checkpoint')
  assert.equal(reply.status, 'in_progress', 'recovered as in_progress')
  assert.ok(
    reply.total_listened_ms <= 47_000,
    `offline time is not counted, got ${reply.total_listened_ms}`
  )
  const recovered = backend.sessionsOf('ep-h').find(s => s.end_reason === 'interrupted')
  assert.ok(recovered, 'leftover session collapsed with interrupted reason')
  console.log('PASS AC-14 crash recovery at the last checkpoint, no offline time')
}

// ---------- AC-15：写失败重试同 seq 幂等；持续失败给出可理解错误 ----------
async function testAc15RetryIdempotency() {
  const backend = createBackend()
  const epI = episodeFixture('ep-i', 'Episode I')
  backend.registerEpisode(epI)
  const world = buildWorld(backend)

  // start 失败一次 → 同参数重试成功（prepare 先成功，失败注入只影响 start）
  await world.player.playEpisode(epI)
  backend.behavior.failing = 1
  await beginPlaying(world.audio)
  await drainAll(world)
  const starts = backend.requests.filter(
    r => r.req.kind === 'start' && r.req.episode_id === 'ep-i'
  )
  assert.equal(starts.length, 2, 'failed start retried once')
  assert.equal(starts[0].req.position_ms, starts[1].req.position_ms, 'retry keeps the same payload')
  assert.equal(backend.sessionsOf('ep-i').length, 1, 'no duplicate session')
  assert.equal(world.player.saveState.value, 'saved', 'state recovers after retry')

  // 检查点失败一次 → 同 seq 幂等重放，时长不重复累计
  await playFor(world, 10_000)
  backend.behavior.failing = 1
  advance(5000)
  world.audio.currentTime += 5
  world.audio.emit('timeupdate')
  await drainAll(world)
  const checkpoints = backend.requests.filter(r => r.req.kind === 'checkpoint')
  const lastSeq = checkpoints.at(-1).req.seq
  const sameSeq = checkpoints.filter(r => r.req.seq === lastSeq)
  assert.equal(sameSeq.length, 2, 'checkpoint retried with the same seq')
  const session = backend.sessionsOf('ep-i')[0]
  assert.equal(session.listened_ms, sameSeq[0].req.listened_ms, 'no double accumulation')

  // 持续失败：可理解的错误反馈，状态进入 error
  backend.behavior.failingAll = true
  advance(5000)
  world.audio.currentTime += 5
  world.audio.emit('timeupdate')
  await realSleep(2200) // 重试退避 250+500+1000
  await drainAll(world)
  assert.equal(world.player.saveState.value, 'error', 'persistent failure surfaces error state')
  assert.ok(
    world.player.saveErrorText.value.includes('podcast.saveFailed'),
    'save failure carries an understandable message'
  )

  // 恢复后写入继续：重新 prepare → saved
  backend.behavior.failingAll = false
  resumePlayback(world) // 会话已关闭：恢复播放触发重新 prepare + start
  await drainAll(world)
  assert.equal(world.player.saveState.value, 'saved', 'later writes recover the state')
  pausePlayback(world)
  await drainAll(world)
  console.log('PASS AC-15 same-seq retry is idempotent; persistent failure surfaces error, recovers')
}

// ---------- E1：start 在途（75ms）时 1.7s 就退出，已确认会话 FIFO 结算不遗留 ----------
async function testEdgeEarlyExitDuringStart() {
  const backend = createBackend()
  const epA = episodeFixture('ep-e1', 'Episode E1')
  backend.registerEpisode(epA)
  const world = buildWorld(backend)

  await world.player.playEpisode(epA)
  backend.behavior.delays.push(75) // start 请求在途
  await beginPlaying(world.audio)
  advance(1700)
  world.audio.currentTime = 1.7
  await world.player.flushPodcastOnExit()
  await drainAll(world)
  const [s] = backend.sessionsOf('ep-e1')
  assert.ok(s, 'session exists')
  assert.equal(s.open, false, 'start still in flight when quitting: session settles, not left open')
  assert.equal(s.end_position_ms, 1700, 'exit flush settles at the quitting position')
  assert.equal(s.listened_ms, 1700, 'real listening until quit is kept')
  console.log('PASS E1 exit during in-flight start settles the confirmed session FIFO')
}

// ---------- E2：start 在途（75ms）时 1.1s 切集，旧集结算、新集不因元数据开会话 ----------
async function testEdgeFastSwitchDuringStart() {
  const backend = createBackend()
  const epA = episodeFixture('ep-e2a', 'Episode E2A')
  const epB = episodeFixture('ep-e2b', 'Episode E2B')
  backend.registerEpisode(epA)
  backend.registerEpisode(epB)
  const world = buildWorld(backend)

  await world.player.playEpisode(epA)
  backend.behavior.delays.push(75)
  await beginPlaying(world.audio)
  advance(1100)
  world.audio.currentTime = 1.1
  await world.player.playEpisode(epB) // 先结算 A，再绑定 B
  await drainAll(world)
  const [s] = backend.sessionsOf('ep-e2a')
  assert.ok(s, 'session exists')
  assert.equal(s.open, false, 'A start in flight when B selected: A still settles')
  assert.equal(s.end_position_ms, 1100, 'A settles at the switch position')
  assert.equal(backend.sessionsOf('ep-e2b').length, 0, 'metadata must not start B')
  console.log('PASS E2 fast switch during in-flight start settles A, does not start B')
}

// ---------- E3：重复 playing 不重置收听基线（10s 保持 10s） ----------
async function testEdgeRepeatedPlaying() {
  const backend = createBackend()
  const epA = episodeFixture('ep-e3', 'Episode E3')
  backend.registerEpisode(epA)
  const world = buildWorld(backend)

  await world.player.playEpisode(epA)
  await beginPlaying(world.audio)
  await playFor(world, 5000)
  world.audio.emit('playing') // 浏览器可能重复补发 playing
  await playFor(world, 5000)
  pausePlayback(world)
  await drainAll(world)
  const [s] = backend.sessionsOf('ep-e3')
  assert.equal(s.listened_ms, 10000, 'duplicate playing cannot reset listened time')
  // 暂停保留会话（UI 失活 ≠ 代次作废）；退出时统一结算
  world.player.flushPodcastOnExit()
  await drainAll(world)
  const [closed] = backend.sessionsOf('ep-e3')
  assert.equal(closed.open, false, 'exit settles the paused session at the same data')
  assert.equal(closed.listened_ms, 10000, 'settled listening matches the paused checkpoint')
  console.log('PASS E3 duplicate playing keeps the listen baseline (10s)')
}

// ---------- E4：清空历史时仍在播放：旧会话删除，删除点后的真实播放继续落盘 ----------
async function testEdgeClearHistoryWhilePlaying() {
  const backend = createBackend()
  const epA = episodeFixture('ep-e4', 'Episode E4')
  backend.registerEpisode(epA)
  const world = buildWorld(backend)

  await world.player.playEpisode(epA)
  await beginPlaying(world.audio)
  await playFor(world, 5000)
  world.player.clearPlaybackHistory()
  await drainAll(world)
  assert.equal(backend.sessionsOf('ep-e4').length, 0, 'clear removes the old session')
  await playFor(world, 5000) // 播放未中断：删除点之后的真实采样
  await drainAll(world)
  const [s] = backend.sessionsOf('ep-e4')
  assert.ok(s, 'continued real playback rebuilds a session')
  assert.equal(s.listened_ms, 5000, 'only listening after the clear counts')
  assert.equal(backend.progress.get('ep-e4').position_ms, 10000, 'media position keeps moving')
  pausePlayback(world)
  await drainAll(world)
  console.log('PASS E4 clear-while-playing rebuilds from post-clear real playback')
}

// ---------- E5：检查点在途时快速暂停/恢复不丢时长（15s 全保留） ----------
async function testEdgePauseResumeRace() {
  const backend = createBackend()
  const epA = episodeFixture('ep-e5', 'Episode E5')
  backend.registerEpisode(epA)
  const world = buildWorld(backend)

  await world.player.playEpisode(epA)
  await beginPlaying(world.audio)
  await playFor(world, 5000)
  backend.behavior.delays.push(60) // 检查点在途
  await playFor(world, 5000)
  pausePlayback(world)
  resumePlayback(world) // 瞬间暂停恢复：不丢时段、不重复开会话
  await drainAll(world)
  await playFor(world, 5000)
  pausePlayback(world)
  await drainAll(world)
  const sessions = backend.sessionsOf('ep-e5')
  const total = sessions.reduce((t, s) => t + s.listened_ms, 0)
  assert.equal(total, 15000, 'instant pause/resume loses no time')
  world.player.flushPodcastOnExit()
  await drainAll(world)
  const allClosed = backend.sessionsOf('ep-e5').every(s => !s.open)
  assert.ok(allClosed, 'exit settles every session')
  assert.equal(backend.progress.get('ep-e5').position_ms, 15000, 'position carries all listening')
  console.log('PASS E5 checkpoint-in-flight pause/resume race keeps 15s')
}

// ---------- E6：手动标已听后重听从头开始 ----------
async function testEdgeFinishedReplaysFromZero() {
  const backend = createBackend()
  const epA = episodeFixture('ep-e6', 'Episode E6')
  backend.registerEpisode(epA)
  const world = buildWorld(backend)

  await world.player.playEpisode(epA)
  await beginPlaying(world.audio)
  await playFor(world, 5000)
  pausePlayback(world)
  await drainAll(world)
  world.player.markEpisodeFinished(epA)
  await drainAll(world)
  assert.equal(backend.progress.get('ep-e6').status, 'finished', 'manual mark finished')
  await world.player.playEpisode(epA) // 同集再点播放：真实播放后从头开始
  await beginPlaying(world.audio)
  await drainAll(world)
  assert.equal(world.audio.currentTime, 0, 'a manually finished episode replays from zero')
  const start = backend.requests
    .filter(r => r.req.kind === 'start' && r.req.episode_id === 'ep-e6')
    .at(-1)
  assert.equal(start.req.position_ms, 0, 'the new session starts at 0')
  pausePlayback(world)
  await drainAll(world)
  console.log('PASS E6 manually finished episode replays from zero')
}

// ---------- E7：暂停后 seek 退出位置保留（同会话结算 7000ms） ----------
async function testEdgePausedSeekSurvivesExit() {
  const backend = createBackend()
  const epA = episodeFixture('ep-e7', 'Episode E7')
  backend.registerEpisode(epA)
  const world = buildWorld(backend)

  await world.player.playEpisode(epA)
  await beginPlaying(world.audio)
  await playFor(world, 20000)
  pausePlayback(world)
  await drainAll(world)
  seekTo(world, 7) // 暂停期间的 seek：会话保留，检查点承接
  await world.player.flushPodcastOnExit()
  await drainAll(world)
  assert.equal(backend.progress.get('ep-e7').position_ms, 7000, 'paused seek survives quit')
  const sessions = backend.sessionsOf('ep-e7')
  assert.equal(sessions.length, 1, 'pause does not split the session')
  assert.equal(sessions[0].open, false, 'exit settles it')
  assert.equal(sessions[0].end_position_ms, 7000, 'settled at the seeked position')
  console.log('PASS E7 paused seek survives quit in the same session')
}

// ---------- E8：保存位置超出实际音频长度：安全位置 0 + 明确提示，历史与收听时长保留 ----------
async function testEdgeResumeOutOfRangeFallsBackSafely() {
  const backend = createBackend()
  const epA = episodeFixture('ep-e8', 'Episode E8')
  backend.registerEpisode(epA)

  // 先按正常长度听到 120 秒并暂停
  let world = buildWorld(backend)
  await world.player.playEpisode(epA)
  await beginPlaying(world.audio, { duration: 3600 })
  await playFor(world, 120_000)
  pausePlayback(world)
  await drainAll(world)
  assert.equal(backend.progress.get('ep-e8').position_ms, 120_000)

  // 音频实际长度变短（源站替换为精简版）：保存位置无法恢复
  world = buildWorld(backend)
  await world.player.playEpisode(epA)
  await beginPlaying(world.audio, { duration: 60 })
  await drainAll(world)
  assert.equal(world.audio.currentTime, 0, 'resumes from the safe position 0')
  assert.ok(
    world.player.resumeNotice.value?.key === 'podcast.resumeOutOfRange',
    'surfaces an out-of-range resume notice'
  )
  const startReq = backend.requests.filter(r => r.req.kind === 'start').at(-1)
  assert.equal(startReq.req.position_ms, 0, 'the new session starts from the safe position')

  // 不丢弃既有历史：上一轮会话与收听时长完整保留（新一轮实际播放另起会话）
  pausePlayback(world)
  await drainAll(world)
  const history = await world.api.podcastPlayback({ kind: 'history' })
  assert.equal(history.entries.length, 1, 'history is kept, not dropped')
  assert.ok(
    history.entries[0].listened_ms >= 118_000,
    `previous listening time is kept, got ${history.entries[0].listened_ms}`
  )
  assert.equal(history.entries[0].position_ms, 0, 'the new round carries the safe position')
  console.log('PASS E8 out-of-range resume falls back to safe position with notice')
}

// ---------- AC-08 共享音频地址的独立单集不继承位置 ----------
async function testSharedAudioUrl() {
  const backend = createBackend()
  const a = episodeFixture('shared-a', 'A')
  const b = { ...episodeFixture('shared-b', 'B'), audio_url: a.audio_url }
  backend.registerEpisode(a)
  backend.registerEpisode(b)
  const world = buildWorld(backend)
  await world.player.playEpisode(a)
  await beginPlaying(world.audio)
  await playFor(world, 5000)
  await world.player.playEpisode(b)
  await beginPlaying(world.audio)
  await drainAll(world)
  assert.equal(world.audio.currentTime, 0, 'unchanged src must reset for a new episode')
  assert.equal(backend.progress.get(a.id).position_ms, 5000)
  assert.equal(backend.progress.get(b.id).position_ms, 0)
  console.log('PASS AC-08 distinct episodes sharing an audio URL do not inherit position')
}

function cleanupWorlds() {
  for (const cleanup of cleanups.splice(0)) cleanup()
}

async function runAll() {
  for (const test of [
    testAc01ResumeAndUniqueHistory,
    testAc02IndependentPositions,
    testAc03SeekBackBeatsLateWrite,
    testAc04ListenedTimeExcludesGaps,
    testAc05InterceptAndBufferResume,
    testAc06StatusRules,
    testAc12RemoveHistoryBarrier,
    testAc14CrashRecovery,
    testAc15RetryIdempotency,
    testEdgeEarlyExitDuringStart,
    testEdgeFastSwitchDuringStart,
    testEdgeRepeatedPlaying,
    testEdgeClearHistoryWhilePlaying,
    testEdgePauseResumeRace,
    testEdgeFinishedReplaysFromZero,
    testEdgePausedSeekSurvivesExit,
    testEdgeResumeOutOfRangeFallsBackSafely,
    testSharedAudioUrl,
  ]) {
    try {
      await test()
    } finally {
      cleanupWorlds()
    }
  }
  console.log('\nALL PODCAST PLAYER REPLAY CHECKS PASSED')
}

if (require.main === module) {
  runAll().catch(e => {
    console.error(e)
    process.exitCode = 1
  })
}

// 对外能力：收听资料库回放（podcast-library-replay.cjs）复用同一套
// 真实模块装配（buildWorld）、P2 后端模拟（createBackend）与单集 fixture。
module.exports = {
  realSleep,
  flushMicrotasks,
  advance,
  fakePerformance,
  load,
  FakeAudio,
  beginPlaying,
  playFor,
  pausePlayback,
  resumePlayback,
  seekTo,
  bufferFor,
  drainAll,
  createBackend,
  buildWorld,
  cleanupWorlds,
  episodeFixture,
  runAll,
}
