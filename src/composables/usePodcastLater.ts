import { computed, ref } from 'vue'
import type { PodcastEpisode } from '@/api/podcast'
import { useStorage } from '@/composables/useStorage'

// ==================== 稍后听（本地书签） ====================
//
// 与 SQLite 收听资料库互补的轻量书签：用户从各列表把单集钉进「稍后听」，
// 按稳定单集 ID 持久化到本地设置存储（useStorage）；未入库的预览单集
// （无稳定 ID）回退音频地址派生键，与视图 episodeDomKey 同一算法。
// 播放时用快照载荷走 playEpisode 的稳定 ID 链路：prepare 会返回库内最新
// 同 ID 载荷（改址/改标题随加载生效），续播位置与历史语义不受快照影响。

/** 单条书签：单集的最小展示快照 + 稳定键 */
export interface PodcastLaterEntry {
  /** 稳定键：`id:<稳定 ID>` 或 `url:<音频地址摘要>`；列表判同与删除共用 */
  key: string
  /** 资料库稳定单集 ID；未入库预览为空串 */
  id: string
  title: string
  audioUrl: string
  imageUrl: string
  podcastName: string
  /** 所属订阅的稳定 ID：用于回跳所属节目详情 */
  subscriptionId: string
  /** RSS 时长原串（如 "36:00" / "2465"）；未知为空串 */
  duration: string
  pubDate: string
  /** 加入时间（本地毫秒），列表按它倒序展示 */
  savedAt: number
}

const STORAGE_KEY = 'podcastLaterList'
/** 书签上限：防止长期累积后设置文件无限膨胀；超限淘汰最早加入的条目 */
const MAX_ENTRIES = 200

// 模块级共享状态：多个视图（订阅库 tab / 播放器 / 单集列表）消费同一份
const entries = ref<PodcastLaterEntry[]>([])
const ready = ref(false)
let loading: Promise<void> | undefined

/** 与 usePodcastManager.episodeDomKey 相同的音频地址摘要（base36） */
function audioUrlHash(audioUrl: string): string {
  let hash = 0
  for (let i = 0; i < audioUrl.length; i++) {
    hash = (hash * 31 + audioUrl.charCodeAt(i)) | 0
  }
  return (hash >>> 0).toString(36)
}

/** 稳定键：优先稳定单集 ID；未入库预览回退音频地址（空地址不建键） */
function podcastLaterKeyOf(ep: Pick<PodcastEpisode, 'id' | 'audio_url'>): string {
  if (ep.id) return `id:${ep.id}`
  if (ep.audio_url) return `url:${audioUrlHash(ep.audio_url)}`
  return ''
}

/** 单集 → 书签快照（只挑展示与恢复播放所需字段，不携带 show_notes 等大字段） */
function toEntry(ep: PodcastEpisode, savedAt: number): PodcastLaterEntry {
  return {
    key: podcastLaterKeyOf(ep),
    id: ep.id ?? '',
    title: ep.title,
    audioUrl: ep.audio_url,
    imageUrl: ep.image_url,
    podcastName: ep.podcast_name,
    subscriptionId: ep.subscription_id ?? '',
    duration: ep.duration ?? '',
    pubDate: ep.pub_date ?? '',
    savedAt,
  }
}

function persist() {
  // useStorage 已按键串行写入。立即排队，避免退出时尚未触发定时器。
  void useStorage().setItem(STORAGE_KEY, entries.value)
}

function load(): Promise<void> {
  loading ??= restore()
  return loading
}

async function restore() {
  const { getItem } = useStorage()
  const saved = await getItem<PodcastLaterEntry[]>(STORAGE_KEY)
  if (Array.isArray(saved)) {
    const unique = new Map<string, PodcastLaterEntry>()
    for (const item of saved) {
      if (!item || typeof item.audioUrl !== 'string' || !item.audioUrl.trim()) continue
      const key = podcastLaterKeyOf({ id: item.id, audio_url: item.audioUrl })
      if (item.key !== key) continue
      const previous = unique.get(key)
      if (!previous || previous.savedAt < item.savedAt) unique.set(key, item)
    }
    entries.value = [...unique.values()].sort((a, b) => b.savedAt - a.savedAt).slice(0, MAX_ENTRIES)
  }
  ready.value = true
}

const sortedEntries = computed(() => [...entries.value].sort((a, b) => b.savedAt - a.savedAt))

function isLater(keyOrEp: string | Pick<PodcastEpisode, 'id' | 'audio_url'>): boolean {
  const key = typeof keyOrEp === 'string' ? keyOrEp : podcastLaterKeyOf(keyOrEp)
  if (!key) return false
  return entries.value.some(entry => entry.key === key)
}

/** 加入稍后听；已存在时不重复添加（保持原加入时间）。返回是否发生了变化 */
function add(ep: PodcastEpisode): boolean {
  if (!ready.value) return false
  const entry = toEntry(ep, Date.now())
  if (!entry.key || !entry.audioUrl) return false
  if (entries.value.some(item => item.key === entry.key)) return false
  entries.value = [entry, ...entries.value].slice(0, MAX_ENTRIES)
  persist()
  return true
}

/** 移除书签（按稳定键）。返回是否发生了变化 */
function remove(key: string): boolean {
  if (!ready.value) return false
  const before = entries.value.length
  entries.value = entries.value.filter(entry => entry.key !== key)
  if (entries.value.length !== before) {
    persist()
    return true
  }
  return false
}

/** 切换书签状态；返回切换后是否在列表中（不可建键/无音频地址时加入失败返回 false） */
function toggle(ep: PodcastEpisode): boolean {
  const key = podcastLaterKeyOf(ep)
  if (key && isLater(key)) {
    remove(key)
    return false
  }
  return add(ep)
}

/** 书签快照 → 播放载荷：字段名对齐 PodcastEpisode，空缺字段给安全默认值 */
function toEpisode(entry: PodcastLaterEntry): PodcastEpisode {
  return {
    id: entry.id || undefined,
    subscription_id: entry.subscriptionId || undefined,
    title: entry.title,
    audio_url: entry.audioUrl,
    guid: '',
    link: '',
    image_url: entry.imageUrl,
    description: '',
    show_notes: '',
    podcast_name: entry.podcastName,
    author: '',
    duration: entry.duration || undefined,
    pub_date: entry.pubDate || undefined,
    chapters: [],
  }
}

/** 清空全部书签（设置里不提供入口时仅由测试使用，谨慎调用） */
function clear() {
  if (!ready.value) return
  entries.value = []
  persist()
}

export function usePodcastLater() {
  return {
    entries: sortedEntries,
    ready,
    load,
    isLater,
    add,
    remove,
    toggle,
    toEpisode,
    clear,
  }
}

// 首个模块加载即预热：视图挂载前书签已就绪（幂等，非 Tauri 环境降级 localStorage）
void load()
