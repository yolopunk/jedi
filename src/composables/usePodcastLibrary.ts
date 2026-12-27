import { computed, ref, watch } from 'vue'
import {
  type EpisodesPayload,
  fetchEpisodes,
  type PodcastContinueEntry,
  type PodcastEpisode,
  type PodcastEpisodeProgress,
  type PodcastHistoryEntry,
  type PodcastRefreshState,
  podcastPlayback,
  podcastRecentUpdates,
  podcastRefreshStates,
  refreshPodcastLibrary,
} from '@/api/podcast'
import { useAppNotification } from '@/composables/useAppNotification'
import { useAudioPlayer } from '@/composables/useAudioPlayer'
import i18n from '@/i18n'

// ==================== i18n（组合式函数在组件外也要能产出中英文案） ====================

function tt(key: string, params?: Record<string, unknown>): string {
  try {
    return i18n.global.t(key, params ?? {})
  } catch {
    return key
  }
}

/** 统一的错误载体：key 是 i18n 文案，message 是后端脱敏错误（可选） */
export interface PodcastLibraryError {
  key: string
  message?: string
}

/** 单集收听状态快照：详情筛选、进度条与继续收听共用一份，按稳定 ID 索引 */
export interface PodcastEpisodeState {
  positionMs: number
  status: string
  lastPlayedAt: number
  listenedMs?: number
}

// ==================== 资料库共享状态（与播放器同为长生命周期单例） ====================

const DEFAULT_REFRESH_INTERVAL_MS = 60 * 60 * 1000
const DEFAULT_STALE_AFTER_MS = 60 * 60 * 1000
export const PODCAST_HISTORY_PAGE_SIZE = 50

// 首页：继续收听 / 最近更新（§3.5）
const continueEntries = ref<PodcastContinueEntry[]>([])
const recentUpdates = ref<PodcastEpisode[]>([])
const homeLoading = ref(false)
const homeError = ref<PodcastLibraryError | null>(null)

// 收听历史：跨节目搜索 + 分页（§3.1）
const historyEntries = ref<PodcastHistoryEntry[]>([])
const historyTotal = ref(0)
const historyQuery = ref('')
const historyLoading = ref(false)
const historyError = ref<PodcastLibraryError | null>(null)
let historySearchTimer: ReturnType<typeof setTimeout> | null = null
let historySeq = 0

// 单集状态快照：继续收听 / 历史读取与手动标记共同维护，详情页按稳定 ID 消费
const episodeStates = ref<Map<string, PodcastEpisodeState>>(new Map())

// 刷新状态（§3.4）：过期检查、失败反馈与最近成功时间
const refreshStates = ref<PodcastRefreshState[]>([])
const autoRefreshing = ref(false)
const autoRefreshError = ref<PodcastLibraryError | null>(null)
let autoRefreshTimer: ReturnType<typeof setInterval> | null = null
let staleAfterMs = DEFAULT_STALE_AFTER_MS

// 内容刷新在途去重：同一节目同一时间只发一次增量刷新（§3.4 并发治理的前端部分）
const contentRefreshInFlight = new Map<string, Promise<EpisodesPayload>>()

const player = useAudioPlayer()
const { notify } = useAppNotification()

function errorText(error: PodcastLibraryError | null): string {
  if (!error) return ''
  return error.message ? tt(error.key, { message: error.message }) : tt(error.key)
}

function toI18nError(err: unknown, key: string): PodcastLibraryError {
  const message = err instanceof Error ? err.message : String(err)
  // 不记录原始地址：URL 可能内嵌访问凭据（§4.2）
  return { key, message }
}

function mergeEpisodeState(
  entries: Array<{
    episode: PodcastEpisode
    position_ms: number
    status: string
    last_played_at: number
    listened_ms?: number
  }>
) {
  if (entries.length === 0) return
  const next = new Map(episodeStates.value)
  for (const entry of entries) {
    if (!entry.episode.id || pendingMarkOf(entry.episode.id)) continue
    next.set(entry.episode.id, {
      positionMs: Math.max(0, entry.position_ms),
      status: entry.status,
      lastPlayedAt: entry.last_played_at,
      listenedMs: entry.listened_ms,
    })
  }
  episodeStates.value = next
}

/**
 * 批量合并库内进度快照（local_episodes / fetch_episodes 随单集同查返回，§3.2）。
 * 详情页状态来源：按稳定 ID 精确归属，无历史、删历史、>200 集与同名节目都不丢不串；
 * 取代旧的「按节目标题查历史（limit 200）」读取方式（单次 IPC，无逐集往返）。
 */
function mergeProgressStates(rows?: PodcastEpisodeProgress[]) {
  if (!rows || rows.length === 0) return
  const next = new Map(episodeStates.value)
  for (const row of rows) {
    if (!row.episode_id || pendingMarkOf(row.episode_id)) continue
    next.set(row.episode_id, {
      positionMs: Math.max(0, row.position_ms),
      status: row.status,
      lastPlayedAt: row.last_played_at ?? 0,
      listenedMs: row.listened_ms ?? 0,
    })
  }
  episodeStates.value = next
}

/**
 * 手动标记的未决操作（按单集隔离）：confirmed 是最近一次「提交确认」的状态
 * （尚无提交时为标记前的库状态），ops 按播放器 FIFO 顺序存放待落定的乐观补丁。
 * 提交回执（markCommitted）按 nonce 只确认本操作；最终失败（markFailed）回滚到
 * confirmed——同集多次标记、其他集的提交互不牵连。旧实现任何 libraryEpoch 都会
 * 全清快照，导致无关提交连带清掉未决回滚目标（负责人 check-mark-order 的根因）。
 */
interface PendingMarkOp {
  nonce: number
  applied: PodcastEpisodeState
}
const pendingMarks = new Map<string, { confirmed?: PodcastEpisodeState; ops: PendingMarkOp[] }>()

/** 本集是否存在未决标记：权威重读不得覆盖未决的乐观状态（其他集提交触发的重读也在内） */
function pendingMarkOf(episodeId: string): boolean {
  return pendingMarks.has(episodeId)
}

/** 手动标记的乐观更新：状态立即生效，本操作提交（按 nonce）后由重读校正 */
function patchEpisodeState(episodeId: string, patch: Partial<PodcastEpisodeState>, nonce: number) {
  if (!episodeId) return
  const next = new Map(episodeStates.value)
  let entry = pendingMarks.get(episodeId)
  if (!entry) {
    entry = { confirmed: next.get(episodeId), ops: [] }
    pendingMarks.set(episodeId, entry)
  }
  const applied = {
    positionMs: 0,
    status: 'unplayed',
    lastPlayedAt: next.get(episodeId)?.lastPlayedAt ?? 0,
    ...next.get(episodeId),
    ...patch,
  } as PodcastEpisodeState
  entry.ops.push({ nonce, applied })
  next.set(episodeId, applied)
  episodeStates.value = next
}

// ==================== 数据读取 ====================

/** 首页两个区块：继续收听（收听中，按最近实际收听倒序）+ 最近更新（新增单集） */
async function loadHome() {
  homeLoading.value = true
  homeError.value = null
  try {
    const [continueReply, recent] = await Promise.all([
      podcastPlayback({ kind: 'continue_listening', limit: 20 }),
      podcastRecentUpdates(20),
    ])
    if (continueReply.kind === 'continue_listening') {
      continueEntries.value = continueReply.entries
      mergeEpisodeState(continueReply.entries)
    }
    recentUpdates.value = recent
  } catch (err) {
    // 迁移失败/数据库错误明确反馈（§3.5）；列表保留上次数据，允许重试
    homeError.value = toI18nError(err, 'podcast.libraryLoadFailed')
    console.error('[podcast] load home failed:', err)
  } finally {
    homeLoading.value = false
  }
}

/**
 * 收听历史查询：标题/节目名子串搜索（后端实现），按最后收听倒序，分页加载。
 * 乱序防护：仅最新一次请求允许写回结果（快速输入/连续翻页时旧响应丢弃，AC-10）。
 */
async function loadHistory(options: { append?: boolean } = {}) {
  const token = ++historySeq
  const offset = options.append ? historyEntries.value.length : 0
  historyLoading.value = true
  if (!options.append) historyError.value = null
  try {
    const reply = await podcastPlayback({
      kind: 'history',
      query: historyQuery.value,
      limit: PODCAST_HISTORY_PAGE_SIZE,
      offset,
    })
    if (token !== historySeq) return // 旧响应不覆盖新查询（AC-10）
    if (reply.kind !== 'history') return
    historyTotal.value = reply.total
    historyEntries.value = options.append
      ? [...historyEntries.value, ...reply.entries]
      : reply.entries
    mergeEpisodeState(reply.entries)
  } catch (err) {
    if (token !== historySeq) return
    historyError.value = toI18nError(err, 'podcast.historyLoadFailed')
    console.error('[podcast] load history failed:', err)
  } finally {
    if (token === historySeq) historyLoading.value = false
  }
}

function loadMoreHistory() {
  if (historyEntries.value.length >= historyTotal.value || historyLoading.value) return
  void loadHistory({ append: true })
}

/** 刷新状态表（过期判断、最近成功时间与失败原因的展示源） */
async function loadRefreshStates() {
  try {
    refreshStates.value = await podcastRefreshStates(staleAfterMs)
  } catch (err) {
    console.error('[podcast] load refresh states failed:', err)
  }
}

// ==================== 内容刷新（§3.4） ====================

/**
 * 单节目内容增量刷新：同一节目在途请求合并复用（Promise 级去重），
 * 失败保留缓存并抛出脱敏错误，由调用方展示反馈。
 */
async function refreshShowContent(rssUrl: string): Promise<EpisodesPayload> {
  const inFlight = contentRefreshInFlight.get(rssUrl)
  if (inFlight) return inFlight
  const task = fetchEpisodes(rssUrl).finally(() => {
    contentRefreshInFlight.delete(rssUrl)
  })
  contentRefreshInFlight.set(rssUrl, task)
  return task
}

/** 全库刷新：后端单链路（限流 + 同节目合并），返回最新刷新状态（AC-09/AC-15 幂等由后端事务保证） */
async function refreshAllShows(): Promise<PodcastRefreshState[]> {
  const states = await refreshPodcastLibrary()
  refreshStates.value = states
  await loadHome()
  return states
}

/**
 * 启动/运行期过期刷新：只刷新超过阈值的订阅（后端同节目合并 + 全库限流）。
 * 失败不弹出打断式提示：错误记录在刷新状态与 autoRefreshError，可手动重试。
 */
async function refreshStaleSubscriptions(): Promise<void> {
  if (autoRefreshing.value) return
  autoRefreshing.value = true
  autoRefreshError.value = null
  try {
    const states = await podcastRefreshStates(staleAfterMs)
    refreshStates.value = states
    const stale = states.filter(s => s.stale)
    const results = await Promise.allSettled(stale.map(s => refreshShowContent(s.rss_url)))
    const failures = results.filter(r => r.status === 'rejected')
    if (failures.length > 0) {
      const first = failures[0] as PromiseRejectedResult
      autoRefreshError.value = {
        key: 'podcast.autoRefreshFailed',
        message: first.reason instanceof Error ? first.reason.message : String(first.reason),
      }
    }
    await loadHome()
    await loadRefreshStates()
  } catch (err) {
    autoRefreshError.value = toI18nError(err, 'podcast.autoRefreshFailed')
    console.error('[podcast] stale refresh failed:', err)
  } finally {
    autoRefreshing.value = false
  }
}

/** 启动接入（App.vue）：立即检查一次过期订阅，并按周期（默认 60 分钟）持续检查 */
function startAutoRefresh(options: { intervalMs?: number; staleAfterMs?: number } = {}) {
  if (options.staleAfterMs) staleAfterMs = options.staleAfterMs
  const intervalMs = options.intervalMs ?? DEFAULT_REFRESH_INTERVAL_MS
  stopAutoRefresh()
  void refreshStaleSubscriptions()
  autoRefreshTimer = setInterval(() => {
    void refreshStaleSubscriptions()
  }, intervalMs)
}

function stopAutoRefresh() {
  if (autoRefreshTimer) {
    clearInterval(autoRefreshTimer)
    autoRefreshTimer = null
  }
}

// ==================== 手动标记 / 历史维护（复用播放器串行队列，AC-12/AC-15） ====================

function markEpisodeFinished(ep: PodcastEpisode) {
  patchEpisodeState(ep.id ?? '', { status: 'finished' }, player.markEpisodeFinished(ep))
}

function markEpisodeUnplayed(ep: PodcastEpisode) {
  patchEpisodeState(
    ep.id ?? '',
    { status: 'unplayed', positionMs: 0 },
    player.markEpisodeUnplayed(ep)
  )
}

function resetEpisodeProgress(ep: PodcastEpisode) {
  patchEpisodeState(
    ep.id ?? '',
    { status: 'unplayed', positionMs: 0 },
    player.resetEpisodeProgress(ep)
  )
}

/** 移除单条历史：会话删除、进度保留（后端语义）；旧写入由代次屏障拒绝（AC-12） */
function removeEpisodeHistory(ep: PodcastEpisode) {
  player.removeEpisodeHistory(ep)
}

/** 清空历史：删除全部会话、保留全部进度；确认文案须说明该区别（§3.1） */
function clearHistory() {
  player.clearPlaybackHistory()
}

// ==================== 共享副作用装配（幂等：多消费者共用一份监听） ====================

let libraryWired = false

/** 播放状态变更代次（标记/删除/清空成功）到达后重读列表与快照，保持 UI 与库一致 */
function ensureLibraryWiring() {
  if (libraryWired) return
  libraryWired = true
  watch(player.libraryEpoch, () => {
    // 标记/删除/清空已提交：重读给出与库一致的权威状态；
    // 未决标记的乐观状态由 pendingMarkOf 保护，不随这次重读被覆盖
    void loadHome()
    void loadHistory()
    void loadRefreshStates()
  })
  // 单个标记提交成功（播放器 FIFO 的 marked 回执）：按 nonce 只确认本操作，
  // 同集后续操作与其他集的未决状态不受影响
  watch(player.markCommitted, receipt => {
    if (!receipt) return
    const entry = pendingMarks.get(receipt.episodeId)
    if (!entry) return
    const index = entry.ops.findIndex(op => op.nonce === receipt.nonce)
    if (index === -1) return
    entry.confirmed = entry.ops[index].applied
    entry.ops.splice(0, index + 1) // FIFO：之前的同集操作都已落定
    if (entry.ops.length === 0) pendingMarks.delete(receipt.episodeId)
  })
  // 手动标记/删历史/清空最终失败：写入已被丢弃、不会自动重试——无论播放器是否打开
  // 都显式反馈（§3.5），不得静默或声称「下次播放自动重试」；标记类再回滚乐观状态
  watch(player.markFailed, failure => {
    if (!failure) return
    notify(tt('podcast.libraryWriteFailed'), 'error')
    const entry = pendingMarks.get(failure.episodeId)
    if (!entry) return
    const index = entry.ops.findIndex(op => op.nonce === failure.nonce)
    if (index === -1) return
    entry.ops.splice(0, index + 1)
    const next = new Map(episodeStates.value)
    if (entry.confirmed) next.set(failure.episodeId, entry.confirmed)
    else next.delete(failure.episodeId)
    episodeStates.value = next
    if (entry.ops.length === 0) pendingMarks.delete(failure.episodeId)
  })
  // 搜索防抖：输入停顿后自动查询，回车立即查询
  watch(historyQuery, () => {
    if (historySearchTimer) clearTimeout(historySearchTimer)
    historySearchTimer = setTimeout(() => void loadHistory(), 300)
  })
}

// ==================== 视图共用格式化（进度/剩余时长/日期；状态快照按稳定 ID 索引） ====================

const DATE_LOCALES: Record<string, string> = { zh: 'zh-CN', en: 'en-US' }

/** RSS 时长字符串 → 毫秒；无法解析返回 null（未知时长不计算百分比，§3.2） */
function durationMsOf(ep: PodcastEpisode): number | null {
  const raw = ep.duration?.trim()
  if (!raw) return null
  if (/^\d+(?:\.\d+)?$/.test(raw)) return Math.round(Number(raw) * 1000)
  const parts = raw.split(':').map(part => Number.parseInt(part, 10))
  if (parts.length === 0 || parts.length > 3 || parts.some(Number.isNaN)) return null
  const [seconds, minutes = 0, hours = 0] = parts.reverse()
  return ((hours * 60 + minutes) * 60 + seconds) * 1000
}

function episodeStateOf(ep: PodcastEpisode): PodcastEpisodeState | undefined {
  return ep.id ? episodeStates.value.get(ep.id) : undefined
}

function formatClock(ms: number): string {
  const total = Math.max(0, Math.round(ms / 1000))
  const seconds = total % 60
  const minutes = Math.floor(total / 60) % 60
  const hours = Math.floor(total / 3600)
  const mm = String(minutes).padStart(2, '0')
  const ss = String(seconds).padStart(2, '0')
  return hours > 0 ? `${hours}:${mm}:${ss}` : `${mm}:${ss}`
}

/** 已播进度百分比：未知总时长返回 null（UI 不计算百分比） */
function progressPercentOf(ep: PodcastEpisode): number | null {
  const state = episodeStateOf(ep)
  if (!state) return null
  const total = durationMsOf(ep)
  if (total === null || total <= 0) return null
  return Math.min(100, Math.max(0, (state.positionMs / total) * 100))
}

/** 剩余时长文案：未知时长返回 null（显示未知状态） */
function remainingTextOf(ep: PodcastEpisode): string | null {
  const state = episodeStateOf(ep)
  if (!state) return null
  const total = durationMsOf(ep)
  if (total === null || total <= 0) return null
  const remaining = Math.max(0, total - state.positionMs)
  if (remaining <= 0) return null
  return tt('podcast.remaining', { time: formatClock(remaining) })
}

function localeTag(): string {
  try {
    const locale = i18n.global.locale
    return DATE_LOCALES[(typeof locale === 'string' ? locale : locale.value) ?? ''] ?? 'en-US'
  } catch {
    return 'en-US'
  }
}

function formatDateTime(ts: number): string {
  if (!ts) return ''
  return new Date(ts).toLocaleString(localeTag())
}

function formatRelativeDate(ts: number): string {
  if (!ts) return ''
  const diffDays = Math.floor((Date.now() - ts) / 86_400_000)
  if (diffDays < 1) return tt('podcast.lastPlayedToday')
  if (diffDays < 2) return tt('podcast.lastPlayedYesterday')
  return new Date(ts).toLocaleDateString(localeTag())
}

// ==================== 对外入口 ====================

export function usePodcastLibrary() {
  const errorTexts = computed(() => ({
    home: errorText(homeError.value),
    history: errorText(historyError.value),
    autoRefresh: errorText(autoRefreshError.value),
  }))

  ensureLibraryWiring()

  function submitHistorySearch() {
    if (historySearchTimer) {
      clearTimeout(historySearchTimer)
      historySearchTimer = null
    }
    void loadHistory()
  }

  return {
    // 首页
    continueEntries,
    recentUpdates,
    homeLoading,
    homeError,
    // 历史
    historyEntries,
    historyTotal,
    historyQuery,
    historyLoading,
    historyError,
    historyPageSize: PODCAST_HISTORY_PAGE_SIZE,
    // 单集状态 / 刷新状态
    episodeStates,
    refreshStates,
    autoRefreshing,
    // 文案
    errorTexts,
    // 视图格式化（进度 / 剩余时长 / 日期）
    durationMsOf,
    episodeStateOf,
    progressPercentOf,
    remainingTextOf,
    formatDateTime,
    formatRelativeDate,
    // 读取
    loadHome,
    loadHistory,
    loadMoreHistory,
    submitHistorySearch,
    mergeProgressStates,
    loadRefreshStates,
    // 刷新
    refreshShowContent,
    refreshAllShows,
    refreshStaleSubscriptions,
    startAutoRefresh,
    stopAutoRefresh,
    // 标记与历史维护
    markEpisodeFinished,
    markEpisodeUnplayed,
    resetEpisodeProgress,
    removeEpisodeHistory,
    clearHistory,
  }
}
