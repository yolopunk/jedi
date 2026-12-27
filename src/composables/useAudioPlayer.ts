import { computed, nextTick, ref, shallowRef } from 'vue'
import {
  type PodcastEpisode,
  type PodcastPlaybackRequest,
  type PodcastSettleReason,
  podcastPlayback,
} from '@/api/podcast'
import { useStorage } from '@/composables/useStorage'
import i18n from '@/i18n'

// Global state
const currentPlaying = ref<PodcastEpisode | null>(null)
const currentPlayingSubUrl = ref<string | null>(null) // To track which subscription the episode belongs to
const isPaused = ref(false)
const currentTime = ref(0)
const duration = ref(0)
// 已缓冲百分比，用于进度条显示缓冲区间
const bufferedPercent = ref(0)
const audioRef = shallowRef<HTMLAudioElement | null>(null)
// 播放失败原因（空音频地址 / 加载失败 / 被自动播放策略拦截），由 UI 层提示用户
const playbackError = ref<string | null>(null)
// 元数据恢复时的安全位置提示（保存位置超出音频实际长度），UI 层展示
const resumeNotice = ref<{ key: string } | null>(null)
// 进度落盘状态：saving → saved / error，供播放条角标与设置页展示
const saveState = ref<'idle' | 'saving' | 'saved' | 'error'>('idle')
const saveError = ref<{ key: string } | null>(null)
// 当前播放会话的后端代次；标记/重置/删除后 +1 暴露换代给 UI
const currentGeneration = ref(0)
// 播放状态变更代次（标记已听/未听、重置、历史删除/清空成功后自增），UI 据此刷新列表
const libraryEpoch = ref(0)
// 手动标记最终失败（重试耗尽）：UI 据此回滚乐观状态快照，避免界面与库不一致。
// nonce 是写入队列里本次标记操作的身份，提交/失败都按它逐一确认到具体操作。
const markFailed = ref<{ episodeId: string; mark: string; nonce: number } | null>(null)
// 单个标记提交成功（FIFO 回执）：UI 只确认本操作，不得连带清空其他未决标记
const markCommitted = ref<{ episodeId: string; mark: string; nonce: number } | null>(null)
let markOpSeq = 0
// 倍速（仅会话内有效，不持久化）
const playbackRate = ref(1)

// 音量（0~1）与静音状态，跨会话持久化
const volume = ref(1)
const isMuted = ref(false)

const VOLUME_KEY = 'podcastVolume'
const MUTE_KEY = 'podcastMuted'
let volumeLoaded = false
let persistTimer: ReturnType<typeof setTimeout> | null = null

// Handler references for cleanup
let pauseHandler: (() => void) | null = null
let playHandler: (() => void) | null = null
let playingHandler: (() => void) | null = null
let endedHandler: (() => void) | null = null
let timeUpdateHandler: (() => void) | null = null
let loadedMetadataHandler: (() => void) | null = null
let progressHandler: (() => void) | null = null
let waitingHandler: (() => void) | null = null
let seekingHandler: (() => void) | null = null
let seekedHandler: (() => void) | null = null
let rateChangeHandler: (() => void) | null = null
let errorHandler: (() => void) | null = null

// ==================== i18n（组合式函数在组件外也要能产出中英文案） ====================

function tt(key: string, params?: Record<string, unknown>): string {
  try {
    return i18n.global.t(key, params ?? {})
  } catch {
    return key
  }
}

const MEDIA_ERROR_MESSAGE_KEYS: Record<number, string> = {
  1: 'podcast.errorMediaInterrupted',
  2: 'podcast.errorMediaNetwork',
  3: 'podcast.errorMediaDecode',
  4: 'podcast.errorMediaSource',
}

// ==================== 收听状态持久化（P4，唯一接入 P2 podcast_playback IPC） ====================
//
// 语义对照 docs/podcast-sqlite-requirements.md §3.3：
// - 只有真实播放（playing 事件）才 start 会话；分配代次（prepare）不算收听。
// - 每 5 秒合并高频 timeupdate 发一次检查点；暂停/seek 完成立即保存。
// - 暂停立即落检查点并保留会话（UI 失活）；恢复播放先结算再开新会话；
//   切集/停止/退出统一结算；标记/重置/删除使旧代次作废（closed），旧写入静默丢弃。
// - 已确认会话的写入严格 FIFO：start 在途时的结算等待回执后仍会落盘（退出/快切不丢会话）。
// - 实际收听时长只在真实播放的时段累计（单调时钟 × 有效媒体进度交叉判定），
//   暂停/缓冲/拖动跳跃不计；倍速下媒体位置多走、累计仍按真实时间。
// - 所有写入经串行队列：同一时间一个请求在途，seq 发送时分配，重试沿用同 seq（幂等）。

/** 检查点目标频率；强制终止时不承诺绝对最多丢失 5 秒 */
const CHECKPOINT_INTERVAL_MS = 5000
/** 主动拖到末端的判定余量（秒）：跳到末端不等于自然听完 */
const END_EPSILON_SEC = 0.5
const MAX_WRITE_ATTEMPTS = 4
const WRITE_RETRY_DELAYS_MS = [250, 500, 1000]

interface PlaybackSession {
  episodeId: string
  generation: number
  sessionId: string | null
  /** prepare 或 start 在途：重复的 playing 事件不得并发安排第二个会话 */
  prepareInFlight: boolean
  startInFlight: boolean
  /**
   * UI 失活（暂停/拖到末端后停在末端）：一次结算写入已承接当前会话，代次仍有效；
   * 恢复真实播放时先结算再开新会话。与 closed 的旧代次作废相区分。
   */
  paused: boolean
  /** 不再接收新媒体事件，已经入队的写入仍按顺序完成。 */
  closed: boolean
  seq: number
  /**
   * 有效 prepare 返回的库内最新同 ID 载荷（§4.1）：RSS 改址/改标题后，新加载在
   * 绑定媒体前以它为准；在播路径不重新绑定，不打断当前音频。仅同稳定 ID 才采纳。
   */
  latestEpisode: PodcastEpisode | null
}

type WriteKind = 'start' | 'checkpoint' | 'settle' | 'mark'
type MarkKind =
  | 'mark_finished'
  | 'mark_unplayed'
  | 'reset_progress'
  | 'remove_history'
  | 'clear_history'

interface WriteOp {
  kind: WriteKind
  session: PlaybackSession | null
  episodeId: string
  mark: MarkKind | null
  reason: PodcastSettleReason | null
  positionMs: number
  listenedMs: number
  /** 发送时分配，重试沿用同一 seq（后端同 seq 幂等重放，不二次累计） */
  seq: number
  attempts: number
  /** 请求已发出（在途）：后续快照不再合并进该 op，而是入队为新的写入 */
  sending: boolean
  /** 标记操作身份：提交/失败回执按它确认到具体一次操作（其余写入为 0） */
  nonce: number
}

let session: PlaybackSession | null = null
const writeQueue: WriteOp[] = []
let pendingWrites = Promise.resolve()
let selection = 0

// 同一音频 URL 也可能对应不同单集，0 表示需要回到开头。
let pendingResumeMs: number | null = null
// 最近一次 seek 是否落在末尾（墙钟时刻），用于区分自然结束与主动拖到末端
let seekToEndAt = -1
// 清空历史时仍在播放：记录删除点与时段代数，下一次真实采样重建会话时
// 预计入删除点之后仍在进行的真实播放（墙钟 × 媒体位置交叉判定，暂停/seek 即失效）。
// 只服务于当前播放中的单集；切集/停止/退出时清空。
let rebuildSince: { wall: number; media: number; epoch: number } | null = null
// 收听时段代数：每次重新打开时段自增，用于判断删除后播放是否一直连续
let segmentEpoch = 0

// 实际收听累计：当前会话内从 0 起算（毫秒），与后端 session.listened_ms 快照对应
let listenedMs = 0
let lastCheckpointAt = 0
// 真实播放时段采样：单调墙钟 + 媒体位置基线，暂停/缓冲/seek 关闭当前时段
let segmentStartWall = 0
let segmentStartMedia = 0
let segmentActive = false

let checkpointTimer: ReturnType<typeof setInterval> | null = null

function formatMessage(message: { key: string } | null): string {
  return message ? tt(message.key) : ''
}

// 提示文案：模块级共享一份计算属性，避免各调用方重复创建相同派生值
const resumeNoticeText = computed(() => formatMessage(resumeNotice.value))
const saveErrorText = computed(() => formatMessage(saveError.value))

function snapshotPositionMs(el: HTMLAudioElement | null): number {
  if (!el || !Number.isFinite(el.currentTime) || el.currentTime < 0) return 0
  return Math.round(el.currentTime * 1000)
}

function endedPositionMs(el: HTMLAudioElement | null): number {
  if (el && Number.isFinite(el.duration) && el.duration > 0) {
    return Math.round(el.duration * 1000)
  }
  return snapshotPositionMs(el)
}

function openListenSegment(el: HTMLAudioElement | null) {
  if (!el) return
  segmentEpoch += 1
  segmentStartWall = performance.now()
  segmentStartMedia = Number.isFinite(el.currentTime) ? el.currentTime : 0
  segmentActive = true
}

/** 结束当前真实播放时段：单调墙钟与有效媒体进度交叉判定后计入累计 */
function closeListenSegment(el: HTMLAudioElement | null) {
  if (!segmentActive) return
  segmentActive = false
  const wallMs = Math.max(0, performance.now() - segmentStartWall)
  const mediaMs =
    el && Number.isFinite(el.currentTime) ? (el.currentTime - segmentStartMedia) * 1000 : wallMs
  // 媒体停滞不得虚增；重复听同一段（时间倒退）按真实播放时间计
  listenedMs += Math.round(mediaMs >= 0 ? Math.min(wallMs, mediaMs) : wallMs)
}

/** 当前累计（含进行中的时段快照），不改变基线 */
function currentListenedMs(el: HTMLAudioElement | null): number {
  if (!segmentActive) return listenedMs
  const wallMs = Math.max(0, performance.now() - segmentStartWall)
  const mediaMs =
    el && Number.isFinite(el.currentTime) ? (el.currentTime - segmentStartMedia) * 1000 : wallMs
  return listenedMs + Math.round(mediaMs >= 0 ? Math.min(wallMs, mediaMs) : wallMs)
}

/** 新会话的累计从 0 起算（后端按会话存储快照） */
function resetListenWindow() {
  listenedMs = 0
  lastCheckpointAt = 0
}

function consumeSeekToEndFlag(): boolean {
  const flag = seekToEndAt >= 0
  seekToEndAt = -1
  return flag
}

function dropQueuedWrites(target: PlaybackSession) {
  for (let i = writeQueue.length - 1; i >= 0; i--) {
    if (writeQueue[i].session === target) writeQueue.splice(i, 1)
  }
}

function enqueueWrite(
  op: Omit<WriteOp, 'seq' | 'attempts' | 'sending' | 'nonce'> & { nonce?: number }
) {
  // 合并高频检查点：同一会话尚未发送的检查点只保留最新快照；
  // 在途请求不合并（其载荷已发出），seek 后的新位置以新写入承接（AC-03）
  if (op.kind === 'checkpoint' && op.session) {
    const queued = writeQueue.at(-1)
    if (queued?.kind === 'checkpoint' && queued.session === op.session && !queued.sending) {
      queued.positionMs = op.positionMs
      queued.listenedMs = op.listenedMs
      return
    }
  }
  writeQueue.push({ nonce: 0, ...op, seq: 0, attempts: 0, sending: false })
  // 队首在请求返回前仍在队列里，只有从空变为非空时才启动写入。
  if (writeQueue.length === 1) pendingWrites = drainWrites()
}

const delay = (ms: number) => new Promise<void>(resolve => setTimeout(resolve, ms))

/** 后端的代次/会话校验错误：说明写入已过期，静默丢弃而不是当作保存失败提示用户 */
function isStaleWriteError(err: unknown): boolean {
  const message = err instanceof Error ? err.message : String(err)
  return (
    message.includes('播放代次已失效') ||
    message.includes('收听会话不存在') ||
    message.includes('收听会话已结算') ||
    message.includes('尚未获取续播状态')
  )
}

async function drainWrites() {
  while (writeQueue.length > 0) {
    const op = writeQueue[0]
    if (op.session && op.seq === 0) op.seq = ++op.session.seq
    op.sending = true
    saveState.value = 'saving'
    try {
      await sendWrite(op)
      removeQueued(op)
      saveState.value = 'saved'
      saveError.value = null
    } catch (err) {
      // 排队期间被切集/标记丢弃的写入不再重试
      if (!writeQueue.includes(op)) continue
      if (isStaleWriteError(err)) {
        // 过期写入静默丢弃：代次屏障正常工作，不是保存失败
        removeQueued(op)
        continue
      }
      op.attempts += 1
      if (op.attempts >= MAX_WRITE_ATTEMPTS) {
        removeQueued(op)
        failWrite(op)
        continue
      }
      await delay(
        WRITE_RETRY_DELAYS_MS[Math.min(op.attempts - 1, WRITE_RETRY_DELAYS_MS.length - 1)]
      )
      if (!writeQueue.includes(op)) continue
      // 同一 op 原地重试：seq 不变，后端幂等重放（AC-15）
    }
  }
}

function removeQueued(op: WriteOp) {
  const index = writeQueue.indexOf(op)
  if (index !== -1) writeQueue.splice(index, 1)
}

async function sendWrite(op: WriteOp) {
  const s = op.session
  let req: PodcastPlaybackRequest
  if (op.kind === 'mark' && op.mark) {
    req = buildMarkRequest(op.mark, op.episodeId)
  } else if (!s) {
    throw new Error('replay: session op without session')
  } else if (op.kind === 'start') {
    req = {
      kind: 'start',
      episode_id: s.episodeId,
      generation: s.generation,
      position_ms: op.positionMs,
    }
  } else if (!s.sessionId) {
    // start 未成功落地：没有可结算的会话，按无操作完成（位置由下一个会话承接）
    return
  } else if (op.kind === 'checkpoint') {
    req = {
      kind: 'checkpoint',
      episode_id: s.episodeId,
      generation: s.generation,
      session_id: s.sessionId,
      seq: op.seq,
      position_ms: op.positionMs,
      listened_ms: op.listenedMs,
    }
  } else {
    req = {
      kind: 'settle',
      episode_id: s.episodeId,
      generation: s.generation,
      session_id: s.sessionId,
      seq: op.seq,
      position_ms: op.positionMs,
      listened_ms: op.listenedMs,
      reason: op.reason ?? 'paused',
    }
  }
  const reply = await podcastPlayback(req)
  if (op.kind === 'start' && s && reply.kind === 'started') {
    // 后端已确认会话成立就登记 sessionId，即使会话随后被切集/停止关闭：
    // FIFO 中的结算仍要落到这个已确认的会话上，不能因 closed 丢失回执
    s.sessionId = reply.session_id
    s.startInFlight = false
  }
  if (op.kind === 'mark' && op.mark) {
    currentGeneration.value += 1
    libraryEpoch.value += 1
    // 本操作的提交回执：UI 按 nonce 只确认这一次标记，不连带清空其他未决操作
    markCommitted.value = { episodeId: op.episodeId, mark: op.mark, nonce: op.nonce }
    if (
      op.mark === 'clear_history' ||
      (op.mark === 'remove_history' && op.episodeId === currentPlaying.value?.id)
    ) {
      afterHistoryRemoved()
    }
  }
}

/** 清除历史后，只有媒体位置继续前进才创建新记录。 */
function afterHistoryRemoved() {
  const el = audioRef.value
  if (!el || el.paused || !segmentActive) return
  rebuildSince = {
    wall: performance.now(),
    media: Number.isFinite(el.currentTime) ? el.currentTime : 0,
    epoch: segmentEpoch,
  }
}

function buildMarkRequest(mark: MarkKind, episodeId: string): PodcastPlaybackRequest {
  switch (mark) {
    case 'mark_finished':
      return { kind: 'mark_finished', episode_id: episodeId }
    case 'mark_unplayed':
      return { kind: 'mark_unplayed', episode_id: episodeId }
    case 'reset_progress':
      return { kind: 'reset_progress', episode_id: episodeId }
    case 'remove_history':
      return { kind: 'remove_history', episode_id: episodeId }
    default:
      return { kind: 'clear_history' }
  }
}

function failWrite(op: WriteOp) {
  console.error('[podcast] playback write failed:', op.kind, op.episodeId)
  saveState.value = 'error'
  saveError.value = { key: 'podcast.saveFailed' }
  if (op.kind === 'mark') {
    // 标记/删历史/清空重试耗尽即被丢弃，不会自动重试：不得沿用「下次播放自动重试」
    // 的进度保存文案；按操作身份通知 UI 回滚乐观状态并显式反馈（无播放器也可见）
    saveError.value = { key: 'podcast.libraryWriteFailed' }
    markFailed.value = { episodeId: op.episodeId, mark: op.mark ?? '', nonce: op.nonce }
  }
  if (op.session) {
    // start/settle 失败后该会话不再可靠：停止写入，恢复播放走重新 prepare
    op.session.closed = true
    dropQueuedWrites(op.session)
  }
}

// ==================== 会话动作 ====================

/** 读取续播状态并分配新代次；成功后 session 指向新会话，并携带库内最新同 ID 载荷 */
async function preparePlayback(ep: PodcastEpisode): Promise<boolean> {
  const episodeId = ep.id
  // 未入库的预览单集没有稳定 ID，不进入持久化链路（调用方已先行过滤，这里兜底）
  if (!episodeId) return false
  const s: PlaybackSession = {
    episodeId,
    generation: 0,
    sessionId: null,
    prepareInFlight: true,
    startInFlight: false,
    paused: false,
    closed: false,
    seq: 0,
    latestEpisode: null,
  }
  session = s
  saveState.value = 'saving'
  try {
    const reply = await podcastPlayback({ kind: 'prepare', episode_id: episodeId })
    // Vue 会代理传入的单集对象。以本次准备的会话判定归属，也能识别 A → B → A。
    if (session !== s || s.closed) return false
    if (reply.kind !== 'prepared') throw new Error('Unexpected prepare response')
    s.generation = reply.generation
    currentGeneration.value = reply.generation
    // 库内最新同 ID 载荷（§4.1）：新加载绑定媒体前以它为准；只认同稳定 ID，
    // 不一致视为异常载荷不采纳。在播路径不重新绑定，刷新不打断当前音频。
    if (reply.episode.id === episodeId) s.latestEpisode = reply.episode
    // 已听完的单集再次主动播放从头开始（新一轮实际播放）；收听中从最后保存位置恢复
    pendingResumeMs = reply.status === 'finished' ? 0 : Math.max(0, reply.position_ms)
    resetListenWindow()
    saveState.value = 'saved'
    return true
  } catch (err) {
    if (session !== s || s.closed) return false
    session = null
    isPaused.value = true
    saveState.value = 'error'
    saveError.value = { key: 'podcast.loadProgressFailed' }
    console.error('[podcast] prepare playback failed:', err)
    return false
  } finally {
    s.prepareInFlight = false
  }
}

/** 元数据加载/真实播放后恢复位置：有限非负，已知总时长时限制在有效区间内 */
function applyPendingResume(el: HTMLAudioElement | null) {
  if (!el || el.readyState < 1) return
  if (pendingResumeMs === null || !Number.isFinite(pendingResumeMs)) return
  const total = el.duration
  let targetSeconds = pendingResumeMs / 1000
  if (Number.isFinite(total) && total > 0 && pendingResumeMs >= total * 1000) {
    // 保存位置因音频实际长度变化无法恢复：使用安全位置并提示，不丢弃既有历史
    targetSeconds = 0
    resumeNotice.value = { key: 'podcast.resumeOutOfRange' }
  }
  pendingResumeMs = null
  if (el.currentTime !== targetSeconds) el.currentTime = targetSeconds
  currentTime.value = el.currentTime
}

/**
 * 立即开始一个新会话窗口：start 在途标记、收听累计清零、位置基线重开，
 * 并跟随一次对齐检查点（start 在途期间的暂停 seek 由按序检查点承接）。
 */
function startSessionNow(el: HTMLAudioElement, s: PlaybackSession) {
  s.startInFlight = true
  resetListenWindow()
  consumeRebuildSeed(el)
  openListenSegment(el)
  enqueueWrite({
    kind: 'start',
    session: s,
    episodeId: s.episodeId,
    mark: null,
    reason: null,
    positionMs: snapshotPositionMs(el),
    listenedMs: 0,
  })
  // start 后立即对齐一次位置：后续常规检查点按 5 秒节流
  lastCheckpointAt = performance.now()
  enqueueWrite({
    kind: 'checkpoint',
    session: s,
    episodeId: s.episodeId,
    mark: null,
    reason: null,
    positionMs: snapshotPositionMs(el),
    listenedMs: currentListenedMs(el),
  })
}

/** 清空历史后的重建预计入：删除点之后仍在连续进行的真实播放（暂停/seek 使其失效归零） */
function consumeRebuildSeed(el: HTMLAudioElement) {
  const seed = rebuildSince
  rebuildSince = null
  if (!seed || !segmentActive || segmentEpoch !== seed.epoch) return
  const wallMs = Math.max(0, performance.now() - seed.wall)
  const mediaMs = (el.currentTime - seed.media) * 1000
  listenedMs = Math.max(0, Math.round(Math.min(wallMs, mediaMs)))
}

/** 清空历史后仍在播放：以删除点之后的真实播放重建会话（未入库单集除外） */
async function rebuildPlaybackSession() {
  const ep = currentPlaying.value
  const el = audioRef.value
  if (!ep?.id || !el || el.paused) return
  const prepared = await preparePlayback(ep)
  if (!prepared || currentPlaying.value !== ep || !session || session.closed) return
  // 媒体始终在实时位置：不应用续播定位，避免把正在播放的进度拉回保存点
  pendingResumeMs = null
  if (el.paused) return // 期间已失活：留给下一次真实播放事件重建
  startSessionNow(el, session)
}

/**
 * 暂停会话的播放中复活：resume 的 playing 事件落在 start 在途窗口时不再被吞掉
 * （否则 paused 卡住、检查点停写）。先结算旧会话再开新会话；同代次双 start 由
 * 后端“未结算复用/已结算开新行”语义兜底，FIFO 保证 settle 先于第二个 start。
 */
function resumePausedSessionIfPlaying() {
  const el = audioRef.value
  const s = session
  if (!el || !s || s.closed || !s.paused || s.prepareInFlight) return
  if (el.paused) return
  if (s.sessionId || s.startInFlight) {
    enqueueWrite({
      kind: 'settle',
      session: s,
      episodeId: s.episodeId,
      mark: null,
      reason: 'paused',
      positionMs: snapshotPositionMs(el),
      listenedMs: currentListenedMs(el),
    })
  }
  // 媒体在实时位置：不应用续播定位
  pendingResumeMs = null
  // 旧检查点和结算仍引用 s。新一轮使用单独的会话，避免合并到旧写入。
  s.closed = true
  session = { ...s, sessionId: null, seq: 0, paused: false, closed: false, startInFlight: false }
  startSessionNow(el, session)
}

/**
 * 真实播放确认（playing 事件）：
 * - 无会话/会话已关闭：重新 prepare 后开新会话（删除/标记后再次播放重建会话）
 * - 暂停后恢复：先结算旧会话（同代次，FIFO 先于 start）再开新会话，累计从 0 起算
 * - 缓冲后恢复：同代次会话仍打开，零写入复用，不重复建会话（AC-05）
 * - 重复 playing：不重置收听时段基线，累计不丢失
 */
async function onPlaybackConfirmed() {
  const ep = currentPlaying.value
  const el = audioRef.value
  if (!el) return
  // 重复 playing / 缓冲恢复：时段已在进行则保持基线，不重置（重复 playing 不丢累计）
  if (!segmentActive) openListenSegment(el)
  seekToEndAt = -1 // 真实播放确认后，先前的拖到末端不再豁免自然结束
  if (!ep?.id) return
  if (!session || session.closed || session.episodeId !== ep.id) {
    const prepared = await preparePlayback(ep)
    if (!prepared || currentPlaying.value !== ep || !session) return
    // prepare 可能判定已听完需从头播：先落位置再取 start 快照
    applyPendingResume(el)
    startSessionNow(el, session)
  } else if (session.prepareInFlight) {
    return // prepare 已在安排：重复的 playing 事件不再开会话
  } else if (session.paused) {
    // 暂停后恢复：先结算旧会话再开新会话；start 在途窗口内也由此接续（不被吞掉）
    resumePausedSessionIfPlaying()
  } else if (session.startInFlight) {
    return // start 已在安排：重复的 playing 事件不再开会话
  } else if (session.sessionId) {
    return // 未结算会话复用：缓冲恢复不重复 start（AC-05）
  } else {
    startSessionNow(el, session)
  }
}

/** 检查点节流：真实播放中每 5 秒合并保存一次；暂停/缓冲期间不写 */
function maybeCheckpoint() {
  const el = audioRef.value
  const s = session
  if (!el) return
  if (rebuildSince && (!s || s.closed) && !el.paused && segmentActive) {
    // 清空历史后仍在播放：下一次真实采样重建会话（后续收听继续落盘）
    if (el.currentTime > rebuildSince.media) void rebuildPlaybackSession()
    return
  }
  if (!s || s.closed || s.paused || !segmentActive) return
  const now = performance.now()
  if (now - lastCheckpointAt < CHECKPOINT_INTERVAL_MS) return
  lastCheckpointAt = now
  enqueueWrite({
    kind: 'checkpoint',
    session: s,
    episodeId: s.episodeId,
    mark: null,
    reason: null,
    positionMs: snapshotPositionMs(el),
    listenedMs: currentListenedMs(el),
  })
}

/**
 * 结算当前会话（自然结束/切集/停止/退出）。
 * 暂停不再在此结算：pause 只立即落检查点并保留会话（恢复前再结算并开新会话）。
 * 自然结束时浏览器先派发 pause（el.ended 已为 true），ended 事件在此结算；
 * 主动拖到末端（seekToEndAt）不是自然听完，按暂停语义结算，状态不变为已听完。
 */
function settleActiveSession(reason: PodcastSettleReason) {
  const s = session
  const el = audioRef.value
  if (!s || s.closed) {
    if (s && (reason === 'switched' || reason === 'stopped')) s.closed = true
    return
  }
  closeListenSegment(el)
  // 不丢弃排队写入：FIFO 下旧检查点先于 settle 发送（都是真实数据），
  // 代次失效后的新写入由发送结果的代次校验与队列守卫拦截
  const manualJump = consumeSeekToEndFlag()
  // ended 结算必须确认自然到达末尾；拖到末端或未到末尾都降级为暂停语义（AC-06）
  const effective: PodcastSettleReason =
    reason === 'ended' && (manualJump || !(el && el.ended)) ? 'paused' : reason
  const positionMs = effective === 'ended' ? endedPositionMs(el) : snapshotPositionMs(el)
  enqueueWrite({
    kind: 'settle',
    session: s,
    episodeId: s.episodeId,
    mark: null,
    reason: effective,
    positionMs,
    listenedMs: currentListenedMs(el),
  })
  if (effective === 'ended' || reason === 'switched' || reason === 'stopped') {
    s.closed = true
  } else {
    s.paused = true
  }
}

/**
 * 手动标记/重置/历史删除：目标为当前集（或清空历史）时立即失效旧代次
 * （排队写入由队列守卫丢弃，在途写入被后端代次校验拒绝），再经串行队列发送；
 * 成功后自增 libraryEpoch 供 UI 刷新（AC-12）。返回本次操作的身份 nonce（无操作为 0），
 * UI 用它把乐观状态确认/回滚到这一次操作上。
 */
function requestPlaybackMutation(mark: MarkKind, ep?: PodcastEpisode): number {
  const episodeId = mark === 'clear_history' ? '' : (ep?.id ?? '')
  if (mark !== 'clear_history' && !episodeId) return 0
  const current = currentPlaying.value
  if (
    current?.id &&
    session &&
    !session.closed &&
    (mark === 'clear_history' || episodeId === current.id)
  ) {
    // 立即使旧代次失效：排队写入由队列守卫丢弃，在途写入被后端代次校验拒绝（AC-12）。
    // 清空历史也必须作废当前会话，否则后续检查点全部被拒且无法重建（再听无记录）。
    session.closed = true
    session.paused = false
  }
  const nonce = ++markOpSeq
  enqueueWrite({
    kind: 'mark',
    session: null,
    episodeId,
    mark,
    reason: null,
    positionMs: 0,
    listenedMs: 0,
    nonce,
  })
  return nonce
}

function flushPodcastOnExit() {
  selection++
  rebuildSince = null
  settleActiveSession('stopped')
  return pendingWrites
}

function markEpisodeFinished(ep: PodcastEpisode) {
  return requestPlaybackMutation('mark_finished', ep)
}

function markEpisodeUnplayed(ep: PodcastEpisode) {
  return requestPlaybackMutation('mark_unplayed', ep)
}

function resetEpisodeProgress(ep: PodcastEpisode) {
  return requestPlaybackMutation('reset_progress', ep)
}

function removeEpisodeHistory(ep: PodcastEpisode) {
  requestPlaybackMutation('remove_history', ep)
}

function clearPlaybackHistory() {
  requestPlaybackMutation('clear_history')
}

// ==================== 播放控制 ====================

/**
 * 真正发起播放。不依赖 <audio autoplay>，这样被拦截时能拿到 reject 的原因并提示用户。
 */
function startPlayback() {
  const el = audioRef.value
  if (!el) return

  const result = el.play()
  // 老内核返回 undefined，新内核返回 Promise
  if (result && typeof result.then === 'function') {
    result
      .then(() => {
        playbackError.value = null
      })
      .catch((err: unknown) => {
        isPaused.value = true
        const name = err instanceof Error ? err.name : ''
        playbackError.value =
          name === 'NotAllowedError'
            ? tt('podcast.errorIntercepted')
            : tt('podcast.errorPlayFailed', {
                message: err instanceof Error ? err.message : String(err),
              })
        console.error('[podcast] play failed:', err instanceof Error ? err.message : err)
      })
  }
}

/** 库内单集按稳定 ID 判同；未入库的预览单集回退音频地址 */
function sameEpisode(a: PodcastEpisode | null, b: PodcastEpisode | null): boolean {
  if (!a || !b) return false
  if (a.id || b.id) return a.id === b.id
  return a.audio_url !== '' && a.audio_url === b.audio_url
}

/**
 * 新加载的媒体绑定载荷（§4.1）：有效 prepare 后一律以库内最新同 ID 载荷为准
 * （音频地址仅是媒体地址，改址/改标题随本次加载生效）；仅展示兜底字段
 * （封面/节目名）在最新载荷为空时沿用调用方补齐的值。稳定 ID 不一致（防御）
 * 不采纳，保持调用方载荷，绝不错绑别的单集。
 */
function latestEpisodePayload(ep: PodcastEpisode, fresh: PodcastEpisode | null): PodcastEpisode {
  if (!fresh || (fresh.id && fresh.id !== ep.id)) return ep
  return {
    ...fresh,
    image_url: fresh.image_url || ep.image_url,
    podcast_name: fresh.podcast_name || ep.podcast_name,
  }
}

// Actions
async function playEpisode(ep: PodcastEpisode, subUrl?: string) {
  if (!ep.audio_url) {
    playbackError.value = tt('podcast.errorNoAudio', { title: ep.title })
    return
  }

  if (sameEpisode(currentPlaying.value, ep) && (!ep.id || session)) {
    togglePlay()
    return
  }

  // 切集先结算旧集并保存位置（§3.3），再绑定新集和恢复其进度
  const chosen = ++selection
  settleActiveSession('switched')
  audioRef.value?.pause()
  await pendingWrites
  if (chosen !== selection) return
  playbackError.value = null
  resumeNotice.value = null
  pendingResumeMs = null
  rebuildSince = null
  currentTime.value = 0
  duration.value = 0 // Reset duration until metadata loads
  bufferedPercent.value = 0

  if (ep.id) {
    // 先取得代次与库内最新同 ID 载荷，再绑定媒体（§4.1）：绑定 currentPlaying 即是
    // 绑定媒体（:src 跟随），旧快照的旧地址不得先于有效 prepare 载荷进入音频元素。
    const prepared = await preparePlayback(ep)
    if (chosen !== selection) return // prepare 在途期间已切到别的集：晚到回复不覆盖
    if (!prepared || !session || session.closed || session.episodeId !== ep.id) {
      // 失败也要可见（播放条与保存失败角标）：绑定展示载荷但清空媒体地址——
      // :src 跟随 currentPlaying 且音频元素带 autoplay，绑定调用方旧快照会让
      // 浏览器直接加载旧地址并自动起播（§4.1 旧媒体不得先于有效载荷进入音频
      // 元素）。不开始播放；再次点击走完整加载路径重试（此时 session 为空）。
      currentPlaying.value = { ...ep, audio_url: '' }
      currentPlayingSubUrl.value = subUrl ?? null
      isPaused.value = true
      return
    }
    currentPlaying.value = latestEpisodePayload(ep, session.latestEpisode)
    currentPlayingSubUrl.value = subUrl ?? null
    isPaused.value = false
    // :src 绑定刷新到音频元素（浏览器复位上一集的位置与元数据）后再兜底恢复位置
    await nextTick()
    if (chosen !== selection) return
    // 元数据通常晚于 src 绑定加载（loadedmetadata 事件恢复位置）；src 未变时元素
    // 仍有有效元数据，这里直接兜底恢复
    applyPendingResume(audioRef.value)
  } else {
    // 未入库预览没有稳定 ID 与持久化链路：按调用方载荷直接绑定
    currentPlaying.value = ep
    currentPlayingSubUrl.value = subUrl ?? null
    isPaused.value = false
  }
  startPlaybackSoon()
}

function startPlaybackSoon() {
  // 等 :src 绑定刷新到 DOM 后再播放
  nextTick(() => startPlayback())
}

function togglePlay() {
  const el = audioRef.value
  if (!el) return

  if (el.paused) {
    startPlayback()
  } else {
    el.pause()
    isPaused.value = true
  }
}

function stop() {
  selection++
  // 先结算旧集再解绑（§3.3 停止）
  settleActiveSession('stopped')
  rebuildSince = null
  if (audioRef.value) {
    audioRef.value.pause()
    audioRef.value.currentTime = 0
  }
  currentPlaying.value = null
  currentPlayingSubUrl.value = null
  isPaused.value = false
  playbackError.value = null
  resumeNotice.value = null
  pendingResumeMs = null
}

function seek(seconds: number) {
  const el = audioRef.value
  if (!el) return

  const target = Math.max(el.currentTime + seconds, 0)
  // duration 可能是 NaN（未加载）或 Infinity（直播流），只在有限时做上界裁剪
  el.currentTime = Number.isFinite(el.duration) ? Math.min(target, el.duration) : target
}

/** 跳到绝对时间点（秒） */
function seekToAbsolute(seconds: number) {
  const el = audioRef.value
  if (!el) return
  const total = Number.isFinite(el.duration) && el.duration > 0 ? el.duration : seconds
  const target = Math.min(Math.max(seconds, 0), total)
  el.currentTime = target
  currentTime.value = target
}

function setPlaybackRate(rate: number) {
  playbackRate.value = Number.isFinite(rate) && rate > 0 ? rate : 1
  const el = audioRef.value
  if (el) el.playbackRate = playbackRate.value
}

// ==================== Volume ====================

function clampVolume(v: number) {
  return Math.min(1, Math.max(0, v))
}

function applyVolume() {
  const el = audioRef.value
  if (!el) return
  el.volume = volume.value
  el.muted = isMuted.value
}

async function loadVolumePrefs() {
  if (volumeLoaded) return
  volumeLoaded = true
  const { getItem } = useStorage()
  const savedVolume = await getItem<number>(VOLUME_KEY)
  const savedMuted = await getItem<boolean>(MUTE_KEY)
  if (typeof savedVolume === 'number' && Number.isFinite(savedVolume)) {
    volume.value = clampVolume(savedVolume)
  }
  if (typeof savedMuted === 'boolean') {
    isMuted.value = savedMuted
  }
  applyVolume()
}

function persistVolumePrefs() {
  if (persistTimer) clearTimeout(persistTimer)
  // 拖动滑块时高频触发，稍作合并再落盘
  persistTimer = setTimeout(() => {
    const { setItem } = useStorage()
    void setItem(VOLUME_KEY, volume.value)
    void setItem(MUTE_KEY, isMuted.value)
  }, 400)
}

function setVolume(value: number) {
  volume.value = clampVolume(value)
  if (volume.value > 0 && isMuted.value) {
    isMuted.value = false
  }
  applyVolume()
  persistVolumePrefs()
}

function toggleMute() {
  const effectivelyMuted = isMuted.value || volume.value === 0
  if (effectivelyMuted) {
    isMuted.value = false
    // 之前拖到 0 的话，取消静音时恢复一个可听的音量
    if (volume.value === 0) {
      volume.value = 0.8
    }
  } else {
    isMuted.value = true
  }
  applyVolume()
  persistVolumePrefs()
}

function setAudioRef(el: HTMLAudioElement) {
  if (audioRef.value === el) return
  cleanupAudioRef()
  audioRef.value = el

  // Attach listeners with stored references
  pauseHandler = () => {
    isPaused.value = true
    closeListenSegment(el)
    const s = session
    // 暂停立即落检查点并保留会话（UI 失活 ≠ 代次作废）：
    // 恢复播放前再结算并开新会话；切集/停止/退出时统一结算
    if (!s || s.closed || s.paused) return
    s.paused = true
    enqueueWrite({
      kind: 'checkpoint',
      session: s,
      episodeId: s.episodeId,
      mark: null,
      reason: null,
      positionMs: snapshotPositionMs(el),
      listenedMs: currentListenedMs(el),
    })
  }
  playHandler = () => {
    isPaused.value = false
  }
  playingHandler = () => {
    isPaused.value = false
    applyPendingResume(el)
    void onPlaybackConfirmed()
  }
  endedHandler = () => {
    isPaused.value = true
    settleActiveSession('ended')
  }
  timeUpdateHandler = () => {
    currentTime.value = el.currentTime
    maybeCheckpoint()
  }
  loadedMetadataHandler = () => {
    duration.value = el.duration
    // 读取音频元数据后恢复播放位置（安全位置见 applyPendingResume）
    applyPendingResume(el)
  }
  progressHandler = () => {
    const { buffered, duration: total } = el
    if (!buffered.length || !Number.isFinite(total) || total <= 0) {
      bufferedPercent.value = 0
      return
    }
    bufferedPercent.value = Math.min(100, (buffered.end(buffered.length - 1) / total) * 100)
  }
  waitingHandler = () => {
    // 缓冲不计入实际收听时长
    closeListenSegment(el)
  }
  seekingHandler = () => {
    // 拖动跳跃的距离不计入实际收听时长
    closeListenSegment(el)
  }
  seekedHandler = () => {
    currentTime.value = el.currentTime
    if (
      Number.isFinite(el.duration) &&
      el.duration > 0 &&
      el.currentTime >= el.duration - END_EPSILON_SEC
    ) {
      seekToEndAt = performance.now()
    }
    // seek 完成后保存有效位置（跳转距离不计时长）；
    // 暂停期间的 seek 也写入（会话保留，恢复前结算时一并承接，AC-03）
    if (session && !session.closed) {
      enqueueWrite({
        kind: 'checkpoint',
        session,
        episodeId: session.episodeId,
        mark: null,
        reason: null,
        positionMs: snapshotPositionMs(el),
        listenedMs: currentListenedMs(el),
      })
    }
    // 播放中拖动：浏览器不再补发 playing，这里恢复实际收听计时
    if (!el.paused) openListenSegment(el)
  }
  rateChangeHandler = () => {
    playbackRate.value = el.playbackRate
  }
  errorHandler = () => {
    // 没有在播节目时（src 被清空 / 停止播放）浏览器也会触发 error，忽略
    if (!currentPlaying.value || !el.getAttribute('src')) return
    isPaused.value = true
    closeListenSegment(el)
    const code = el.error?.code
    const key = code ? MEDIA_ERROR_MESSAGE_KEYS[code] : undefined
    const detail = key
      ? tt(key)
      : code
        ? tt('podcast.errorMediaCode', { code })
        : tt('podcast.errorMediaUnknown')
    playbackError.value = tt('podcast.errorLoadFailed', { detail })
    // 不记录音频地址：URL 可能携带访问凭据（§4.2）
    console.error('[podcast] audio error:', code, el.error?.message ?? '')
  }

  el.addEventListener('pause', pauseHandler)
  el.addEventListener('play', playHandler)
  el.addEventListener('playing', playingHandler)
  el.addEventListener('ended', endedHandler)
  el.addEventListener('timeupdate', timeUpdateHandler)
  el.addEventListener('loadedmetadata', loadedMetadataHandler)
  el.addEventListener('progress', progressHandler)
  el.addEventListener('waiting', waitingHandler)
  el.addEventListener('seeking', seekingHandler)
  el.addEventListener('seeked', seekedHandler)
  el.addEventListener('ratechange', rateChangeHandler)
  el.addEventListener('error', errorHandler)

  // 恢复上次的音量/静音状态
  void loadVolumePrefs()
  applyVolume()
  el.playbackRate = playbackRate.value

  // 检查点兜底节拍：后台定时器延迟时由 timeupdate 驱动，这里保证持续播放也落盘
  if (!checkpointTimer) {
    checkpointTimer = setInterval(() => {
      if (audioRef.value) maybeCheckpoint()
    }, 1000)
  }
}

function cleanupAudioRef() {
  if (!audioRef.value) return

  const el = audioRef.value
  const detach = (name: string, handler: (() => void) | null) => {
    if (handler) {
      el.removeEventListener(name, handler)
    }
  }
  detach('pause', pauseHandler)
  detach('play', playHandler)
  detach('playing', playingHandler)
  detach('ended', endedHandler)
  detach('timeupdate', timeUpdateHandler)
  detach('loadedmetadata', loadedMetadataHandler)
  detach('progress', progressHandler)
  detach('waiting', waitingHandler)
  detach('seeking', seekingHandler)
  detach('seeked', seekedHandler)
  detach('ratechange', rateChangeHandler)
  detach('error', errorHandler)
  pauseHandler = null
  playHandler = null
  playingHandler = null
  endedHandler = null
  timeUpdateHandler = null
  loadedMetadataHandler = null
  progressHandler = null
  waitingHandler = null
  seekingHandler = null
  seekedHandler = null
  rateChangeHandler = null
  errorHandler = null

  audioRef.value = null

  if (checkpointTimer) {
    clearInterval(checkpointTimer)
    checkpointTimer = null
  }
}

function clearPlaybackError() {
  playbackError.value = null
  resumeNotice.value = null
}

export function useAudioPlayer() {
  return {
    currentPlaying,
    currentPlayingSubUrl,
    isPaused,
    currentTime,
    duration,
    bufferedPercent,
    audioRef,
    playbackError,
    resumeNotice,
    resumeNoticeText,
    saveState,
    saveError,
    saveErrorText,
    currentGeneration,
    libraryEpoch,
    markFailed,
    markCommitted,
    playbackRate,
    volume,
    isMuted,
    playEpisode,
    togglePlay,
    stop,
    seek,
    seekToAbsolute,
    setPlaybackRate,
    setVolume,
    toggleMute,
    setAudioRef,
    cleanupAudioRef,
    flushPodcastOnExit,
    clearPlaybackError,
    markEpisodeFinished,
    markEpisodeUnplayed,
    resetEpisodeProgress,
    removeEpisodeHistory,
    clearPlaybackHistory,
  }
}
