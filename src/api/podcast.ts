import { invoke } from '@tauri-apps/api/core'

export function acknowledgePodcastExit(): Promise<void> {
  return invoke('podcast_exit_flush_done')
}

export interface PodcastEpisode {
  /** 资料库稳定单集 ID；仅未入库的预览解析为空 */
  id?: string
  /** 所属订阅的稳定 ID（§4.1）：播放指示灯归属/详情/最近更新/继续收听/退订历史
   * 共用，不凭节目标题改投；未入库预览与订阅地址均不携带（不泄露订阅地址） */
  subscription_id?: string
  title: string
  audio_url: string
  guid: string
  link: string
  image_url: string
  description: string
  show_notes: string
  podcast_name: string
  author: string
  episode_number?: string
  pub_date?: string
  duration?: string
  chapters: Chapter[]
  /** 小宇宙付费单集 */
  is_paid?: boolean
}

export interface Chapter {
  title: string
  start_time: number
  end_time?: number
}

export interface PodcastSubscription {
  /** 资料库稳定订阅 ID；取消后重订与迁移均保持不变（后端序列化一直携带） */
  id?: string
  title: string
  rss_url: string
  description: string
  image_url: string
  website: string
  categories: string[]
  language: string
  copyright: string
  author: string
  owner_name: string
  owner_email: string
  podcast_type: string
  /** FREE / PAY_EPISODE_PODCAST ...（小宇宙来源才有） */
  pay_type?: string
  paid_episode_count?: number
}

/** 库内单集进度快照：随 local_episodes / fetch_episodes 按订阅批量同查（§3.2），
 * 详情状态来源；按稳定 ID 索引，无历史/删历史/同名节目均精确归属 */
export interface PodcastEpisodeProgress {
  episode_id: string
  position_ms: number
  status: string
  last_played_at: number | null
  /** 该集全部会话的实际播放快照之和 */
  listened_ms: number
}

/** fetch_episodes 的返回：剧集 + 播客级付费信息 + 批量进度 */
export interface EpisodesPayload {
  episodes: PodcastEpisode[]
  pay_type: string
  paid_episode_count: number
  /** 库内已知的单集进度/状态（未入库预览为空） */
  progress?: PodcastEpisodeProgress[]
}

/** 手动刷新订阅（后端统一条件链，X5 收敛）：与 fetch_episodes/全库刷新共用同节目互斥、
 * ETag 条件请求与限流合并，一次调用至多一条有效 RSS 请求；频道元数据与单集在同一短事务
 * 更新；已退订节目不发起网络、绝不复活（AC-13）；失败保留缓存并抛出脱敏错误（AC-10） */
export async function refreshSubscription(rssUrl: string): Promise<PodcastSubscription> {
  return await invoke<PodcastSubscription>('refresh_subscription', { rssUrl })
}

export async function getSubscriptions(): Promise<PodcastSubscription[]> {
  return await invoke<PodcastSubscription[]>('get_subscriptions')
}

export async function saveSubscription(sub: PodcastSubscription): Promise<PodcastSubscription[]> {
  return await invoke<PodcastSubscription[]>('save_subscription', { sub })
}

export async function removeSubscription(rssUrl: string): Promise<PodcastSubscription[]> {
  return await invoke<PodcastSubscription[]>('remove_subscription', { rssUrl })
}

export async function fetchRssChannel(rssUrl: string): Promise<PodcastSubscription> {
  return await invoke<PodcastSubscription>('fetch_rss_channel', { rssUrl })
}

/** 单节目内容刷新（P3 条件链路）：携带库内 ETag/Last-Modified；304 仅更新检查时间；
 * 失败保留缓存并抛出脱敏错误；同节目并发请求合并为一次抓取 */
export async function fetchEpisodes(rssUrl: string): Promise<EpisodesPayload> {
  return await invoke<EpisodesPayload>('fetch_episodes', { rssUrl })
}

export async function importOpml(opmlContent: string): Promise<OpmlImportResult> {
  return await invoke<OpmlImportResult>('import_opml', { opmlContent })
}

/** OPML 导入返回体：完整订阅列表 + 失败明细 */
export interface OpmlImportResult {
  subscriptions: PodcastSubscription[]
  failures: OpmlImportFailure[]
}

export interface OpmlImportFailure {
  title: string
  xml_url: string
  error: string
}

// ==================== 本地缓存读 / 最近更新 / 刷新状态（P3） ====================

/** 订阅刷新状态（查询与全库刷新共用）：时间 UTC 毫秒；错误已脱敏 */
export interface PodcastRefreshState {
  subscription_id: string
  rss_url: string
  title: string
  /** 最近一次检查（含 304 与失败）；null = 从未检查 */
  last_checked_at: number | null
  /** 最近一次成功同步内容；null = 从未成功 */
  last_refresh_at: number | null
  /** 最近一次失败的脱敏错误；成功后清空 */
  refresh_error: string | null
  /** 距最近检查是否超过阈值（过期订阅，需要刷新） */
  stale: boolean
}

/** 打开节目先读本地缓存：不经网络（断网仍可浏览），按发布时间倒序；
 * 单集进度/状态随本调用按订阅批量同查（单次 IPC，无逐集往返，§3.2） */
export async function podcastLocalEpisodes(rssUrl: string): Promise<EpisodesPayload> {
  return await invoke<EpisodesPayload>('podcast_local_episodes', { rssUrl })
}

/** 跨节目「最近更新」：活跃订阅内首次入库的单集，按发布时间倒序；存量导入不冒充更新 */
export async function podcastRecentUpdates(limit = 20): Promise<PodcastEpisode[]> {
  return await invoke<PodcastEpisode[]>('podcast_recent_updates', { limit })
}

/** 刷新状态/过期查询：启动与周期检查据此决定要刷新哪些订阅；staleAfterMs 缺省 60 分钟 */
export async function podcastRefreshStates(staleAfterMs?: number): Promise<PodcastRefreshState[]> {
  return await invoke<PodcastRefreshState[]>('podcast_refresh_states', { staleAfterMs })
}

/** 全库刷新：活跃订阅共用单节目同一条条件刷新链（限制并发、同节目合并），返回最新刷新状态 */
export async function refreshPodcastLibrary(): Promise<PodcastRefreshState[]> {
  return await invoke<PodcastRefreshState[]>('refresh_podcast_library')
}

/** 添加订阅：粘贴 RSS 直链或小宇宙节目页链接均可，后端自动解析校验 */
export async function resolveSubscription(url: string): Promise<PodcastSubscription> {
  return await invoke<PodcastSubscription>('fetch_rss_channel', { rssUrl: url })
}

// ==================== 播放状态 / 收听会话 / 历史（P2） ====================

/** 结算原因：ended 仅限媒体自然到达末尾；switched/stopped 会使旧播放代次失效 */
export type PodcastSettleReason = 'paused' | 'ended' | 'switched' | 'stopped'

/** 播放状态/会话/历史的统一请求；分配代次（prepare）与读取不算收听 */
export type PodcastPlaybackRequest =
  | { kind: 'prepare'; episode_id: string }
  | {
      kind: 'start'
      episode_id: string
      generation: number
      /** 真实播放起点；同代次再次 start（缓冲恢复/迟到重试）不会把已保存位置回写得更早 */
      position_ms: number
    }
  | {
      kind: 'checkpoint'
      episode_id: string
      generation: number
      session_id: string
      /** 会话内递增修订号；同 seq 重放幂等，旧 seq 被拒绝 */
      seq: number
      position_ms: number
      /**
       * 本次会话内从 0 开始的实际播放快照：独立于跨会话总和与媒体位置，会话内单调不减；
       * 更高 seq 携带更低快照会被拒绝，历史里的时长是该集全部会话快照之和
       */
      listened_ms: number
    }
  | {
      kind: 'settle'
      episode_id: string
      generation: number
      session_id: string
      seq: number
      position_ms: number
      /** 同 checkpoint：本次会话内从 0 开始的实际播放快照，不携带其他会话的累计 */
      listened_ms: number
      reason: PodcastSettleReason
    }
  | { kind: 'mark_finished'; episode_id: string }
  | { kind: 'mark_unplayed'; episode_id: string }
  | { kind: 'reset_progress'; episode_id: string }
  | { kind: 'remove_history'; episode_id: string }
  | { kind: 'clear_history' }
  | { kind: 'history'; query?: string; limit?: number; offset?: number }
  | { kind: 'continue_listening'; limit?: number }

/** 历史条目：按单集聚合去重；取消订阅的节目保留（subscription_status = cancelled） */
export interface PodcastHistoryEntry {
  episode: PodcastEpisode
  subscription_id: string
  subscription_title: string
  subscription_status: string
  last_played_at: number
  position_ms: number
  status: string
  /** 该集全部会话的实际播放快照之和（每段会话从 0 起算） */
  listened_ms: number
}

/** 继续收听条目（收听中，按最近实际收听倒序） */
export interface PodcastContinueEntry {
  episode: PodcastEpisode
  subscription_id: string
  subscription_title: string
  last_played_at: number
  position_ms: number
  status: string
}

/** 播放状态/会话/历史的统一响应，与请求 kind 一一对应 */
export type PodcastPlaybackReply =
  | {
      kind: 'prepared'
      episode: PodcastEpisode
      generation: number
      position_ms: number
      status: string
      total_listened_ms: number
    }
  | { kind: 'started'; session_id: string; generation: number }
  | {
      kind: 'applied'
      position_ms: number
      /** 该会话当前的实际播放快照（会话内从 0 起算） */
      listened_ms: number
      status: string
      revision: number
    }
  | {
      kind: 'settled'
      position_ms: number
      /** 该会话最终的实际播放快照（会话内从 0 起算） */
      listened_ms: number
      status: string
    }
  | { kind: 'marked'; status: string; position_ms: number }
  | { kind: 'history_removed'; episode_id: string }
  | { kind: 'history_cleared'; sessions_removed: number }
  | { kind: 'history'; entries: PodcastHistoryEntry[]; total: number }
  | { kind: 'continue_listening'; entries: PodcastContinueEntry[] }

/** 播放状态/会话/历史的唯一入口：只有真实播放（start）才开会话并登记历史 */
export async function podcastPlayback(req: PodcastPlaybackRequest): Promise<PodcastPlaybackReply> {
  return await invoke<PodcastPlaybackReply>('podcast_playback', { req })
}
