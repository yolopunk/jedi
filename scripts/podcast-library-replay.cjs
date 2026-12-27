// Offline replay for the Podcast listening library (P5).
//
// Exercises the REAL frontend modules — src/composables/usePodcastLibrary.ts,
// src/composables/usePodcastManager.ts, src/composables/useAudioPlayer.ts and
// src/api/podcast.ts — against a faithful in-process simulation of the P1–P3
// Rust backend (src-tauri/src/api/podcast/{library,refresh}.rs): stable episode
// identity (GUID first, unique-audio-URL fallback, ambiguous sources never
// merge), transactional episode sync, conditional refresh (304 / failure
// retention), refresh states, history aggregation with cross-show search and
// continue-listening. IPC, network and time are simulated; no processes, no
// real database, no network.
//
// Covered acceptance criteria (docs/podcast-sqlite-requirements.md §6):
//  AC-07 same GUID with changed title/audio URL keeps one episode ID, one
//        history entry and the saved resume position;
//  AC-08 same URL with different GUIDs, several GUID-less items and ambiguous
//        fallback identities never merge or cross-write;
//  AC-09 incremental refresh inserts a new episode once, repeated refresh and
//        304 change no business data, RSS rolling eviction keeps old episodes,
//        progress and history;
//  AC-10 with failing refresh the cache stays browsable (history included),
//        errors surface with a retry, and fast show switches with out-of-order
//        responses never let an old response pollute the current view;
//  AC-12 removing one entry / clearing history while old playback writes are
//        queued cannot resurrect history; progress is kept; the next real
//        playback recreates history;
//  AC-13 unsubscribing keeps history, progress and the local cache; re-reading
//        the same show restores the same IDs (resubscribe);
//  AC-15 read/write failures surface understandable errors and recover; the
//        same update replayed never duplicates subscriptions, episodes or
//        listening totals.
//  §4.1 stable subscription/episode IDs attribute the playing indicator and
//        drive media binding: a stale detail snapshot plays the latest same-ID
//        payload returned by prepare (the old audio URL never reaches the
//        audio element), a refresh during playback never swaps the source,
//        and a late prepare reply never overwrites a switched binding
//        (formal version of check-episode-identity.cjs).
//
// The playback write chain (generation barrier, seq idempotency, retry) is
// covered by podcast-player-replay.cjs; this file drives the library-level
// behavior on top of the same backend semantics.

const assert = require('node:assert/strict')
const P = require('./podcast-player-replay.cjs')

const { realSleep, flushMicrotasks } = P

// ---------- 组装真实前端代码 + 模拟 IPC（全部单例共享一份 api/player 模块） ----------

function createLibraryBackend() {
  const subscriptions = new Map() // rss_url -> subscription row（含 cancelled）
  const episodes = new Map() // episode_id -> episode row
  const progress = new Map() // episode_id -> { position_ms, status, generation, revision, last_played_at }
  const sessions = new Map() // session_id -> session row
  const requestLog = [] // { cmd, url? }
  const behavior = { failPlayback: 0, failAll: false }
  const fetchProfiles = new Map() // rss_url -> profile
  let runToken = 'run-1'
  let recoveredRun = null
  let clock = 1_700_000_000_000
  let subCounter = 0
  let epCounter = 0
  let sessionCounter = 0

  const now = () => (clock += 13)

  function profileOf(rssUrl) {
    let profile = fetchProfiles.get(rssUrl)
    if (!profile) {
      profile = {
        items: [],
        etag: null,
        lastModified: null,
        mode: 'ok', // ok | notmodified | down | invalid
        delayMs: 0,
        failures: 0, // 接下来 N 次 fetch 直接网络失败
        fetchCount: 0,
        channel: null, // X5：本次响应携带的频道级元数据（title/description/image_url）
      }
      fetchProfiles.set(rssUrl, profile)
    }
    return profile
  }

  const genOf = id =>
    progress.get(id) ?? {
      position_ms: 0,
      status: 'unplayed',
      generation: 0,
      revision: 0,
      last_played_at: 0,
    }

  function requireGeneration(episodeId, generation) {
    const row = progress.get(episodeId)
    if (!row) throw new Error('该单集尚未获取续播状态，无法定位播放代次')
    if (row.generation !== generation) throw new Error('播放代次已失效，请重新获取续播状态')
  }

  function requireNonNegative(name, value) {
    if (value < 0) throw new Error(`非法播放参数：${name} 不能为负数`)
  }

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

  function episodeDto(row) {
    const sub = subscriptions.get(row.subscription_id_rss)
    return {
      id: row.id,
      // X6 §4.1：稳定订阅 ID 随单集 DTO 贯穿（指示灯归属不凭节目标题改投）
      subscription_id: sub ? sub.id : '',
      title: row.title,
      audio_url: row.audio_url,
      guid: row.guid ?? '',
      link: row.link,
      image_url: row.image_url,
      description: row.description,
      show_notes: row.show_notes,
      podcast_name: sub ? sub.title : row.podcast_name,
      author: row.author,
      episode_number: row.episode_number ?? null,
      pub_date: row.pub_date ?? null,
      duration: row.duration ?? null,
      chapters: [],
      is_paid: row.is_paid,
    }
  }

  function episodesOf(rssUrl) {
    return [...episodes.values()].filter(e => e.subscription_id_rss === rssUrl)
  }

  function sortedByPubDateDesc(list) {
    return [...list].sort((a, b) => {
      const ta = a.pub_date ? Date.parse(a.pub_date) : NaN
      const tb = b.pub_date ? Date.parse(b.pub_date) : NaN
      if (Number.isNaN(ta) && Number.isNaN(tb)) return a.id < b.id ? -1 : 1
      if (Number.isNaN(ta)) return 1
      if (Number.isNaN(tb)) return -1
      return tb - ta
    })
  }

  function localPayload(rssUrl) {
    const sub = subscriptions.get(rssUrl)
    if (!sub) {
      return { episodes: [], pay_type: 'FREE', paid_episode_count: 0, progress: [] }
    }
    const episodes = sortedByPubDateDesc(episodesOf(rssUrl)).map(episodeDto)
    // 对照 library.rs episode_progress_rows：订阅级单条批量读（无逐集 IPC、无 200 上限），
    // 只有已写进度行的单集出现；listened_ms 为该集全部会话快照之和
    const progressRows = []
    for (const ep of episodes) {
      const state = progress.get(ep.id)
      if (!state) continue
      const listened = [...sessions.values()]
        .filter(s => s.episode_id === ep.id)
        .reduce((sum, s) => sum + s.listened_ms, 0)
      progressRows.push({
        episode_id: ep.id,
        position_ms: state.position_ms,
        status: state.status,
        last_played_at: state.last_played_at ?? 0,
        listened_ms: listened,
      })
    }
    return {
      episodes,
      pay_type: sub.pay_type,
      paid_episode_count: sub.paid_episode_count,
      progress: progressRows,
    }
  }

  // ==================== 稳定身份同步（对照 refresh_episodes_from_rss_with_conditions） ====================

  const normalizeGuid = guid => {
    const trimmed = (guid ?? '').trim()
    return trimmed === '' ? null : trimmed
  }

  function episodeContent(row) {
    return JSON.stringify([
      row.description,
      row.show_notes,
      row.link,
      row.image_url,
      row.author,
      row.episode_number ?? null,
      row.duration ?? null,
      row.chapters,
    ])
  }

  /** 批次内每个音频地址的“身份”数：不同非空 GUID 各计一个，缺失 GUID 合计一个（AC-08） */
  function batchUrlIdentities(items) {
    const counted = new Map()
    for (const item of items) {
      const entry = counted.get(item.audio_url) ?? { guids: new Set(), guidless: false }
      const guid = normalizeGuid(item.guid)
      if (guid) entry.guids.add(guid)
      else entry.guidless = true
      counted.set(item.audio_url, entry)
    }
    return new Map([...counted].map(([url, e]) => [url, e.guids.size + (e.guidless ? 1 : 0)]))
  }

  function buildIndex(rssUrl) {
    const index = { rows: new Map(), byGuid: new Map(), byUrl: new Map() }
    for (const row of episodesOf(rssUrl)) {
      const identity = {
        id: row.id,
        guid: row.guid ?? null,
        audio_url: row.audio_url,
        title: row.title,
        pub_date: row.pub_date ?? null,
        is_paid: row.is_paid,
        content: episodeContent(row),
      }
      if (identity.guid) index.byGuid.set(identity.guid, row.id)
      const list = index.byUrl.get(row.audio_url) ?? []
      list.push(row.id)
      index.byUrl.set(row.audio_url, list)
      index.rows.set(row.id, identity)
    }
    return index
  }

  const unclaimedOnUrl = (index, url, claimed) =>
    (index.byUrl.get(url) ?? [])
      .filter(id => !claimed.has(id))
      .map(id => index.rows.get(id))

  /** 对照 match_existing：GUID 优先，唯一 URL 候选回退，歧义绝不按顺序改写 */
  function matchExisting(index, claimed, urlIdentityCount, guid, item) {
    if (guid) {
      const byGuid = index.byGuid.get(guid)
      if (byGuid) return byGuid
      if (urlIdentityCount === 1) {
        const candidates = unclaimedOnUrl(index, item.audio_url, claimed).filter(
          row => row.guid === null
        )
        if (candidates.length === 1) return candidates[0].id
      }
      return null
    }
    const candidates = unclaimedOnUrl(index, item.audio_url, claimed)
    if (candidates.length === 0) return null
    if (candidates.length === 1) return candidates[0].id
    if (!item.title && !item.pub_date) return null
    const matched = candidates.filter(
      row => row.title === item.title && row.pub_date === (item.pub_date ?? null)
    )
    if (matched.length === 1) return matched[0].id
    if (matched.length === 0) return null
    const guidless = matched.filter(row => row.guid === null)
    if (guidless.length === 1) return guidless[0].id
    const content = JSON.stringify([
      item.description,
      item.show_notes,
      item.link,
      item.image_url,
      item.author,
      item.episode_number ?? null,
      item.duration ?? null,
      [],
    ])
    const identical = guidless.find(row => row.content === content)
    return identical ? identical.id : null
  }

  /**
   * 事务式同步：新集只插入一次；已存在行更新元数据并保留 ID（AC-07/AC-09）。
   * X5：频道级元数据（channelMeta）与单集在同一事务更新——付费字段归 pay、
   * status 归订阅/退订命令，刷新借不到这里复活订阅或抹付费状态。
   */
  function syncEpisodes(rssUrl, items, channelMeta) {
    const sub = subscriptions.get(rssUrl)
    if (!sub || sub.status !== 'active') {
      // 预览/已取消：不落库
      return items.map(item => ({ ...item, id: '' }))
    }
    if (channelMeta) {
      if (channelMeta.title !== undefined) sub.title = channelMeta.title
      if (channelMeta.description !== undefined) sub.description = channelMeta.description
      if (channelMeta.image_url !== undefined) sub.image_url = channelMeta.image_url
    }
    const stockDone = sub.episodes_imported_at !== null
    const index = buildIndex(rssUrl)
    const claimed = new Set()
    const urlIdentities = batchUrlIdentities(items)
    const synced = []
    for (const item of items) {
      const guid = normalizeGuid(item.guid)
      const existingId = matchExisting(index, claimed, urlIdentities.get(item.audio_url) ?? 0, guid, item)
      if (existingId) {
        claimed.add(existingId)
        const row = episodes.get(existingId)
        row.audio_url = item.audio_url
        row.title = item.title
        row.description = item.description
        row.show_notes = item.show_notes
        row.link = item.link
        row.image_url = item.image_url
        row.author = item.author
        row.episode_number = item.episode_number ?? null
        row.pub_date = item.pub_date ?? null
        row.duration = item.duration ?? null
        row.is_paid = guid ? item.is_paid : row.is_paid // 缺 GUID 不误清付费标记
        if (guid) row.guid = guid
        row.metadata_updated_at = now()
        index.byGuid.set(guid, existingId)
        synced.push(episodeDto(row))
      } else {
        const id = `ep-${++epCounter}`
        claimed.add(id)
        const row = {
          id,
          subscription_id_rss: rssUrl,
          guid,
          audio_url: item.audio_url,
          title: item.title,
          description: item.description,
          show_notes: item.show_notes,
          link: item.link,
          image_url: item.image_url,
          author: item.author,
          episode_number: item.episode_number ?? null,
          pub_date: item.pub_date ?? null,
          duration: item.duration ?? null,
          is_paid: item.is_paid,
          is_new: stockDone, // 存量导入不冒充更新（§3.4）
          first_seen_at: now(),
          metadata_updated_at: now(),
        }
        episodes.set(id, row)
        index.rows.set(id, {
          id,
          guid,
          audio_url: row.audio_url,
          title: row.title,
          pub_date: row.pub_date,
          is_paid: row.is_paid,
          content: episodeContent(row),
        })
        if (guid) index.byGuid.set(guid, id)
        synced.push(episodeDto(row))
      }
    }
    if (sub.episodes_imported_at === null) sub.episodes_imported_at = now()
    return synced
  }

  // ==================== 条件刷新链（对照 refresh.rs） ====================

  async function runFetch(rssUrl) {
    const profile = profileOf(rssUrl)
    profile.fetchCount += 1
    if (profile.delayMs > 0) await realSleep(profile.delayMs)
    if (profile.failures > 0) {
      profile.failures -= 1
      throw new Error(`Failed to fetch RSS: https://cdn.example/${rssUrl} (network down)`)
    }
    if (profile.mode === 'down') {
      throw new Error(`Failed to fetch RSS: https://cdn.example/${rssUrl} (network down)`)
    }
    if (profile.mode === 'invalid') {
      throw new Error('RSS parse error: invalid channel')
    }
    if (profile.mode === 'notmodified') return null // 304
    return {
      items: profile.items,
      etag: profile.etag,
      lastModified: profile.lastModified,
      channel: profile.channel,
    }
  }

  function recordRefreshFailure(rssUrl, rawError) {
    const sub = subscriptions.get(rssUrl)
    if (!sub) return
    // 脱敏：剥离完整地址（可能内嵌凭据，§4.2）
    sub.refresh_error = String(rawError).replace(/[a-zA-Z][a-zA-Z0-9+.-]*:\/\/[^\s"'<>)]+/g, '订阅地址')
    sub.last_checked_at = now()
  }

  async function refreshChain(rssUrl, requestedAt) {
    const sub = subscriptions.get(rssUrl)
    if (!sub) {
      // 未订阅：纯解析预览，不落库
      const fetched = await runFetch(rssUrl)
      if (!fetched) throw new Error('未订阅的地址不应返回 304')
      return {
        episodes: fetched.items.map(item => ({ ...item, id: '' })),
        pay_type: 'FREE',
        paid_episode_count: 0,
        progress: [],
      }
    }
    if (sub.status !== 'active') {
      // 已退订：不发起网络（防并发复活），返回本地缓存（AC-13）
      return localPayload(rssUrl)
    }
    if (sub.last_checked_at !== null && sub.last_checked_at >= requestedAt && !sub.refresh_error) {
      return localPayload(rssUrl) // 排队期间已有更新的成功刷新：合并复用（失败的检查不算）
    }
    let fetched
    try {
      fetched = await runFetch(rssUrl)
    } catch (err) {
      recordRefreshFailure(rssUrl, err instanceof Error ? err.message : String(err))
      throw new Error(sub.refresh_error)
    }
    if (fetched === null) {
      // 304：仅更新检查时间，业务数据不动（AC-09）；304 是成功检查，随检查清空过期错误
      sub.last_checked_at = now()
      sub.refresh_error = null
      return localPayload(rssUrl)
    }
    // 对照 Rust 同事务复查：取消后到达的内容不落库，也不推进验证器/成功时间/元数据
    const synced = syncEpisodes(rssUrl, fetched.items, fetched.channel)
    if (sub.status !== 'active') {
      return {
        episodes: synced,
        pay_type: sub.pay_type,
        paid_episode_count: sub.paid_episode_count,
        progress: localPayload(rssUrl).progress,
      }
    }
    sub.etag = fetched.etag ?? sub.etag
    sub.last_modified = fetched.lastModified ?? sub.last_modified
    const payload = {
      episodes: synced,
      pay_type: sub.pay_type,
      paid_episode_count: sub.paid_episode_count,
      progress: localPayload(rssUrl).progress,
    }
    sub.last_checked_at = now()
    sub.last_refresh_at = sub.last_checked_at
    sub.refresh_error = null
    return payload
  }

  // ==================== 播放（对照 playback.rs，含跨节目历史/继续收听） ====================

  async function handlePlayback(req) {
    requestLog.push({ cmd: 'podcast_playback', kind: req.kind, episode: req.episode_id, req })
    if (recoveredRun !== runToken) {
      recoverLeftovers()
      recoveredRun = runToken
    }
    if (behavior.failPlayback > 0) {
      behavior.failPlayback -= 1
      throw new Error('database is locked')
    }
    if (behavior.failAll) throw new Error('database is locked')

    switch (req.kind) {
      case 'prepare': {
        const row = episodes.get(req.episode_id)
        if (!row) throw new Error(`单集不存在或尚未入库: ${req.episode_id}`)
        const state = genOf(req.episode_id)
        state.generation += 1
        state.revision += 1
        progress.set(req.episode_id, state)
        const total = [...sessions.values()]
          .filter(s => s.episode_id === req.episode_id)
          .reduce((sum, s) => sum + s.listened_ms, 0)
        return {
          kind: 'prepared',
          episode: episodeDto(row),
          generation: state.generation,
          position_ms: state.position_ms,
          status: state.status,
          total_listened_ms: total,
        }
      }
      case 'start': {
        requireGeneration(req.episode_id, req.generation)
        requireNonNegative('position_ms', req.position_ms)
        const existing = [...sessions.values()].filter(
          s => s.episode_id === req.episode_id && s.generation === req.generation
        )
        const open = existing.find(s => s.open)
        if (open) return { kind: 'started', session_id: open.id, generation: req.generation }
        const startPosition =
          existing.length > 0 ? genOf(req.episode_id).position_ms : req.position_ms
        const id = `session-${++sessionCounter}`
        const ts = now()
        sessions.set(id, {
          id,
          episode_id: req.episode_id,
          generation: req.generation,
          run: runToken,
          open: true,
          started_at: ts,
          updated_at: ts,
          start_position_ms: startPosition,
          last_position_ms: startPosition,
          listened_ms: 0,
          last_seq: 0,
          ended_at: null,
          end_position_ms: null,
          end_reason: null,
        })
        const state = genOf(req.episode_id)
        state.position_ms = startPosition
        state.status = 'in_progress'
        state.last_played_at = ts
        progress.set(req.episode_id, state)
        return { kind: 'started', session_id: id, generation: req.generation }
      }
      case 'checkpoint': {
        requireGeneration(req.episode_id, req.generation)
        requireNonNegative('position_ms', req.position_ms)
        requireNonNegative('listened_ms', req.listened_ms)
        const s = sessions.get(req.session_id)
        if (!s || !s.open || s.episode_id !== req.episode_id) {
          throw new Error('收听会话不存在或已结算')
        }
        if (s.generation !== req.generation) throw new Error('播放代次已失效，请重新获取续播状态')
        if (req.seq < s.last_seq) {
          throw new Error(`已拒绝过期的播放写入（修订号 ${req.seq} 落后于 ${s.last_seq}）`)
        }
        if (req.seq === s.last_seq) {
          // 幂等重放：快照语义回读当前值，不重复累计（AC-15）
          const state = genOf(req.episode_id)
          return {
            kind: 'applied',
            position_ms: state.position_ms,
            listened_ms: s.listened_ms,
            status: state.status,
            revision: state.revision,
          }
        }
        if (req.listened_ms < s.listened_ms) {
          throw new Error('已拒绝累计收听时长回退的写入')
        }
        const ts = now()
        s.last_position_ms = req.position_ms
        s.listened_ms = req.listened_ms
        s.last_seq = req.seq
        s.updated_at = ts
        const state = genOf(req.episode_id)
        state.position_ms = req.position_ms
        state.status = 'in_progress'
        state.last_played_at = ts
        state.revision += 1
        progress.set(req.episode_id, state)
        return {
          kind: 'applied',
          position_ms: req.position_ms,
          listened_ms: req.listened_ms,
          status: state.status,
          revision: state.revision,
        }
      }
      case 'settle': {
        requireGeneration(req.episode_id, req.generation)
        requireNonNegative('position_ms', req.position_ms)
        requireNonNegative('listened_ms', req.listened_ms)
        const s = sessions.get(req.session_id)
        if (!s || s.episode_id !== req.episode_id) throw new Error('收听会话不存在')
        if (s.generation !== req.generation) throw new Error('播放代次已失效，请重新获取续播状态')
        const state = genOf(req.episode_id)
        if (!s.open) {
          // 已结算会话：同/更旧修订号是重试回放（幂等回读）；更高修订号拒绝（AC-15）
          if (req.seq <= s.last_seq) {
            return {
              kind: 'settled',
              position_ms: s.end_position_ms ?? state.position_ms,
              listened_ms: s.listened_ms,
              status: state.status,
            }
          }
          throw new Error('收听会话已结算，无法接受更新的修订号')
        }
        if (req.seq <= s.last_seq) {
          throw new Error(
            `已拒绝过期或同序号的结算写入（修订号 ${req.seq} 必须严格大于已确认 ${s.last_seq}）`
          )
        }
        if (req.listened_ms < s.listened_ms) {
          throw new Error('已拒绝累计收听时长回退的结算')
        }
        const ts = now()
        s.open = false
        s.ended_at = ts
        s.end_position_ms = req.position_ms
        s.listened_ms = req.listened_ms
        s.last_seq = req.seq
        s.end_reason = req.reason
        s.updated_at = ts
        state.position_ms = req.position_ms
        state.status = req.reason === 'ended' ? 'finished' : 'in_progress'
        state.last_played_at = ts
        if (req.reason === 'switched' || req.reason === 'stopped') state.generation += 1
        state.revision += 1
        progress.set(req.episode_id, state)
        return {
          kind: 'settled',
          position_ms: req.position_ms,
          listened_ms: req.listened_ms,
          status: state.status,
        }
      }
      case 'mark_finished':
      case 'mark_unplayed':
      case 'reset_progress': {
        const row = episodes.get(req.episode_id)
        if (!row) throw new Error(`单集不存在或尚未入库: ${req.episode_id}`)
        const state = genOf(req.episode_id)
        if (req.kind === 'mark_finished') state.status = 'finished'
        else {
          state.status = 'unplayed'
          state.position_ms = 0
        }
        state.generation += 1
        state.revision += 1
        progress.set(req.episode_id, state)
        const ts = now()
        for (const s of sessions.values()) {
          if (s.episode_id === req.episode_id && s.open) {
            s.open = false
            s.ended_at = ts
            s.end_position_ms = s.last_position_ms
            s.end_reason = 'manual_status'
          }
        }
        return { kind: 'marked', status: state.status, position_ms: state.position_ms }
      }
      case 'remove_history': {
        for (const [id, s] of [...sessions]) {
          if (s.episode_id === req.episode_id) sessions.delete(id)
        }
        const state = genOf(req.episode_id)
        state.generation += 1
        state.revision += 1
        progress.set(req.episode_id, state)
        return { kind: 'history_removed', episode_id: req.episode_id }
      }
      case 'clear_history': {
        const removed = sessions.size
        for (const [id] of [...sessions]) sessions.delete(id)
        for (const state of progress.values()) {
          state.generation += 1
          state.revision += 1
        }
        return { kind: 'history_cleared', sessions_removed: removed }
      }
      case 'history': {
        // 按单集聚合 + 标题/节目名子串搜索 + 分页；已退订节目保留（AC-13）
        const query = (req.query ?? '').toLowerCase()
        const limit = Math.min(Math.max(req.limit ?? 50, 1), 200)
        const offset = Math.max(req.offset ?? 0, 0)
        const byEpisode = new Map()
        for (const s of sessions.values()) {
          const agg = byEpisode.get(s.episode_id) ?? { listened: 0, last: 0 }
          agg.listened += s.listened_ms
          agg.last = Math.max(agg.last, s.updated_at)
          byEpisode.set(s.episode_id, agg)
        }
        const all = [...byEpisode]
          .map(([episodeId, agg]) => {
            const row = episodes.get(episodeId)
            if (!row) return null
            const sub = subscriptions.get(row.subscription_id_rss)
            return {
              episode: episodeDto(row),
              subscription_id: sub ? sub.id : '',
              subscription_title: sub ? sub.title : '',
              subscription_status: sub ? sub.status : 'cancelled',
              last_played_at: agg.last,
              position_ms: genOf(episodeId).position_ms,
              status: genOf(episodeId).status,
              listened_ms: agg.listened,
            }
          })
          .filter(Boolean)
          .filter(
            entry =>
              query === '' ||
              entry.episode.title.toLowerCase().includes(query) ||
              entry.subscription_title.toLowerCase().includes(query)
          )
          .sort((a, b) => b.last_played_at - a.last_played_at)
        return { kind: 'history', entries: all.slice(offset, offset + limit), total: all.length }
      }
      case 'continue_listening': {
        const limit = Math.min(Math.max(req.limit ?? 20, 1), 200)
        const list = [...episodes.values()]
          .map(row => ({ row, state: progress.get(row.id) }))
          .filter(({ state }) => state && state.status === 'in_progress')
          .sort((a, b) => b.state.last_played_at - a.state.last_played_at)
          .slice(0, limit)
          .map(({ row, state }) => {
            const sub = subscriptions.get(row.subscription_id_rss)
            return {
              episode: episodeDto(row),
              subscription_id: sub ? sub.id : '',
              subscription_title: sub ? sub.title : '',
              last_played_at: state.last_played_at,
              position_ms: state.position_ms,
              status: state.status,
            }
          })
        return { kind: 'continue_listening', entries: list }
      }
      default:
        throw new Error(`replay: unhandled request kind ${req.kind}`)
    }
  }

  async function handle(cmd, args) {
    requestLog.push({ cmd, url: args?.rssUrl })
    if (behavior.failAll) throw new Error('database is locked')
    switch (cmd) {
      case 'podcast_playback':
        return handlePlayback(args.req)
      case 'get_subscriptions':
        return [...subscriptions.values()]
          .filter(s => s.status === 'active')
          .map(subscriptionDto)
      case 'save_subscription': {
        // 保守去重：同一 RSS 地址恢复原记录（重新订阅不重建身份，AC-13）
        const incoming = args.sub
        let sub = subscriptions.get(incoming.rss_url)
        if (!sub) {
          sub = {
            id: `sub-${++subCounter}`,
            rss_url: incoming.rss_url,
            title: incoming.title,
            description: incoming.description,
            image_url: incoming.image_url,
            website: incoming.website,
            categories: incoming.categories,
            language: incoming.language,
            copyright: incoming.copyright,
            author: incoming.author,
            owner_name: incoming.owner_name,
            owner_email: incoming.owner_email,
            podcast_type: incoming.podcast_type,
            pay_type: incoming.pay_type ?? 'FREE',
            paid_episode_count: incoming.paid_episode_count ?? 0,
            status: 'active',
            etag: null,
            last_modified: null,
            last_checked_at: null,
            last_refresh_at: null,
            refresh_error: null,
            episodes_imported_at: null,
          }
          subscriptions.set(incoming.rss_url, sub)
        } else {
          Object.assign(sub, { ...incoming, pay_type: incoming.pay_type ?? sub.pay_type })
          sub.status = 'active' // 重新订阅恢复既有关系
        }
        return [...subscriptions.values()].filter(s => s.status === 'active').map(subscriptionDto)
      }
      case 'remove_subscription': {
        const sub = subscriptions.get(args.rssUrl)
        if (sub) sub.status = 'cancelled' // 历史与进度保留（AC-13）
        return [...subscriptions.values()].filter(s => s.status === 'active').map(subscriptionDto)
      }
      case 'refresh_subscription': {
        // X5：与 fetch_episodes 共用同一条条件刷新链（同节目互斥/ETag/限流合并），
        // 频道元数据与单集在同一次刷新里更新；已退订不发起网络、绝不复活（AC-13）
        const sub = subscriptions.get(args.rssUrl)
        if (!sub) throw new Error('订阅不存在')
        await refreshChain(args.rssUrl, now())
        return subscriptionDto(sub)
      }
      case 'fetch_episodes':
        return refreshChain(args.rssUrl, now())
      case 'podcast_local_episodes':
        return localPayload(args.rssUrl)
      case 'podcast_recent_updates': {
        const limit = args.limit ?? 20
        const list = [...episodes.values()]
          .filter(e => e.is_new && subscriptions.get(e.subscription_id_rss)?.status === 'active')
          .map(episodeDto)
        return sortedByPubDateDesc(list).slice(0, limit)
      }
      case 'podcast_refresh_states': {
        const staleAfterMs = args.staleAfterMs ?? 60 * 60 * 1000
        return [...subscriptions.values()]
          .filter(s => s.status === 'active')
          .map(sub => ({
            subscription_id: sub.id,
            rss_url: sub.rss_url,
            title: sub.title,
            last_checked_at: sub.last_checked_at,
            last_refresh_at: sub.last_refresh_at,
            refresh_error: sub.refresh_error,
            stale:
              sub.last_checked_at === null || now() - sub.last_checked_at > staleAfterMs,
          }))
      }
      case 'refresh_podcast_library': {
        const urls = [...subscriptions.values()]
          .filter(s => s.status === 'active')
          .map(s => s.rss_url)
        const requestedAt = now()
        await Promise.allSettled(urls.map(url => refreshChain(url, requestedAt)))
        return [...subscriptions.values()]
          .filter(s => s.status === 'active')
          .map(sub => ({
            subscription_id: sub.id,
            rss_url: sub.rss_url,
            title: sub.title,
            last_checked_at: sub.last_checked_at,
            last_refresh_at: sub.last_refresh_at,
            refresh_error: sub.refresh_error,
            stale: false,
          }))
      }
      default:
        throw new Error(`replay: unexpected command ${cmd}`)
    }
  }

  function subscriptionDto(sub) {
    return {
      id: sub.id,
      title: sub.title,
      rss_url: sub.rss_url,
      description: sub.description,
      image_url: sub.image_url,
      website: sub.website,
      categories: sub.categories,
      language: sub.language,
      copyright: sub.copyright,
      author: sub.author,
      owner_name: sub.owner_name,
      owner_email: sub.owner_email,
      podcast_type: sub.podcast_type,
      pay_type: sub.pay_type,
      paid_episode_count: sub.paid_episode_count,
    }
  }

  return {
    behavior,
    requestLog,
    fetchProfiles,
    subscriptions,
    episodes,
    progress,
    sessions,
    profileOf,
    nowMs: now,
    newRun() {
      runToken = `run-${Number(runToken.slice(4)) + 1}`
    },
    openSessionsOf(episodeId) {
      return [...sessions.values()].filter(s => s.episode_id === episodeId && s.open)
    },
    sessionsOf(episodeId) {
      return [...sessions.values()].filter(s => s.episode_id === episodeId)
    },
    setLastChecked(rssUrl, at) {
      const sub = subscriptions.get(rssUrl)
      if (sub) sub.last_checked_at = at
    },
    handle,
  }
}

// ---------- 世界装配：一份 api / player 单例贯穿 composable、manager 与播放器 ----------

const STORAGE_MOCK = {
  useStorage: () => ({
    getItem: async () => null,
    setItem: async () => {},
    removeItem: async () => {},
  }),
}

function makeI18nMock() {
  const t = (key, params) =>
    key + (params && Object.keys(params).length ? ` ${JSON.stringify(params)}` : '')
  return t
}

const disposers = []
function buildLibraryWorld(backend) {
  const api = P.load('src/api/podcast.ts', {
    '@tauri-apps/api/core': {
      invoke: async (cmd, args) => backend.handle(cmd, args ?? {}),
    },
  })
  const t = makeI18nMock()
  const vue = require('vue')
  const playerModule = P.load('src/composables/useAudioPlayer.ts', {
    vue,
    '@/api/podcast': api,
    '@/composables/useStorage': STORAGE_MOCK,
    '@/i18n': { default: { global: { t } } },
  })
  // 全局通知单例：库/管理器共用一份，测试据此断言「无播放器时失败可见」
  const notificationModule = P.load('src/composables/useAppNotification.ts', { vue })
  const libraryModule = P.load('src/composables/usePodcastLibrary.ts', {
    vue,
    '@/api/podcast': api,
    '@/composables/useAudioPlayer': playerModule,
    '@/composables/useAppNotification': notificationModule,
    '@/i18n': { default: { global: { t } } },
  })
  const managerModule = P.load('src/composables/usePodcastManager.ts', {
    vue,
    'vue-i18n': { useI18n: () => ({ t }) },
    '@/api/podcast': api,
    '@/composables/useAudioPlayer': playerModule,
    '@/composables/usePodcastLibrary': libraryModule,
    '@/composables/useAppNotification': notificationModule,
  })
  // 播放器世界复用同一 playerModule（buildWorld 支持注入），共享播放队列与代次状态
  const playerWorld = P.buildWorld(backend, { api, playerModule })
  const library = libraryModule.usePodcastLibrary()
  disposers.push(library.stopAutoRefresh)
  const manager = managerModule.usePodcastManager()
  const notification = notificationModule.useAppNotification()
  disposers.push(notification.dismiss)
  return { api, playerModule, player: playerWorld.player, audio: playerWorld.audio, library, manager, notification, backend }
}

// ---------- fixture ----------

function subscriptionFixture(rssUrl, title) {
  return {
    title,
    rss_url: rssUrl,
    description: `Simulated show ${title}`,
    image_url: `https://cdn.example/${rssUrl}/cover.jpg`,
    website: '',
    categories: [],
    language: '',
    copyright: '',
    author: '',
    owner_name: '',
    owner_email: '',
    podcast_type: '',
    pay_type: 'FREE',
    paid_episode_count: 0,
  }
}

function itemFixture(guid, url, title, { pubDate, duration } = {}) {
  return {
    id: '',
    title,
    audio_url: url,
    guid,
    link: '',
    image_url: '',
    description: `desc of ${title}`,
    show_notes: '',
    podcast_name: '',
    author: '',
    chapters: [],
    pub_date: pubDate ?? '2026-12-01T00:00:00Z',
    duration: duration ?? '01:00:00',
    is_paid: false,
  }
}

/** 等待播放写入与代次回执彻底落定 */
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

/** 等待一轮 watch/防抖触发的列表重读完成 */
async function settleLists() {
  await realSleep(30)
  await flushMicrotasks()
  await realSleep(10)
}

async function beginPlaying(world) {
  world.audio.playImpl = async () => {}
  await flushMicrotasks()
  world.audio.readyState = 1
  world.audio.duration = 3600
  world.audio.emit('loadedmetadata')
  world.audio.paused = false
  world.audio.ended = false
  world.audio.emit('play')
  world.audio.emit('playing')
}

async function playFor(world, wallMs) {
  let moved = 0
  while (moved < wallMs) {
    const chunk = Math.min(5000, wallMs - moved)
    P.advance(chunk)
    world.audio.currentTime += chunk / 1000
    moved += chunk
    world.audio.emit('timeupdate')
    await flushMicrotasks()
  }
}

function pausePlayback(world) {
  world.audio.paused = true
  world.audio.emit('pause')
}

// ---------- AC-07：同 GUID 修改标题/音频地址：同一 ID、历史一条、续播位置保留 ----------
async function testAc07GuidIdentitySurvivesRssChange() {
  const backend = createLibraryBackend()
  const world = buildLibraryWorld(backend)
  const profile = backend.profileOf('rss-a')
  profile.items = [itemFixture('g-1', 'https://cdn.example/a1.mp3', 'Episode One')]

  await world.manager.confirmAddSubscription(subscriptionFixture('rss-a', 'Show A'))
  await settleLists()
  const first = world.manager.episodes.value[0]
  assert.ok(first.id, 'stock import assigns a stable ID')
  assert.equal(first.guid, 'g-1')

  // 实际收听 120 秒并暂停
  await world.player.playEpisode(first, 'rss-a')
  await beginPlaying(world)
  await playFor(world, 120_000)
  pausePlayback(world)
  await drainAll(world)

  // 同一 GUID 的 RSS 修改标题与音频地址（§4.1：更新原单集）
  profile.items = [itemFixture('g-1', 'https://cdn.example/a1-v2.mp3', 'Episode One (remastered)')]
  await world.manager.selectSubscription(world.manager.subscriptions.value[0])
  await settleLists()
  const refreshed = world.manager.episodes.value[0]
  assert.equal(refreshed.id, first.id, 'same GUID keeps the same episode ID')
  assert.equal(refreshed.title, 'Episode One (remastered)', 'title updated in place')
  assert.equal(refreshed.audio_url, 'https://cdn.example/a1-v2.mp3', 'audio URL updated in place')

  await world.library.loadHistory()
  await settleLists()
  const history = world.library.historyEntries.value
  assert.equal(history.length, 1, 'history stays unique for the same GUID')
  assert.equal(history[0].episode.id, first.id, 'history points at the same stable ID')
  assert.equal(
    backend.progress.get(first.id).position_ms,
    120_000,
    'resume position survives the metadata refresh'
  )

  // 继续收听条目仍指向同一集，续播从保存位置恢复
  await world.library.loadHome()
  await settleLists()
  const continueEntry = world.library.continueEntries.value.find(e => e.episode.id === first.id)
  assert.ok(continueEntry, 'continue listening still tracks the same episode')
  assert.equal(continueEntry.position_ms, 120_000, 'continue entry carries the saved position')
  console.log('PASS AC-07 same-GUID RSS change keeps ID, history and resume position')
}

// ---------- AC-08：同 URL 不同 GUID / 多个空 GUID / 歧义替代标识不误合并 ----------
async function testAc08IdentityConflictsDoNotMerge() {
  const backend = createLibraryBackend()
  const world = buildLibraryWorld(backend)
  const profile = backend.profileOf('rss-b')
  profile.items = [
    itemFixture('ga', 'https://cdn.example/shared.mp3', 'Guid A'),
    itemFixture('gb', 'https://cdn.example/shared.mp3', 'Guid B'),
    itemFixture('', 'https://cdn.example/nog1.mp3', 'NoGuid One'),
    itemFixture('', 'https://cdn.example/nog2.mp3', 'NoGuid Two'),
  ]

  await world.manager.confirmAddSubscription(subscriptionFixture('rss-b', 'Show B'))
  await settleLists()
  const ids = world.manager.episodes.value.map(e => e.id)
  assert.equal(new Set(ids).size, 4, 'every item gets an independent row')
  assert.ok(ids.every(Boolean), 'all rows have stable IDs')

  // 原样重复刷新：零堆积、零串写
  await world.manager.selectSubscription(world.manager.subscriptions.value[0])
  await settleLists()
  const refreshedIds = world.manager.episodes.value.map(e => e.id).sort()
  assert.deepEqual(refreshedIds, [...ids].sort(), 'repeated refresh reuses every ID')

  // 同 URL 不同 GUID 的两集各自独立收听，进度互不串写
  const [epA, epB] = world.manager.episodes.value.filter(e => e.guid === 'ga' || e.guid === 'gb')
  await world.player.playEpisode(epA, 'rss-b')
  await beginPlaying(world)
  await playFor(world, 60_000)
  pausePlayback(world)
  await drainAll(world)
  await world.player.playEpisode(epB, 'rss-b')
  await beginPlaying(world)
  await playFor(world, 30_000)
  pausePlayback(world)
  await drainAll(world)
  assert.equal(backend.progress.get(epA.id).position_ms, 60_000, 'Guid A keeps 60s')
  assert.equal(backend.progress.get(epB.id).position_ms, 30_000, 'Guid B keeps 30s')

  await world.library.loadHistory()
  await settleLists()
  const historyIds = world.library.historyEntries.value.map(e => e.episode.id)
  assert.equal(historyIds.filter(id => id === epA.id).length, 1, 'history entry per episode, no merge')
  assert.equal(historyIds.filter(id => id === epB.id).length, 1, 'no cross-writing in history')

  // GUID 变化视为不同身份：旧行保留既有历史，新行独立（不得误关联）
  profile.items = [itemFixture('ga2', 'https://cdn.example/shared.mp3', 'Guid A')]
  await world.manager.selectSubscription(world.manager.subscriptions.value[0])
  await settleLists()
  const rowsByUrl = world.manager.episodes.value.filter(e => e.audio_url === 'https://cdn.example/shared.mp3')
  assert.equal(rowsByUrl.length, 3, 'GUID change creates an independent row, old row kept')
  assert.ok(rowsByUrl.some(e => e.guid === 'ga'), 'old GUID row survives')
  assert.ok(rowsByUrl.some(e => e.guid === 'ga2'), 'new GUID row is separate')
  assert.equal(backend.progress.get(epA.id).position_ms, 60_000, 'old row progress untouched')
  console.log('PASS AC-08 identity conflicts never merge or cross-write')
}

// ---------- AC-09：增量刷新只插入一次；重复刷新/304 不动业务数据；滚动淘汰保留旧集 ----------
async function testAc09IncrementalRefreshAnd304AndEviction() {
  const backend = createLibraryBackend()
  const world = buildLibraryWorld(backend)
  const profile = backend.profileOf('rss-c')
  profile.items = [
    itemFixture('c1', 'https://cdn.example/c1.mp3', 'C1', { pubDate: '2026-11-01T00:00:00Z' }),
    itemFixture('c2', 'https://cdn.example/c2.mp3', 'C2', { pubDate: '2026-11-15T00:00:00Z' }),
    itemFixture('c3', 'https://cdn.example/c3.mp3', 'C3', { pubDate: '2026-12-01T00:00:00Z' }),
  ]

  await world.manager.confirmAddSubscription(subscriptionFixture('rss-c', 'Show C'))
  await settleLists()

  // 存量导入不冒充更新（§3.4）
  await world.library.loadHome()
  await settleLists()
  assert.equal(world.library.recentUpdates.value.length, 0, 'stock import is not an update')

  // 增量新集只插入一次
  profile.items = [
    ...profile.items,
    itemFixture('c4', 'https://cdn.example/c4.mp3', 'C4', { pubDate: '2026-12-20T00:00:00Z' }),
  ]
  await world.manager.selectSubscription(world.manager.subscriptions.value[0])
  await settleLists()
  await world.library.loadHome()
  await settleLists()
  const recent = world.library.recentUpdates.value
  assert.equal(recent.length, 1, 'only the newly discovered episode is an update')
  assert.equal(recent[0].guid, 'c4')

  // 重复刷新：无重复插入
  const idsBefore = world.manager.episodes.value.map(e => e.id).sort()
  await world.manager.selectSubscription(world.manager.subscriptions.value[0])
  await settleLists()
  assert.deepEqual(
    world.manager.episodes.value.map(e => e.id).sort(),
    idsBefore,
    'repeated refresh inserts nothing'
  )

  // 304：仅更新检查时间
  const sub = backend.subscriptions.get('rss-c')
  const lastRefreshBefore = sub.last_refresh_at
  profile.mode = 'notmodified'
  await world.manager.selectSubscription(world.manager.subscriptions.value[0])
  await settleLists()
  profile.mode = 'ok'
  assert.equal(sub.etag, null, '304 does not change validators')
  assert.ok(sub.last_checked_at >= lastRefreshBefore, '304 updates the check time')
  assert.equal(
    world.manager.episodes.value.length,
    idsBefore.length,
    '304 changes no business data'
  )

  // RSS 滚动淘汰旧集：缓存、进度与历史保留（§3.4）
  await world.player.playEpisode(world.manager.episodes.value.find(e => e.guid === 'c1'), 'rss-c')
  await beginPlaying(world)
  await playFor(world, 45_000)
  pausePlayback(world)
  await drainAll(world)
  profile.items = profile.items.filter(item => item.guid !== 'c1') // c1 掉出窗口
  await world.manager.selectSubscription(world.manager.subscriptions.value[0])
  await settleLists()
  assert.ok(
    world.manager.episodes.value.some(e => e.guid === 'c1'),
    'evicted episode stays cached and browsable'
  )
  assert.equal(backend.progress.get(
    world.manager.episodes.value.find(e => e.guid === 'c1').id
  ).position_ms, 45_000, 'progress of the evicted episode is kept')
  await world.library.loadHistory()
  await settleLists()
  assert.ok(
    world.library.historyEntries.value.some(e => e.episode.guid === 'c1'),
    'history of the evicted episode is kept'
  )
  console.log('PASS AC-09 incremental refresh once, 304 inert, eviction keeps history')
}

// ---------- AC-10：断网缓存可浏览 + 快速切换节目乱序响应不污染当前视图 ----------
async function testAc10OfflineCacheAndOutOfOrderResponses() {
  const backend = createLibraryBackend()
  const world = buildLibraryWorld(backend)
  const profileA = backend.profileOf('rss-a')
  profileA.items = [itemFixture('a1', 'https://cdn.example/a1.mp3', 'A1')]
  const profileB = backend.profileOf('rss-b')
  profileB.items = [itemFixture('b1', 'https://cdn.example/b1.mp3', 'B1')]

  await world.manager.confirmAddSubscription(subscriptionFixture('rss-a', 'Show A'))
  await world.manager.confirmAddSubscription(subscriptionFixture('rss-b', 'Show B'))
  await settleLists()

  // A 有本地缓存与历史
  await world.manager.selectSubscription(world.manager.subscriptions.value.find(s => s.rss_url === 'rss-a'))
  await world.player.playEpisode(world.manager.episodes.value.find(e => e.guid === 'a1'), 'rss-a')
  await beginPlaying(world)
  await playFor(world, 60_000)
  pausePlayback(world)
  await drainAll(world)

  // 断网：缓存列表与历史仍可浏览，刷新失败明确反馈（AC-10）
  profileA.mode = 'down'
  profileB.mode = 'down'
  await world.manager.selectSubscription(world.manager.subscriptions.value.find(s => s.rss_url === 'rss-a'))
  await settleLists()
  assert.equal(world.manager.episodes.value.length, 1, 'cached episodes stay browsable offline')
  assert.ok(world.manager.detailRefreshError.value, 'refresh failure is surfaced')
  await world.library.loadHistory()
  await settleLists()
  assert.equal(world.library.historyEntries.value.length, 1, 'history stays readable offline')

  // 重试成功后错误清除
  profileA.mode = 'ok'
  await world.manager.retryDetailRefresh()
  await settleLists()
  assert.equal(world.manager.detailRefreshError.value, null, 'retry clears the error')

  // 快速切换两个节目，A 的乱序响应不覆盖 B 的当前视图（AC-10）
  profileA.delayMs = 150
  // 本节只验证乱序屏障：B 必须刷新成功，失败反馈已由上一节断网场景单独覆盖
  profileB.mode = 'ok'
  const pendingA = world.manager.selectSubscription(
    world.manager.subscriptions.value.find(s => s.rss_url === 'rss-a')
  )
  await realSleep(20)
  await world.manager.selectSubscription(
    world.manager.subscriptions.value.find(s => s.rss_url === 'rss-b')
  )
  await pendingA
  await settleLists()
  assert.equal(world.manager.currentSub.value.rss_url, 'rss-b', 'view stays on B')
  assert.equal(world.manager.episodes.value[0].guid, 'b1', 'late A response does not pollute B')
  assert.equal(world.manager.detailRefreshError.value, null, 'dropped stale response is not an error')

  // 历史查询乱序：旧查询不覆盖新查询
  await world.player.playEpisode(world.manager.episodes.value[0], 'rss-b')
  await beginPlaying(world)
  await playFor(world, 5000)
  pausePlayback(world)
  await drainAll(world)
  const handle = backend.handle.bind(backend)
  let release
  const delayed = new Promise(resolve => { release = resolve })
  backend.handle = async (cmd, args) => {
    const reply = await handle(cmd, args)
    if (args.req?.kind === 'history' && args.req.query === 'A1') await delayed
    return reply
  }
  world.library.historyQuery.value = 'A1'
  const older = world.library.loadHistory()
  world.library.historyQuery.value = 'B1'
  world.library.submitHistorySearch()
  await settleLists()
  assert.equal(world.library.historyEntries.value[0]?.episode.guid, 'b1')
  release()
  await older
  assert.equal(
    world.library.historyEntries.value[0]?.episode.guid,
    'b1',
    'latest history query wins over the older one'
  )
  // 清理防抖计时器，避免跨用例的延迟查询串扰
  world.library.historyQuery.value = ''
  world.library.submitHistorySearch()
  await settleLists()
  console.log('PASS AC-10 offline cache browsable; out-of-order responses isolated')
}

// ---------- AC-12：移除/清空历史时旧写入排队：历史不复活、进度保留、再听重建 ----------
async function testAc12RemoveAndClearHistoryBarrier() {
  const backend = createLibraryBackend()
  const world = buildLibraryWorld(backend)
  const profile = backend.profileOf('rss-a')
  profile.items = [
    itemFixture('a1', 'https://cdn.example/a1.mp3', 'A1'),
    itemFixture('a2', 'https://cdn.example/a2.mp3', 'A2'),
  ]
  await world.manager.confirmAddSubscription(subscriptionFixture('rss-a', 'Show A'))
  await settleLists()

  const epA1 = world.manager.episodes.value.find(e => e.guid === 'a1')
  const epA2 = world.manager.episodes.value.find(e => e.guid === 'a2')

  // A1：检查点在途时移除单条历史
  await world.player.playEpisode(epA1, 'rss-a')
  await beginPlaying(world)
  await playFor(world, 10_000)
  backend.behavior.failPlayback = 0
  backend.requestLog.length = 0
  // 制造在途检查点：让后端慢一拍
  const originalHandle = backend.handle.bind(backend)
  let delayed = 0
  backend.handle = async (...args) => {
    if (args[0] === 'podcast_playback' && delayed === 0) {
      delayed = 1
      await realSleep(80)
    }
    return originalHandle(...args)
  }
  P.advance(5000)
  world.audio.currentTime += 5
  world.audio.emit('timeupdate')
  world.library.removeEpisodeHistory(epA1)
  await drainAll(world)
  await settleLists()
  backend.handle = originalHandle

  assert.equal(backend.sessionsOf(epA1.id).length, 0, 'history removed despite queued writes')
  assert.equal(
    backend.progress.get(epA1.id).position_ms,
    15_000,
    'progress survives a history removal'
  )
  await world.library.loadHistory()
  await settleLists()
  assert.equal(
    world.library.historyEntries.value.some(e => e.episode.id === epA1.id),
    false,
    'history list no longer shows the removed entry'
  )

  // 旧代次的迟到写入被拒绝：历史不复活
  const staleGen = backend.progress.get(epA1.id).generation - 1
  await assert.rejects(
    world.api.podcastPlayback({
      kind: 'checkpoint',
      episode_id: epA1.id,
      generation: staleGen,
      session_id: 'session-1',
      seq: 99,
      position_ms: 999_000,
      listened_ms: 999_000,
    }),
    /播放代次已失效/,
    'stale generation write rejected'
  )
  assert.equal(backend.sessionsOf(epA1.id).length, 0, 'history not resurrected by old events')

  // 再次真实播放 → 重建历史
  pausePlayback(world)
  await world.player.playEpisode(epA1, 'rss-a')
  await beginPlaying(world)
  await playFor(world, 5_000)
  pausePlayback(world)
  await drainAll(world)
  await world.library.loadHistory()
  await settleLists()
  assert.ok(
    world.library.historyEntries.value.some(e => e.episode.id === epA1.id),
    'real playback recreates the history entry'
  )

  // A2 收听 8 秒，清空历史：进度保留，继续收听仍显示（§3.1 清历史保留进度）
  await world.player.playEpisode(epA2, 'rss-a')
  await beginPlaying(world)
  await playFor(world, 8_000)
  pausePlayback(world)
  await drainAll(world)
  world.library.clearHistory()
  await drainAll(world)
  await settleLists()
  await world.library.loadHistory()
  await settleLists()
  assert.equal(world.library.historyEntries.value.length, 0, 'clear removes every session')
  assert.equal(backend.progress.get(epA2.id).position_ms, 8_000, 'clear keeps progress')
  await world.library.loadHome()
  await settleLists()
  assert.ok(
    world.library.continueEntries.value.some(e => e.episode.id === epA2.id),
    'continue listening still shows in-progress episodes after clear'
  )
  console.log('PASS AC-12 remove/clear barriers at library level')
}

// ---------- AC-13：取消订阅保留历史与进度，重新订阅恢复同一批 ID ----------
async function testAc13UnsubscribeResubscribeKeepsIdentity() {
  const backend = createLibraryBackend()
  const world = buildLibraryWorld(backend)
  const profile = backend.profileOf('rss-a')
  profile.items = [itemFixture('a1', 'https://cdn.example/a1.mp3', 'A1')]
  await world.manager.confirmAddSubscription(subscriptionFixture('rss-a', 'Show A'))
  await settleLists()

  const ep = world.manager.episodes.value[0]
  await world.player.playEpisode(ep, 'rss-a')
  await beginPlaying(world)
  await playFor(world, 40_000)
  pausePlayback(world)
  await drainAll(world)

  // 取消订阅：本地缓存、历史与进度保留
  await backend.handle('remove_subscription', { rssUrl: 'rss-a' })
  world.manager.subscriptions.value = await backend.handle('get_subscriptions', {})
  await world.library.loadHistory()
  await settleLists()
  const historyEntry = world.library.historyEntries.value.find(e => e.episode.id === ep.id)
  assert.ok(historyEntry, 'history keeps the unsubscribed show')
  assert.equal(historyEntry.subscription_status, 'cancelled', 'entry marked as cancelled')
  const local = await backend.handle('podcast_local_episodes', { rssUrl: 'rss-a' })
  assert.equal(local.episodes[0].id, ep.id, 'local cache keeps the episode')

  // 重新订阅同一节目：恢复既有关系与 ID
  await backend.handle('save_subscription', { sub: subscriptionFixture('rss-a', 'Show A') })
  world.manager.subscriptions.value = await backend.handle('get_subscriptions', {})
  await world.manager.selectSubscription(world.manager.subscriptions.value[0])
  await settleLists()
  assert.equal(world.manager.episodes.value[0].id, ep.id, 'resubscribe restores the same ID')
  const prepared = await world.api.podcastPlayback({ kind: 'prepare', episode_id: ep.id })
  assert.equal(prepared.position_ms, 40_000, 'resume position restored after resubscribe')
  await world.library.loadHome()
  await settleLists()
  assert.ok(
    world.library.continueEntries.value.some(e => e.episode.id === ep.id),
    'continue listening restored'
  )
  console.log('PASS AC-13 unsubscribe keeps history/progress; resubscribe restores IDs')
}

// ---------- X5：手动刷新一次点击至多一条 RSS 请求；刷新在途取消绝不复活订阅 ----------
async function testManualRefreshSingleFetchAndCancelNeverRevives() {
  const backend = createLibraryBackend()
  const world = buildLibraryWorld(backend)
  const profile = backend.profileOf('rss-a')
  profile.items = [itemFixture('a1', 'https://cdn.example/a1.mp3', 'A1')]
  await world.manager.confirmAddSubscription(subscriptionFixture('rss-a', 'Show A'))
  await settleLists()
  const ep = world.manager.episodes.value[0]
  await world.player.playEpisode(ep, 'rss-a')
  await beginPlaying(world)
  await playFor(world, 40_000)
  pausePlayback(world)
  await drainAll(world)

  // 正常手动刷新：一次点击只发一条 RSS 请求，频道元数据与单集同一次刷新更新
  profile.items = [itemFixture('a1', 'https://cdn.example/a1-v2.mp3', 'A1 (remastered)')]
  profile.channel = {
    title: 'Show A Renamed',
    description: 'renamed desc',
    image_url: 'https://cdn.example/renamed.jpg',
  }
  const fetchesBefore = profile.fetchCount
  await world.manager.refreshSub(world.manager.subscriptions.value.find(s => s.rss_url === 'rss-a'))
  await settleLists()
  assert.equal(profile.fetchCount, fetchesBefore + 1, 'manual refresh issues exactly one RSS request')
  const refreshedSub = world.manager.subscriptions.value.find(s => s.rss_url === 'rss-a')
  assert.equal(refreshedSub.title, 'Show A Renamed', 'channel metadata updated by manual refresh')
  assert.equal(
    world.manager.currentSub.value?.title,
    'Show A Renamed',
    'detail header follows refreshed metadata'
  )
  const refreshedEp = world.manager.episodes.value[0]
  assert.equal(refreshedEp.id, ep.id, 'same episode keeps its stable ID')
  assert.equal(refreshedEp.title, 'A1 (remastered)', 'episode metadata updated in place')
  assert.equal(backend.progress.get(ep.id).position_ms, 40_000, 'progress survives the refresh')

  // 刷新在途（网络等待）取消：退订后到达的内容绝不复活订阅、不落任何数据
  profile.items = [itemFixture('a1', 'https://cdn.example/a1-v3.mp3', 'A1 (v3)')]
  profile.channel = { title: 'Show A V3', description: 'v3', image_url: 'https://cdn.example/v3.jpg' }
  profile.delayMs = 100
  const pending = world.manager.refreshSub(refreshedSub)
  await realSleep(30)
  await backend.handle('remove_subscription', { rssUrl: 'rss-a' })
  await pending
  await settleLists()
  assert.equal(
    profile.fetchCount,
    fetchesBefore + 2,
    'the in-flight refresh still issues only its single request'
  )
  assert.equal(
    backend.subscriptions.get('rss-a').status,
    'cancelled',
    'cancelled during refresh is never resurrected'
  )
  assert.equal(
    backend.subscriptions.get('rss-a').title,
    'Show A Renamed',
    'channel metadata arriving after cancellation is not persisted'
  )
  const localAfter = await backend.handle('podcast_local_episodes', { rssUrl: 'rss-a' })
  assert.equal(localAfter.episodes[0].id, ep.id, 'local cache keeps the old row')
  assert.equal(
    localAfter.episodes[0].title,
    'A1 (remastered)',
    'content arriving after cancellation is not persisted'
  )
  assert.equal(backend.progress.get(ep.id).position_ms, 40_000, 'history progress untouched')

  // 重新订阅 + 刷新：同 ID 恢复，进度可续
  profile.delayMs = 0
  await backend.handle('save_subscription', { sub: subscriptionFixture('rss-a', 'Show A') })
  world.manager.subscriptions.value = await backend.handle('get_subscriptions', {})
  await world.manager.selectSubscription(world.manager.subscriptions.value[0])
  await settleLists()
  assert.equal(world.manager.episodes.value[0].id, ep.id, 'resubscribe restores the same ID')
  assert.equal(backend.progress.get(ep.id).position_ms, 40_000, 'resume restored after resubscribe')
  console.log('PASS manual refresh issues one request; cancel during refresh never revives')
}

// ---------- X5：手刷成功清除旧失败横幅；刷新后的展示态跟随权威库状态，不回写覆盖 ----------
async function testManualRefreshClearsErrorAndFollowsAuthoritativeState() {
  const backend = createLibraryBackend()
  const world = buildLibraryWorld(backend)
  const profile = backend.profileOf('rss-a')
  profile.items = [itemFixture('a1', 'https://cdn.example/a1.mp3', 'A1')]
  await world.manager.confirmAddSubscription(subscriptionFixture('rss-a', 'Show A'))
  await settleLists()

  // 断网打开详情：失败横幅出现（缓存仍可浏览，AC-10），库内错误落档
  profile.mode = 'down'
  await world.manager.selectSubscription(world.manager.subscriptions.value[0])
  await settleLists()
  assert.ok(world.manager.detailRefreshError.value, 'offline detail surfaces the refresh failure')
  assert.ok(backend.subscriptions.get('rss-a').refresh_error, 'failure recorded in the backend')

  // 恢复后手动刷新成功：横幅清除、库内 refresh_error 清空、刷新状态表一致
  profile.mode = 'ok'
  const savesBefore = backend.requestLog.filter(r => r.cmd === 'save_subscription').length
  await world.manager.refreshSub(
    world.manager.subscriptions.value.find(s => s.rss_url === 'rss-a')
  )
  await settleLists()
  assert.equal(
    world.manager.detailRefreshError.value,
    null,
    'successful manual refresh clears the old failure banner'
  )
  assert.equal(
    backend.subscriptions.get('rss-a').refresh_error,
    null,
    'backend clears the stored refresh error on success'
  )
  await world.library.loadRefreshStates()
  assert.equal(
    world.library.refreshStates.value.find(s => s.rss_url === 'rss-a')?.refresh_error ?? null,
    null,
    'refresh states follow the cleared error'
  )

  // 频道元数据随刷新改标题：详情路径（selectSubscription）完成后，展示态跟随库内
  // 新标题——刷新成功绝不再回写 upsert，旧实现会用前端旧快照把新标题盖回旧值
  profile.channel = {
    title: 'Fresh title',
    description: 'fresh desc',
    image_url: 'https://cdn.example/fresh.jpg',
  }
  await world.manager.selectSubscription(
    world.manager.subscriptions.value.find(s => s.rss_url === 'rss-a')
  )
  await settleLists()
  assert.equal(
    backend.subscriptions.get('rss-a').title,
    'Fresh title',
    'backend keeps the fresh channel title'
  )
  assert.equal(
    world.manager.currentSub.value?.title,
    'Fresh title',
    'detail header follows the authoritative fresh title'
  )
  assert.equal(
    world.manager.subscriptions.value.find(s => s.rss_url === 'rss-a')?.title,
    'Fresh title',
    'subscription list follows the authoritative fresh title'
  )
  assert.equal(
    backend.requestLog.filter(r => r.cmd === 'save_subscription').length,
    savesBefore,
    'refresh success never re-upserts from a stale frontend snapshot'
  )
  console.log(
    'PASS manual refresh clears the old error; display follows the authoritative state without re-upsert'
  )
}

// ---------- AC-15：读取失败明确反馈可重试；重复更新/标记不产生重复与半完成状态 ----------
async function testAc15FailureFeedbackAndIdempotency() {
  const backend = createLibraryBackend()
  const world = buildLibraryWorld(backend)
  const profile = backend.profileOf('rss-a')
  profile.items = [itemFixture('a1', 'https://cdn.example/a1.mp3', 'A1')]
  await world.manager.confirmAddSubscription(subscriptionFixture('rss-a', 'Show A'))
  await settleLists()

  const ep = world.manager.episodes.value[0]
  await world.player.playEpisode(ep, 'rss-a')
  await beginPlaying(world)
  await playFor(world, 12_000)
  pausePlayback(world)
  await drainAll(world)

  // 读取失败：可理解的错误反馈，重试成功且无重复条目
  backend.behavior.failAll = true
  await world.library.loadHistory()
  await settleLists()
  assert.ok(
    world.library.historyError.value?.key === 'podcast.historyLoadFailed',
    'history failure surfaces an understandable message'
  )
  await world.library.loadHome()
  await settleLists()
  assert.ok(
    world.library.homeError.value?.key === 'podcast.libraryLoadFailed',
    'home failure surfaces an understandable message'
  )
  backend.behavior.failAll = false
  await world.library.loadHistory()
  await world.library.loadHome()
  await settleLists()
  assert.equal(world.library.historyError.value, null, 'retry clears history error')
  assert.equal(world.library.homeError.value, null, 'retry clears home error')
  assert.equal(world.library.historyEntries.value.length, 1, 'no duplicate entries after retry')

  // 同一更新重复执行：不产生重复订阅/单集/时长累计
  await backend.handle('save_subscription', { sub: subscriptionFixture('rss-a', 'Show A') })
  const subs = await backend.handle('get_subscriptions', {})
  assert.equal(subs.length, 1, 'no duplicate subscription')
  profile.items = [
    itemFixture('a1', 'https://cdn.example/a1.mp3', 'A1'),
    itemFixture('a2', 'https://cdn.example/a2.mp3', 'A2'),
  ]
  const payload1 = await backend.handle('fetch_episodes', { rssUrl: 'rss-a' })
  const payload2 = await backend.handle('fetch_episodes', { rssUrl: 'rss-a' })
  assert.equal(payload1.episodes.length, payload2.episodes.length, 'no duplicate episodes')
  const listenedBefore = [...backend.sessions.values()].reduce((t, s) => t + s.listened_ms, 0)

  // 手动标记重复执行：状态幂等、不虚增时长、不开会话
  world.library.markEpisodeFinished(ep)
  await drainAll(world)
  world.library.markEpisodeFinished(ep)
  await drainAll(world)
  const listenedAfter = [...backend.sessions.values()].reduce((t, s) => t + s.listened_ms, 0)
  assert.equal(listenedAfter, listenedBefore, 'manual marks add no listening time')
  assert.equal(backend.progress.get(ep.id).status, 'finished', 'mark finished is idempotent')
  assert.equal(backend.sessionsOf(ep.id).length, 1, 'no phantom sessions')

  // 标记未听重置位置；库列表随批量进度读刷新（与详情打开同一条读取路径）
  world.library.markEpisodeUnplayed(ep)
  await drainAll(world)
  await settleLists()
  assert.equal(backend.progress.get(ep.id).status, 'unplayed', 'mark unplayed resets status')
  assert.equal(backend.progress.get(ep.id).position_ms, 0, 'mark unplayed resets position')
  world.library.mergeProgressStates((await world.api.podcastLocalEpisodes('rss-a')).progress)
  await settleLists()
  assert.equal(
    world.library.episodeStates.value.get(ep.id)?.status,
    'unplayed',
    'state snapshot follows the mark'
  )
  console.log('PASS AC-15 failure feedback + retry; repeated updates are idempotent')
}

// ---------- §3.4：启动/运行期过期刷新只刷新过期订阅，失败保留缓存并可重试 ----------
async function testStaleRefreshCycle() {
  const backend = createLibraryBackend()
  const world = buildLibraryWorld(backend)
  const profileFresh = backend.profileOf('rss-fresh')
  profileFresh.items = [itemFixture('f1', 'https://cdn.example/f1.mp3', 'F1')]
  const profileStale = backend.profileOf('rss-stale')
  profileStale.items = [itemFixture('s1', 'https://cdn.example/s1.mp3', 'S1')]

  await world.manager.confirmAddSubscription(subscriptionFixture('rss-fresh', 'Fresh Show'))
  await world.manager.confirmAddSubscription(subscriptionFixture('rss-stale', 'Stale Show'))
  await settleLists()

  // fresh 刚检查过（未过期），stale 回拨到 2 小时前（过期）；时间统一用模拟后端时钟
  backend.setLastChecked('rss-fresh', backend.nowMs())
  backend.setLastChecked('rss-stale', backend.nowMs() - 2 * 60 * 60 * 1000)
  backend.requestLog.length = 0

  await world.library.refreshStaleSubscriptions()
  const fetchedUrls = backend.requestLog.filter(r => r.cmd === 'fetch_episodes').map(r => r.url)
  assert.deepEqual(fetchedUrls.sort(), ['rss-stale'], 'only stale subscriptions are refreshed')
  assert.equal(world.library.continueEntries.value.length, 0, 'home loads after refresh')

  // 过期刷新失败：错误反馈可理解，缓存不丢，随后可重试
  backend.setLastChecked('rss-stale', backend.nowMs() - 2 * 60 * 60 * 1000)
  profileStale.mode = 'down'
  await world.library.refreshStaleSubscriptions()
  assert.ok(
    world.library.errorTexts.value.autoRefresh.startsWith('podcast.autoRefreshFailed'),
    'auto refresh failure surfaces an understandable message'
  )
  profileStale.mode = 'ok'
  await world.library.refreshStaleSubscriptions()
  assert.equal(world.library.errorTexts.value.autoRefresh, '', 'retry clears auto refresh error')

  // 定时器装配：start/stop 不泄漏、不抛错
  world.library.startAutoRefresh({ intervalMs: 30, staleAfterMs: 1000 })
  await realSleep(80)
  world.library.stopAutoRefresh()
  const logLength = backend.requestLog.length
  await realSleep(80)
  assert.equal(backend.requestLog.length, logLength, 'timer stops after stopAutoRefresh')
  console.log('PASS stale-refresh cycle, failure feedback and timer wiring')
}

// ---------- §3.5：继续收听排序与详情筛选（前端消费视角） ----------
async function testHomeOrderingAndDetailFilterStates() {
  const backend = createLibraryBackend()
  const world = buildLibraryWorld(backend)
  const profile = backend.profileOf('rss-a')
  profile.items = [
    itemFixture('a1', 'https://cdn.example/a1.mp3', 'A1', { duration: '01:00:00' }),
    itemFixture('a2', 'https://cdn.example/a2.mp3', 'A2', { duration: '00:30:00' }),
    itemFixture('a3', 'https://cdn.example/a3.mp3', 'A3', { duration: '' }),
  ]
  await world.manager.confirmAddSubscription(subscriptionFixture('rss-a', 'Show A'))
  await settleLists()
  const [epA1, epA2, epA3] = world.manager.episodes.value

  // A1 听 10 分钟，A2 听 5 分钟：继续收听按最近收听倒序
  await world.player.playEpisode(epA1, 'rss-a')
  await beginPlaying(world)
  await playFor(world, 10 * 60_000)
  pausePlayback(world)
  await drainAll(world)
  await world.player.playEpisode(epA2, 'rss-a')
  await beginPlaying(world)
  await playFor(world, 5 * 60_000)
  pausePlayback(world)
  await drainAll(world)

  await world.library.loadHome()
  await settleLists()
  const order = world.library.continueEntries.value.map(e => e.episode.guid)
  assert.deepEqual(order, ['a2', 'a1'], 'continue listening orders by last listened')

  // 状态快照 + 时长解析：已知时长有百分比，未知时长无（批量进度读，同详情路径）
  world.library.mergeProgressStates((await world.api.podcastLocalEpisodes('rss-a')).progress)
  await settleLists()
  assert.equal(world.library.episodeStates.value.get(epA1.id)?.status, 'in_progress')
  const percentA1 = world.library.progressPercentOf(epA1)
  assert.ok(percentA1 > 0 && percentA1 <= 100, 'known duration yields a percentage')
  assert.equal(
    world.library.progressPercentOf(epA3),
    null,
    'unknown duration yields no percentage'
  )
  assert.ok(
    world.library.remainingTextOf(epA2)?.includes(':'),
    'remaining time is formatted'
  )

  // 手动标记已听完 → 已听完单集再次播放从头开始
  world.library.markEpisodeFinished(epA2)
  await drainAll(world)
  assert.equal(backend.progress.get(epA2.id).status, 'finished', 'marked finished')
  await world.player.playEpisode(epA2, 'rss-a')
  await beginPlaying(world)
  await drainAll(world)
  const startReply = backend.requestLog
    .filter(r => r.cmd === 'podcast_playback' && r.kind === 'start')
    .at(-1)
  assert.ok(startReply, 'start logged')
  assert.equal(startReply.req.position_ms, 0, 'a finished episode replays from zero')
  pausePlayback(world)
  await drainAll(world)
  console.log('PASS home ordering, state snapshot, unknown duration handling')
}

// ---------- §3.5：退订节目的历史播放不得把播放指示灯挂到当前打开的节目上 ----------
async function testCancelledHistoryPlayDoesNotLightCurrentShow() {
  const backend = createLibraryBackend()
  const world = buildLibraryWorld(backend)
  const profileA = backend.profileOf('rss-a')
  profileA.items = [itemFixture('a1', 'https://cdn.example/a1.mp3', 'A1')]
  const profileB = backend.profileOf('rss-b')
  profileB.items = [itemFixture('b1', 'https://cdn.example/b1.mp3', 'B1')]
  await world.manager.confirmAddSubscription(subscriptionFixture('rss-a', 'Show A'))
  await world.manager.confirmAddSubscription(subscriptionFixture('rss-b', 'Show B'))
  await settleLists()

  // A 听一段产生历史，然后取消订阅 A（历史与进度保留，AC-13）
  await world.manager.selectSubscription(
    world.manager.subscriptions.value.find(s => s.rss_url === 'rss-a')
  )
  await settleLists()
  const epA1 = world.manager.episodes.value.find(e => e.guid === 'a1')
  await world.player.playEpisode(epA1, 'rss-a')
  await beginPlaying(world)
  await playFor(world, 10_000)
  pausePlayback(world)
  await drainAll(world)
  await backend.handle('remove_subscription', { rssUrl: 'rss-a' })
  world.manager.subscriptions.value = await backend.handle('get_subscriptions', {})
  // 清空当前播放：否则再点同一集会走 togglePlay 短路，到不了历史条目的装配层
  world.player.stop()
  await drainAll(world)

  // 打开 B 的详情，再从历史播放已退订 A 的单集
  await world.manager.selectSubscription(
    world.manager.subscriptions.value.find(s => s.rss_url === 'rss-b')
  )
  await settleLists()
  await world.library.loadHistory()
  await settleLists()
  const entry = world.library.historyEntries.value.find(e => e.episode.id === epA1.id)
  assert.ok(entry, '退订节目的历史保留')
  world.manager.playEpisode(entry.episode)
  await drainAll(world)
  assert.ok(world.player.currentPlaying.value?.id === epA1.id, '播放本身照常进行')
  assert.equal(
    world.player.currentPlayingSubUrl.value,
    null,
    '取消订阅节目的播放不得回退到当前打开的节目地址（否则资料库指示灯/定位按钮错挂到 B）'
  )
  console.log('PASS cancelled-show history play does not light the current show')
}

// ---------- 负责人边界回归 D4～D6（check-detail-edges 的正式版） ----------
// D4 未播放手标已听、无历史：重启后详情状态不丢（批量进度读，非按标题查历史）；
// D5 刷新后的本地重读挂起时切到别的节目：晚到的重读不得覆盖当前节目；
// D6 切到无缓存且断网的节目：不再展示上一节目的单集。
async function testDetailStateFromProgressAndSwitchIsolation() {
  const backend = createLibraryBackend()
  const showA = subscriptionFixture('rss-a', 'Show A')
  const showB = subscriptionFixture('rss-b', 'Show B')
  for (const sub of [showA, showB]) {
    backend.profileOf(sub.rss_url).items = [
      itemFixture(sub.rss_url, `https://cdn.example/${sub.rss_url}.mp3`, sub.rss_url),
    ]
    await backend.handle('save_subscription', { sub })
    await backend.handle('fetch_episodes', { rssUrl: sub.rss_url })
  }
  let world = buildLibraryWorld(backend)
  await world.manager.loadSubscriptions()
  const subOf = rssUrl =>
    world.manager.subscriptions.value.find(s => s.rss_url === rssUrl)

  // D4：未播放、手标已听、无任何收听历史
  await world.manager.selectSubscription(subOf('rss-a'))
  await settleLists()
  const ep = world.manager.episodes.value[0]
  world.library.markEpisodeFinished(ep)
  await drainAll(world)
  await settleLists()
  assert.equal(backend.progress.get(ep.id)?.status, 'finished', 'manual mark committed')
  assert.equal(backend.sessionsOf(ep.id).length, 0, 'manual mark opens no listening session')

  // 重启（全新前端状态）：详情状态必须来自批量进度读，而不依赖历史
  world = buildLibraryWorld(backend)
  await world.manager.loadSubscriptions()
  await world.manager.selectSubscription(subOf('rss-a'))
  await settleLists()
  assert.equal(
    world.library.episodeStateOf(world.manager.episodes.value[0])?.status,
    'finished',
    'detail status after relaunch with no history (batch progress read)'
  )

  // D5：刷新 A 成功后的第二次本地重读挂起，期间切到 B；释放后旧读不得覆盖 B
  const handle = backend.handle
  let release
  let arrived
  let localReads = 0
  const blocked = new Promise(resolve => {
    arrived = resolve
  })
  const gate = new Promise(resolve => {
    release = resolve
  })
  backend.handle = async (cmd, args) => {
    const res = await handle(cmd, args)
    if (cmd === 'podcast_local_episodes' && args.rssUrl === 'rss-a' && ++localReads === 2) {
      arrived()
      await gate
    }
    return res
  }
  const pendingA = world.manager.selectSubscription(subOf('rss-a'))
  const gated = await Promise.race([
    blocked.then(() => true),
    realSleep(1200).then(() => false),
  ])
  assert.ok(gated, 'the post-refresh local re-read of A is observable (in flight)')
  await world.manager.selectSubscription(subOf('rss-b'))
  await settleLists()
  assert.equal(world.manager.episodes.value[0]?.guid, 'rss-b', 'B selected while A re-read hangs')
  release()
  await pendingA
  await settleLists()
  assert.equal(
    world.manager.episodes.value[0]?.guid,
    'rss-b',
    'late local re-read of A cannot overwrite B'
  )
  assert.equal(
    world.manager.currentSub.value?.rss_url,
    'rss-b',
    'current subscription stays on B'
  )

  // D6：切到无缓存且断网的 C：清空上一节目的列表，不再展示 B
  const emptyC = subscriptionFixture('rss-c', 'Show C')
  await backend.handle('save_subscription', { sub: emptyC })
  backend.profileOf('rss-c').mode = 'down'
  await world.manager.selectSubscription(emptyC)
  await settleLists()
  assert.equal(
    world.manager.episodes.value.length,
    0,
    'offline empty C cannot show the previous show'
  )
  assert.ok(world.manager.detailRefreshError.value, 'offline C still surfaces the refresh failure')
  console.log('PASS detail state via batch progress; switch isolation; offline empty show clears')
}

// ---------- §3.2：状态筛选发生在分页之前，前 30 集无匹配也看得到后面的单集 ----------
async function testStatusFilterAppliesBeforePagination() {
  const backend = createLibraryBackend()
  const world = buildLibraryWorld(backend)
  const profile = backend.profileOf('rss-a')
  profile.items = Array.from({ length: 35 }, (_, i) =>
    itemFixture(`g-${i + 1}`, `https://cdn.example/a${i + 1}.mp3`, `A${i + 1}`)
  )
  await world.manager.confirmAddSubscription(subscriptionFixture('rss-a', 'Show A'))
  await settleLists()
  assert.equal(world.manager.episodes.value.length, 35, 'all episodes listed')
  assert.equal(
    world.manager.visibleEpisodes.value.length,
    30,
    'pagination caps the visible list'
  )

  // 第 35 集（不在前 30 条可见窗口内）手动标已听：筛选「已听完」必须能看到它
  const last = world.manager.episodes.value[34]
  world.library.markEpisodeFinished(last)
  await drainAll(world)
  world.library.mergeProgressStates((await world.api.podcastLocalEpisodes('rss-a')).progress)
  world.manager.statusFilter.value = 'finished'
  assert.deepEqual(
    world.manager.visibleEpisodes.value.map(e => e.id),
    [last.id],
    'filter applies before pagination: matches beyond the first page stay visible'
  )
  world.manager.statusFilter.value = 'all'
  assert.equal(
    world.manager.visibleEpisodes.value.length,
    30,
    'clearing the filter restores the paginated list'
  )
  console.log('PASS status filter applies before pagination')
}

// ---------- §3.2：手动标记最终失败回滚乐观状态，界面不留库里不存在的状态 ----------
async function testMarkFailureRollsBackOptimisticState() {
  const backend = createLibraryBackend()
  const world = buildLibraryWorld(backend)
  const profile = backend.profileOf('rss-a')
  profile.items = [
    itemFixture('a1', 'https://cdn.example/a1.mp3', 'A1'),
    itemFixture('a2', 'https://cdn.example/a2.mp3', 'A2'),
  ]
  await world.manager.confirmAddSubscription(subscriptionFixture('rss-a', 'Show A'))
  await settleLists()
  const [epA1, epA2] = world.manager.episodes.value

  // 成功路径对照：乐观状态随提交回执校正
  world.library.markEpisodeFinished(epA1)
  await drainAll(world)
  assert.equal(backend.progress.get(epA1.id).status, 'finished', 'committed mark is authoritative')

  // A2 标记重试耗尽（数据库持续不可写）：乐观状态必须回滚
  backend.behavior.failAll = true
  world.library.markEpisodeFinished(epA2)
  assert.equal(
    world.library.episodeStates.value.get(epA2.id)?.status,
    'finished',
    'optimistic state shows immediately'
  )
  await drainAll(world)
  backend.behavior.failAll = false
  assert.equal(
    backend.progress.get(epA2.id)?.status ?? 'unplayed',
    'unplayed',
    'backend never received the failed mark'
  )
  assert.equal(
    world.library.episodeStates.value.has(epA2.id),
    false,
    'a finally failed mark rolls back the optimistic state'
  )
  // 回滚后可重试成功
  world.library.markEpisodeFinished(epA2)
  await drainAll(world)
  await settleLists()
  assert.equal(backend.progress.get(epA2.id).status, 'finished', 'retry after rollback succeeds')
  console.log('PASS mark failure rolls back the optimistic state')
}

// ---------- 负责人 check-mark-order 的正式版（AC-15）：标记提交按单集与本次操作隔离 ----------
// 第一条标记成功后，紧随其后的标记失败 4 次：失败方必须回滚到最近已确认状态，
// 已提交方不被牵连；成功回执只确认本操作，不得清空其他未决操作的回滚目标。
// 旧实现任何 libraryEpoch 都全清乐观快照：异集场景 B 残留「已听完」（库未听），
// 同集场景 A 被回滚过头（库已听完而界面未听）——两条都是 db≠ui 的界面失真。
async function runMarkOrderScenario(sameEpisode) {
  const backend = createLibraryBackend()
  const world = buildLibraryWorld(backend)
  backend.profileOf('rss-a').items = [
    itemFixture('a', 'https://cdn.example/a.mp3', 'A'),
    itemFixture('b', 'https://cdn.example/b.mp3', 'B'),
  ]
  await world.manager.confirmAddSubscription(subscriptionFixture('rss-a', 'Show A'))
  await settleLists()
  const [epA, epB] = world.manager.episodes.value
  const handle = backend.handle
  let success = 0
  let failures = 0
  backend.handle = async (cmd, args) => {
    if (cmd === 'podcast_playback' && args.req.kind.startsWith('mark_')) {
      if (success) {
        failures += 1
        throw new Error('database is locked')
      }
      await realSleep(40)
      success += 1
    }
    return handle(cmd, args)
  }
  world.library.markEpisodeFinished(epA)
  if (sameEpisode) world.library.markEpisodeUnplayed(epA)
  else world.library.markEpisodeFinished(epB)
  await drainAll(world)
  await settleLists()
  const target = sameEpisode ? epA : epB
  const dbStatus = backend.progress.get(target.id)?.status ?? 'unplayed'
  const uiStatus = world.library.episodeStateOf(target)?.status ?? 'unplayed'
  assert.equal(success, 1, 'only the first mark reached the backend')
  assert.ok(failures > 0, 'the follow-up mark failed with retries')
  assert.equal(
    backend.progress.get(epA.id)?.status,
    'finished',
    'the committed mark stays committed'
  )
  assert.equal(uiStatus, dbStatus, 'UI matches the library after the failed mark settles')
  if (sameEpisode) {
    assert.equal(
      uiStatus,
      'finished',
      'same-episode failure rolls back to the confirmed finished state (not past it)'
    )
  } else {
    assert.equal(
      uiStatus,
      'unplayed',
      'other-episode failure rolls back instead of keeping the optimistic patch'
    )
    assert.equal(
      world.library.episodeStates.value.has(epB.id),
      false,
      'the failed optimistic patch is fully removed'
    )
  }
}

async function testMarkOrderCommitIsolation() {
  await runMarkOrderScenario(false)
  await runMarkOrderScenario(true)
  console.log('PASS mark commit confirms only its own operation; failures roll back to confirmed state')
}

// ---------- 负责人 check-mark-ui 的语义（§3.5）：无播放器时写失败必须显式反馈 ----------
// 播放器未打开时，失败只写播放条角标（不可见）；手动标记/删历史/清空失败必须
// 弹出全局通知，且文案不得声称「下次播放自动重试」（重试耗尽后写入即被丢弃）。
async function testMutationFailureNotifiesWithoutPlayer() {
  const backend = createLibraryBackend()
  const world = buildLibraryWorld(backend)
  backend.profileOf('rss-a').items = [itemFixture('a', 'https://cdn.example/a.mp3', 'A')]
  // 预置已订阅节目，避免新增订阅的成功通知干扰失败提示断言。
  const sub = subscriptionFixture('rss-a', 'Show A')
  await backend.handle('save_subscription', { sub })
  await world.manager.loadSubscriptions()
  await world.manager.selectSubscription(sub)
  await settleLists()
  const ep = world.manager.episodes.value[0]
  const neverOpenedPlayer = !backend.requestLog.some(r => r.kind === 'prepare' || r.kind === 'start')
  assert.ok(neverOpenedPlayer, 'scenario precondition: no player session was ever opened')
  assert.equal(world.notification.visible.value, false, 'no notification before any failure')

  backend.behavior.failAll = true
  world.library.markEpisodeFinished(ep)
  await drainAll(world)
  assert.equal(
    world.notification.visible.value,
    true,
    'mark failure surfaces a global notification without an open player'
  )
  assert.equal(
    world.notification.text.value,
    'podcast.libraryWriteFailed',
    'the notification names the failed change instead of playback auto-retry'
  )
  assert.notEqual(
    world.notification.text.value,
    'podcast.saveFailed',
    'must not claim that the next playback retries automatically'
  )
  assert.equal(
    world.library.episodeStates.value.has(ep.id),
    false,
    'optimistic state still rolls back alongside the notification'
  )

  world.library.clearHistory()
  await drainAll(world)
  assert.equal(
    world.notification.visible.value,
    true,
    'clear-history failure surfaces the same explicit feedback'
  )
  backend.behavior.failAll = false
  world.notification.dismiss()
  console.log('PASS mutation failures surface explicit feedback without an open player')
}

// ---------- X6 §4.1：稳定订阅/单集 ID 贯穿播放归属；prepare 后绑定最新同 ID 载荷 ----------
// check-episode-identity.cjs 的正式版：A/B 同名节目，B 同 GUID 更新媒体地址后，
// 旧详情快照点击播放——指示灯按稳定订阅 ID 挂到 B（不凭同名标题改投 A），
// 媒体用 prepare 返回的最新同 ID 载荷（旧地址从不进入音频元素）；在播刷新不换源；
// 下一次加载用最新地址；迟到的 prepare 回复不覆盖已切换的绑定。
async function testEpisodeIdentityFollowsLatestPayload() {
  const backend = createLibraryBackend()
  const world = buildLibraryWorld(backend)
  // 记录音频元素的 src 赋值序列（模拟 App.vue :src 绑定的观察点）
  const srcLog = []
  Object.defineProperty(world.audio, 'src', {
    get() {
      return this._src ?? ''
    },
    set(value) {
      this._src = value
      srcLog.push(value)
    },
    configurable: true,
  })

  // A/B 两个同名节目：订阅 DTO 暴露稳定 ID，指示灯归属不得按标题区分
  // （A 放两集，供「迟到 prepare 不覆盖」段做真实切集）
  backend.profileOf('rss-a').items = [
    itemFixture('rss-a', 'https://cdn.example/rss-a.mp3', 'rss-a 首集'),
    itemFixture('rss-a-2', 'https://cdn.example/rss-a-2.mp3', 'rss-a 二集'),
  ]
  backend.profileOf('rss-b').items = [
    itemFixture('rss-b', 'https://cdn.example/rss-b.mp3', 'rss-b 首集'),
  ]
  for (const rss of ['rss-a', 'rss-b']) {
    await world.manager.confirmAddSubscription(subscriptionFixture(rss, 'Twin'))
    await settleLists()
  }
  const [a, b] = world.manager.subscriptions.value
  assert.ok(a.id && b.id && a.id !== b.id, '订阅 DTO 暴露稳定 ID 且互不相同')

  // 打开 B 详情：旧媒体地址的详情快照（不刷新页面直接点播的场景）
  await world.manager.selectSubscription(b)
  await settleLists()
  const oldEp = { ...world.manager.episodes.value[0] }
  assert.ok(oldEp.id, '单集携带稳定 ID')
  assert.equal(oldEp.subscription_id, b.id, '单集携带稳定订阅 ID')

  // 同 GUID 刷新：媒体地址与标题更新（AC-07 原地更新）
  const newUrl = 'https://cdn.example/twin-b-v2.mp3'
  backend.profileOf('rss-b').items = [itemFixture('rss-b', newUrl, 'Updated')]
  await backend.handle('fetch_episodes', { rssUrl: 'rss-b' })
  const fresh = (await backend.handle('podcast_local_episodes', { rssUrl: 'rss-b' })).episodes[0]
  assert.equal(fresh.id, oldEp.id, 'same GUID keeps the stable episode ID')
  assert.equal(fresh.audio_url, newUrl, 'refresh updates the media URL in place')

  // 旧快照点击播放：订阅归属按稳定 ID（rss-b，不凭同名标题改投 rss-a）；
  // 媒体绑定 prepare 返回的最新同 ID 载荷，旧地址从不进入音频元素
  world.manager.playEpisode(oldEp)
  await drainAll(world)
  assert.equal(
    world.player.currentPlayingSubUrl.value,
    'rss-b',
    '指示灯按稳定订阅 ID 归属到 B（旧实现按标题命中 A）'
  )
  assert.equal(world.player.currentPlaying.value?.id, oldEp.id, '同一稳定单集 ID 保持绑定')
  assert.equal(
    world.player.currentPlaying.value?.audio_url,
    newUrl,
    '媒体地址来自 prepare 返回的最新同 ID 载荷（旧实现绑定旧快照地址）'
  )
  assert.equal(
    world.player.currentPlaying.value?.title,
    'Updated',
    '标题随最新载荷更新（音频地址仅是媒体地址，元数据一并跟随）'
  )
  assert.deepEqual(srcLog, [newUrl], '旧媒体地址从未加载（不得先绑定旧地址再换新）')

  // 在播刷新不换源：正在播放时 RSS 再改地址，当前音频不中断、源不切换
  await beginPlaying(world)
  await playFor(world, 10_000)
  const duringUrl = 'https://cdn.example/twin-b-v3.mp3'
  backend.profileOf('rss-b').items = [itemFixture('rss-b', duringUrl, 'During')]
  await backend.handle('fetch_episodes', { rssUrl: 'rss-b' })
  const srcBefore = world.audio.src
  await playFor(world, 10_000)
  await drainAll(world)
  assert.equal(world.audio.src, srcBefore, '刷新不打断正在播放的音频（源不切换）')
  assert.equal(srcBefore, newUrl, '在播仍用加载时的地址')

  // 下一次加载用最新地址：停止后用旧快照再点播，绑定 v3 且旧地址依旧不进元素
  world.player.stop()
  await drainAll(world)
  world.manager.playEpisode({ ...oldEp })
  await drainAll(world)
  assert.equal(
    world.player.currentPlaying.value?.audio_url,
    duringUrl,
    '下一次加载使用 prepare 返回的最新媒体地址'
  )
  assert.ok(!srcLog.includes('https://cdn.example/rss-b.mp3'), '旧地址从不进入音频元素')
  assert.deepEqual(srcLog, [newUrl, '', duringUrl], '每次加载只绑定当前最新地址')

  // 迟到的 prepare 回复不得覆盖已切换的绑定（与 AC-10 写前守卫同源）：
  // B 的 prepare 在途时先后切到 A 的两集，迟到的 B 载荷不得重绑媒体或指示灯。
  // （目标集不能是当前绑定集，否则 sameEpisode 会走 togglePlay 短路而非切集。）
  const epsA = (await backend.handle('podcast_local_episodes', { rssUrl: 'rss-a' })).episodes
  assert.ok(epsA.length >= 2, 'A 节目准备两集用于切集')
  const originalHandle = backend.handle.bind(backend)
  let gateStalePrepare = true
  backend.handle = async (...args) => {
    const req = args[1]?.req
    if (
      gateStalePrepare &&
      args[0] === 'podcast_playback' &&
      req?.kind === 'prepare' &&
      req.episode_id === oldEp.id
    ) {
      await realSleep(80)
    }
    return originalHandle(...args)
  }
  await world.player.playEpisode(epsA[0], 'rss-a')
  const stalePlay = world.player.playEpisode({ ...oldEp }) // prepare 在途（80ms）
  await realSleep(10)
  await world.player.playEpisode(epsA[1], 'rss-a') // 立刻切到 A2：作废在途的 B 会话
  gateStalePrepare = false
  await stalePlay
  await drainAll(world)
  backend.handle = originalHandle
  assert.equal(world.player.currentPlaying.value?.id, epsA[1].id, '迟到的 prepare 不覆盖当前绑定')
  assert.equal(
    world.player.currentPlayingSubUrl.value,
    'rss-a',
    '指示灯跟随实际播放的节目（A 的归属同样按稳定订阅 ID）'
  )
  assert.deepEqual(
    srcLog.slice(3),
    [epsA[0].audio_url, epsA[1].audio_url],
    '切集后只绑定新集地址，迟到的旧集载荷不重绑媒体'
  )
  console.log('PASS X6 stable subscription/episode ID attribution; media binds latest same-ID payload')
}

// ---------- X6 §3.5：最近更新入口按稳定订阅 ID 打开详情（同名节目不按标题改投） ----------
// 负责人验收的遗留点：openRecentUpdate 曾按 s.title === ep.podcast_name 找订阅，
// 两个同名节目时点 B 的更新会打开 A 的详情。正式版：按单集携带的稳定订阅 ID
// 选择；找不到对应活跃订阅（ID 缺失/已退订）时退回直接播放，绝不按标题猜另一个节目。
async function testRecentUpdateEntryOpensByStableSubscriptionId() {
  const backend = createLibraryBackend()
  const world = buildLibraryWorld(backend)
  backend.profileOf('rss-a').items = [itemFixture('a1', 'https://cdn.example/a1.mp3', 'A1')]
  backend.profileOf('rss-b').items = [itemFixture('b1', 'https://cdn.example/b1.mp3', 'B1')]
  for (const rss of ['rss-a', 'rss-b']) {
    await world.manager.confirmAddSubscription(subscriptionFixture(rss, 'Twin'))
    await settleLists()
  }
  const [a, b] = world.manager.subscriptions.value
  assert.ok(a.id && b.id && a.id !== b.id, '订阅 DTO 暴露稳定 ID 且互不相同')

  // 各自增量到一条新集（存量导入不冒充更新，§3.4）：最近更新出现两条同名条目
  backend.profileOf('rss-a').items = [
    ...backend.profileOf('rss-a').items,
    itemFixture('a2', 'https://cdn.example/a2.mp3', 'A2'),
  ]
  backend.profileOf('rss-b').items = [
    ...backend.profileOf('rss-b').items,
    itemFixture('b2', 'https://cdn.example/b2.mp3', 'B2'),
  ]
  await backend.handle('fetch_episodes', { rssUrl: 'rss-a' })
  await backend.handle('fetch_episodes', { rssUrl: 'rss-b' })
  await world.library.loadHome()
  await settleLists()
  const recent = world.library.recentUpdates.value
  assert.equal(recent.length, 2, 'each show contributes exactly one update')
  assert.ok(
    recent.every(ep => ep.podcast_name === 'Twin'),
    '两条条目同名同标题——按标题选择正是旧实现的盲区'
  )
  assert.ok(recent.every(ep => ep.subscription_id), '最近更新条目携带稳定订阅 ID')
  const aEntry = recent.find(ep => ep.subscription_id === a.id)
  const bEntry = recent.find(ep => ep.subscription_id === b.id)
  assert.ok(aEntry && bEntry, '两条更新各归各订阅 ID')

  // 点 B 的更新：打开 B 的详情（旧实现按标题命中先订阅的 A）
  world.manager.openRecentUpdate(bEntry)
  assert.equal(world.manager.currentView.value, 'detail', '打开节目详情')
  await settleLists()
  assert.equal(
    world.manager.currentSub.value?.rss_url,
    'rss-b',
    '按稳定订阅 ID 打开 B（旧实现按标题打开 A）'
  )
  assert.ok(
    world.manager.episodes.value.every(ep => ep.subscription_id === b.id),
    '详情列表属于 B 节目'
  )

  // 返回首页，点 A 的更新：同样按 ID 归属到 A（归属不依赖订阅顺序）
  world.manager.goBack()
  await settleLists()
  world.manager.openRecentUpdate(aEntry)
  await settleLists()
  assert.equal(world.manager.currentView.value, 'detail')
  assert.equal(world.manager.currentSub.value?.rss_url, 'rss-a', '按稳定订阅 ID 打开 A')

  // 订阅 ID 缺失（防御路径）：不得按同名标题猜节目打开详情，退回直接播放该单集
  world.manager.goBack()
  await settleLists()
  world.manager.openRecentUpdate({ ...bEntry, subscription_id: undefined })
  await drainAll(world)
  assert.equal(world.manager.currentView.value, 'library', '找不到订阅时不打开任何详情')
  assert.equal(world.manager.currentSub.value, null, '不按节目标题回退到同名节目')
  assert.equal(world.player.currentPlaying.value?.id, bEntry.id, '退回直接播放该单集')
  console.log('PASS X6 recent-update entry opens by stable subscription ID (same-name shows)')
}

// ---------- X6 §4.1：prepare 失败不加载旧媒体地址、切集迟到的失败不自动起播 ----------
// 复核点：失败分支曾把调用方旧快照原样绑进 currentPlaying——:src 跟随 + 音频元素
// 带 autoplay，浏览器会直接加载旧地址并自动起播。正式版断言：旧地址从不进入音频
// 元素（srcLog 观察点），播放条与角标反馈保留但不开始播放；在途 prepare 被切集
// 作废后，迟到的失败回复不绑定、不起播。
async function testPrepareFailureNeverLoadsOldMediaOrAutoplays() {
  const backend = createLibraryBackend()
  const world = buildLibraryWorld(backend)
  // 记录音频元素的 src 赋值序列（模拟 App.vue :src 绑定的观察点）
  const srcLog = []
  Object.defineProperty(world.audio, 'src', {
    get() {
      return this._src ?? ''
    },
    set(value) {
      this._src = value
      srcLog.push(value)
    },
    configurable: true,
  })
  backend.profileOf('rss-a').items = [
    itemFixture('a1', 'https://cdn.example/a1.mp3', 'A1'),
    itemFixture('a2', 'https://cdn.example/a2.mp3', 'A2'),
  ]
  await world.manager.confirmAddSubscription(subscriptionFixture('rss-a', 'Show A'))
  await settleLists()
  const oldEp = { ...world.manager.episodes.value[0] }
  const newUrl = 'https://cdn.example/a1-v2.mp3'
  // 同 GUID 改址：库内与 prepare 载荷更新，旧快照仍携带旧地址
  backend.profileOf('rss-a').items = [
    { ...backend.profileOf('rss-a').items[0], audio_url: newUrl },
    backend.profileOf('rss-a').items[1],
  ]
  await backend.handle('fetch_episodes', { rssUrl: 'rss-a' })

  // prepare 失败（如数据库不可用）：播放条 + 角标反馈保留，但旧快照地址不得进入
  // 音频元素（:src + autoplay 会加载并起播旧媒体），也不开始播放
  const originalHandle = backend.handle.bind(backend)
  backend.handle = async (...args) => {
    const req = args[1]?.req
    if (
      args[0] === 'podcast_playback' &&
      req?.kind === 'prepare' &&
      req.episode_id === oldEp.id
    ) {
      throw new Error('数据库不可用')
    }
    return originalHandle(...args)
  }
  world.manager.playEpisode({ ...oldEp })
  await drainAll(world)
  assert.equal(world.player.saveState.value, 'error', '保存失败角标可见')
  assert.equal(world.player.currentPlaying.value?.id, oldEp.id, '播放条保留失败单集（可见反馈）')
  assert.equal(world.player.currentPlaying.value?.audio_url, '', '绑定载荷的媒体地址已清空')
  assert.ok(!srcLog.includes('https://cdn.example/a1.mp3'), '旧媒体地址从不进入音频元素')
  assert.equal(world.player.isPaused.value, true, 'prepare 失败不自动播放')

  // 恢复后同一点击路径可重试：prepare 成功 → 绑定最新同 ID 载荷（AC-07）
  backend.handle = originalHandle
  world.manager.playEpisode({ ...oldEp })
  await drainAll(world)
  assert.equal(world.player.currentPlaying.value?.audio_url, newUrl, '重试成功绑定最新同 ID 载荷')

  // 切集作废在途的失败 prepare：迟到的失败回复不绑定、不起播（chosen/session 双守卫）
  const epsA = (await backend.handle('podcast_local_episodes', { rssUrl: 'rss-a' })).episodes
  let gateStaleFail = true
  backend.handle = async (...args) => {
    const req = args[1]?.req
    if (
      gateStaleFail &&
      args[0] === 'podcast_playback' &&
      req?.kind === 'prepare' &&
      req.episode_id === oldEp.id
    ) {
      await realSleep(80)
      throw new Error('数据库不可用')
    }
    return originalHandle(...args)
  }
  world.player.stop()
  await drainAll(world)
  const stalePlay = world.player.playEpisode({ ...oldEp }) // prepare 在途（80ms 后失败）
  await realSleep(10)
  await world.player.playEpisode(epsA[1], 'rss-a') // 立刻切到 A2
  gateStaleFail = false
  await stalePlay
  await drainAll(world)
  backend.handle = originalHandle
  assert.equal(world.player.currentPlaying.value?.id, epsA[1].id, '迟到的失败 prepare 不覆盖切集绑定')
  assert.deepEqual(
    srcLog.slice(-1),
    [epsA[1].audio_url],
    '切集后只绑定新集地址，迟到的旧集失败不重绑媒体'
  )
  assert.ok(!srcLog.includes('https://cdn.example/a1.mp3'), '旧地址全程不进音频元素')
  console.log(
    'PASS X6 prepare failure never loads old media or autoplays; late failure after switch stays inert'
  )
}

;(async () => {
  for (const test of [
    testAc07GuidIdentitySurvivesRssChange,
    testAc08IdentityConflictsDoNotMerge,
    testAc09IncrementalRefreshAnd304AndEviction,
    testAc10OfflineCacheAndOutOfOrderResponses,
    testAc12RemoveAndClearHistoryBarrier,
    testAc13UnsubscribeResubscribeKeepsIdentity,
    testManualRefreshSingleFetchAndCancelNeverRevives,
    testManualRefreshClearsErrorAndFollowsAuthoritativeState,
    testAc15FailureFeedbackAndIdempotency,
    testStaleRefreshCycle,
    testHomeOrderingAndDetailFilterStates,
    testCancelledHistoryPlayDoesNotLightCurrentShow,
    testDetailStateFromProgressAndSwitchIsolation,
    testStatusFilterAppliesBeforePagination,
    testMarkFailureRollsBackOptimisticState,
    testMarkOrderCommitIsolation,
    testMutationFailureNotifiesWithoutPlayer,
    testEpisodeIdentityFollowsLatestPayload,
    testRecentUpdateEntryOpensByStableSubscriptionId,
    testPrepareFailureNeverLoadsOldMediaOrAutoplays,
  ]) {
    try {
      await test()
    } finally {
      for (const dispose of disposers.splice(0)) dispose()
      P.cleanupWorlds()
    }
  }
  console.log('\nALL PODCAST LIBRARY REPLAY CHECKS PASSED')
})().catch(e => {
  console.error(e)
  process.exitCode = 1
})
