import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  getSubscriptions,
  type OpmlImportFailure,
  type OpmlImportResult,
  type PodcastEpisode,
  type PodcastSubscription,
  podcastLocalEpisodes,
  refreshSubscription,
  removeSubscription,
  saveSubscription,
} from '@/api/podcast'
import { useAppNotification } from '@/composables/useAppNotification'
import { useAudioPlayer } from '@/composables/useAudioPlayer'
import { usePodcastLibrary } from '@/composables/usePodcastLibrary'

export type PodcastStatusFilter = 'all' | 'unplayed' | 'in_progress' | 'finished'

export function usePodcastManager() {
  const { t } = useI18n()
  const subscriptions = ref<PodcastSubscription[]>([])
  const currentSub = ref<PodcastSubscription | null>(null)
  const episodes = ref<PodcastEpisode[]>([])
  /** 详情加载骨架屏：仅在无缓存数据时遮挡（§3.4 缓存优先） */
  const episodesLoading = ref(false)
  /** 详情网络刷新失败的脱敏错误：缓存仍可浏览，展示失败 + 最近成功时间 + 重试（AC-10） */
  const detailRefreshError = ref<string | null>(null)
  const loading = ref(false)
  const searchQuery = ref('')

  const EpisodesPageSize = 30
  const visibleEpisodeCount = ref(EpisodesPageSize)
  /**
   * 状态筛选在分页之前（§3.2）：先过滤整列表再切片，
   * 前 30 集无匹配也看得到后面页的单集（否则筛选结果被分页截断成假空态）。
   */
  const statusFilter = ref<PodcastStatusFilter>('all')
  const filteredEpisodes = computed(() => {
    if (statusFilter.value === 'all') return episodes.value
    return episodes.value.filter(
      ep => (library.episodeStateOf(ep)?.status ?? 'unplayed') === statusFilter.value
    )
  })
  const visibleEpisodes = computed(() => filteredEpisodes.value.slice(0, visibleEpisodeCount.value))
  const episodesLoadMoreTrigger = ref<HTMLElement | null>(null)
  let episodesObserver: IntersectionObserver | null = null

  // 详情页乱序隔离：只有最新一次打开/重试允许写回单集与订阅状态（AC-10）
  let detailToken = 0
  // 当前单集列表归属的节目地址：切换清空旧集、同节目重试保留缓存的判据（§3.4）
  let episodesSourceUrl: string | null = null

  const {
    currentPlaying,
    currentPlayingSubUrl,
    playbackError,
    playEpisode: globalPlayEpisode,
  } = useAudioPlayer()
  const library = usePodcastLibrary()
  const { notify } = useAppNotification()

  // 播放失败（无音频地址 / 网络错误 / 被拦截）时给用户明确提示，而不是静默无声
  watch(playbackError, err => {
    if (err) {
      notify(err, 'error')
    }
  })

  const currentView = ref<'library' | 'detail' | 'history'>('library')

  const showAddDialog = ref(false)
  const addLoading = ref(false)
  const refreshLoading = ref(false)
  const libraryRefreshLoading = ref(false)

  const showShowNotesDialog = ref(false)
  const currentShowNotesEpisode = ref<PodcastEpisode | null>(null)

  // OPML 导入结果反馈
  const showImportReport = ref(false)
  const importFailures = ref<OpmlImportFailure[]>([])
  const importAddedCount = ref(0)
  // 手动补订：失败条目带回填 URL 重新打开添加对话框
  const retryUrl = ref('')

  async function loadSubscriptions() {
    try {
      subscriptions.value = await getSubscriptions()
    } catch (e) {
      // 数据库/迁移失败明确反馈（§3.5）：列表保留，允许通过刷新重试
      console.error('[podcast] load subscriptions failed:', e)
      const message = e instanceof Error ? e.message : String(e)
      notify(t('podcast.libraryLoadFailed', { message }), 'error')
    }
  }

  /**
   * 刷新成功后的列表来源：重读本地缓存展示整库（§3.4 缓存优先）。
   * 增量刷新只返回本批同步结果，直接展示会让 RSS 滚动淘汰与旧身份行从视图消失
   * （AC-08/AC-09）；顺序与筛选仍由后端负责。本地重读失败（罕见）退回增量结果，
   * 不把刷新成功误报为失败。进度/状态随本次重读批量合并（§3.2，无逐集 IPC）。
   */
  async function localEpisodeList(
    rssUrl: string,
    fallback: PodcastEpisode[]
  ): Promise<PodcastEpisode[]> {
    try {
      const payload = await podcastLocalEpisodes(rssUrl)
      library.mergeProgressStates(payload.progress)
      return payload.episodes
    } catch (e) {
      console.error('[podcast] local re-read failed:', e)
      return fallback
    }
  }

  /**
   * 打开节目详情（§3.4 缓存优先）：先读 SQLite 本地缓存立即渲染（断网可浏览），
   * 已有数据时不以全屏加载遮挡；再异步请求 RSS 增量刷新。快速切换节目时
   * 旧响应按 token 丢弃，且每次异步返回后写前重查 token，晚到的旧读不覆盖
   * 当前节目（AC-10 / 切换隔离）。进度状态随本地缓存读批量合并（§3.2）。
   */
  async function selectSubscription(sub: PodcastSubscription) {
    currentSub.value = sub
    currentView.value = 'detail'
    detailRefreshError.value = null
    visibleEpisodeCount.value = EpisodesPageSize
    statusFilter.value = 'all'
    const token = ++detailToken
    void library.loadRefreshStates()

    let hasCache = false
    try {
      const local = await podcastLocalEpisodes(sub.rss_url)
      if (token !== detailToken) return
      // 整列表替换：切到无缓存节目时清空上一节目的残留（断网也不展示别的节目）；
      // 同节目重试走同一列表承接，缓存仍在
      episodes.value = local.episodes
      library.mergeProgressStates(local.progress)
      episodesSourceUrl = sub.rss_url
      if (local.episodes.length > 0) {
        hasCache = true
        await nextTick()
        if (token !== detailToken) return
        setupEpisodesObserver()
      }
    } catch (e) {
      // 缓存读失败不阻断：继续尝试网络刷新；残留列表属于别的节目时先清空
      // （同节目重试保留已展示缓存，等待刷新重试）
      console.error('[podcast] local episodes failed:', e)
      if (token !== detailToken) return
      if (episodesSourceUrl !== sub.rss_url) {
        episodes.value = []
      }
    }
    episodesLoading.value = !hasCache

    try {
      const payload = await library.refreshShowContent(sub.rss_url)
      if (token !== detailToken) return
      const fresh = await localEpisodeList(sub.rss_url, payload.episodes)
      // 本地重读在途期间可能已切换节目：写前重查守卫，晚到的重读不覆盖新节目（AC-10）
      if (token !== detailToken) return
      episodes.value = fresh
      episodesSourceUrl = sub.rss_url
      await nextTick()
      if (token !== detailToken) return
      setupEpisodesObserver()

      // 付费状态与频道元数据已由后端随同一次刷新事务持久化（SQLite 是唯一写入源，X5）：
      // 前端不再回写 upsert——旧实现用列表内的旧快照整体覆盖，会把库内刚同步的新标题
      // 盖回旧值，且 upsert 会在在途取消下暗中复活订阅。展示态改为从权威订阅列表重读
      // （标题/付费一并跟随库内状态）；重读失败保留当前展示，不算刷新失败。
      if (token === detailToken && currentSub.value?.rss_url === sub.rss_url) {
        try {
          const subs = await getSubscriptions()
          // 重读在途期间可能已切换/退订：写前重查，晚到的快照不覆盖当前节目（AC-10）
          if (token !== detailToken || currentSub.value?.rss_url !== sub.rss_url) return
          const freshSub = subs.find(s => s.rss_url === sub.rss_url)
          if (freshSub) {
            currentSub.value = freshSub
            const index = subscriptions.value.findIndex(s => s.rss_url === sub.rss_url)
            if (index !== -1) {
              subscriptions.value[index] = freshSub
            }
          }
        } catch (e) {
          console.error('[podcast] authoritative subscription re-read failed:', e)
        }
      }
    } catch (e: unknown) {
      if (token !== detailToken) return
      // 刷新失败保留上次成功的缓存与历史进度（AC-10）；网络等待期间不持锁由后端保证
      detailRefreshError.value = e instanceof Error ? e.message : String(e)
    } finally {
      if (token === detailToken) {
        episodesLoading.value = false
      }
    }
  }

  /** 刷新失败后的重试入口：重新走同一条缓存优先 + 网络刷新链 */
  function retryDetailRefresh() {
    if (currentSub.value) {
      void selectSubscription(currentSub.value)
    }
  }

  function goBack() {
    currentView.value = 'library'
    currentSub.value = null
    detailRefreshError.value = null
    detailToken++
    episodesSourceUrl = null
    statusFilter.value = 'all'
    if (episodesObserver) {
      episodesObserver.disconnect()
      episodesObserver = null
    }
  }

  function openHistory() {
    currentView.value = 'history'
    void library.loadHistory()
  }

  function playLatestEpisode() {
    if (episodes.value.length > 0) {
      playEpisode(episodes.value[0])
    }
  }

  function playEpisode(ep: PodcastEpisode) {
    if (!ep.podcast_name && currentSub.value) {
      ep.podcast_name = currentSub.value.title
    }
    if (!ep.image_url && currentSub.value) {
      ep.image_url = currentSub.value.image_url
    }
    // 指示灯归属（§4.1）：按单集携带的稳定订阅 ID 反查活跃订阅；已退订节目不在
    // 活跃列表 → 无指示灯；仅未入库预览回退当前节目地址。不凭节目标题改投
    // （同名节目的标题兜底会把指示灯挂到错的节目上，已删除该重复归属逻辑）。
    const inCurrentShow =
      !!currentSub.value && (!ep.id || episodes.value.some(item => item.id === ep.id))
    globalPlayEpisode(
      ep,
      subUrlForEpisode(ep) ?? (inCurrentShow ? currentSub.value?.rss_url : undefined)
    )
  }

  /**
   * 稳定订阅 ID → 活跃订阅（§4.1）：指示灯归属与最近更新入口共用的按 ID 查询。
   * 订阅 ID 缺失（未入库预览）或该订阅不在活跃列表（已退订）返回 null——
   * 不回退节目标题（同名节目会命中错的节目）；未入库预览由 playEpisode 的
   * inCurrentShow 兜底当前详情节目。
   */
  function activeSubscriptionOf(ep: PodcastEpisode): PodcastSubscription | null {
    if (!ep.subscription_id) return null
    return subscriptions.value.find(s => s.id === ep.subscription_id) ?? null
  }

  function subUrlForEpisode(ep: PodcastEpisode): string | null {
    return activeSubscriptionOf(ep)?.rss_url ?? null
  }

  /**
   * 最近更新入口（§3.5/§4.1）：按单集携带的稳定订阅 ID 打开所属节目详情并复用
   * 详情的缓存优先加载链；找不到对应活跃订阅（ID 缺失或已退订）时不凭节目标题
   * 猜另一个节目（同名节目会打开错的详情），退回直接播放该单集。
   */
  function openRecentUpdate(ep: PodcastEpisode) {
    const sub = activeSubscriptionOf(ep)
    if (sub) {
      void selectSubscription(sub)
    } else {
      playEpisode(ep)
    }
  }

  /** 列表 key / DOM 定位统一使用稳定单集 ID（§4.1）；仅未入库预览回退音频地址摘要 */
  function episodeDomKey(ep: Pick<PodcastEpisode, 'id' | 'audio_url'>): string {
    if (ep.id) return `podcast-ep-${ep.id}`
    let hash = 0
    for (let i = 0; i < ep.audio_url.length; i++) {
      hash = (hash * 31 + ep.audio_url.charCodeAt(i)) | 0
    }
    return `podcast-ep-url-${(hash >>> 0).toString(36)}`
  }

  function scrollToPlaying() {
    if (!currentPlaying.value) return
    const el = document.getElementById(episodeDomKey(currentPlaying.value))
    if (el) {
      el.scrollIntoView({ behavior: 'smooth', block: 'center' })
      el.classList.add('highlight-flash')
      setTimeout(() => el.classList.remove('highlight-flash'), 2000)
    }
  }

  function openShowNotes(ep: PodcastEpisode) {
    currentShowNotesEpisode.value = ep
    showShowNotesDialog.value = true
  }

  /**
   * 单节目手动刷新：只调用 refresh_subscription（后端统一条件链），一次点击至多一条
   * 有效 RSS 请求——频道元数据与单集由后端在同一短事务更新（X5 收敛，不再先
   * refresh_subscription 再 fetch_episodes 的双请求双链路）。已退订节目不发起网络、
   * 绝不借刷新复活（AC-13）；失败保留缓存并提示（AC-10）；同节目并发与全库/自动
   * 刷新共享后端互斥、合并与限流。单集列表随后端同步经本地重读承接（缓存优先），
   * 重读失败退回当前列表，不把刷新成功误报为空。
   * 成功同时清除该节目之前失败留下的详情横幅：200/304 都是成功检查，后端已随之
   * 清空库内 refresh_error，前端状态不得滞留旧错误（AC-10 失败可恢复）。
   */
  async function refreshSub(sub: PodcastSubscription | null) {
    if (!sub) return
    refreshLoading.value = true
    const token = detailToken
    try {
      const newSub = await refreshSubscription(sub.rss_url)
      if (currentSub.value?.rss_url === sub.rss_url && token === detailToken) {
        const fresh = await localEpisodeList(sub.rss_url, episodes.value)
        // 本地重读在途期间可能已切换节目：写前重查守卫，晚到的重读不覆盖新节目（AC-10）
        if (currentSub.value?.rss_url === sub.rss_url && token === detailToken) {
          currentSub.value = newSub
          episodes.value = fresh
          episodesSourceUrl = sub.rss_url
        }
      }
      const index = subscriptions.value.findIndex(s => s.rss_url === sub.rss_url)
      if (index !== -1) {
        subscriptions.value[index] = newSub
      }
      // 仍在该节目详情页：清掉上次失败遗留的横幅（与库内已清空的错误一致）
      if (currentSub.value?.rss_url === sub.rss_url && token === detailToken) {
        detailRefreshError.value = null
      }
      await library.loadRefreshStates()
      notify(t('podcast.subRefreshed', { title: sub.title }), 'success')
    } catch (e: unknown) {
      const message = e instanceof Error ? e.message : String(e)
      notify(t('podcast.subRefreshFailed', { message }), 'error')
      if (currentSub.value?.rss_url === sub.rss_url && token === detailToken) {
        detailRefreshError.value = message
      }
    } finally {
      refreshLoading.value = false
    }
  }

  /** 全库刷新：收敛为后端单链路（限流 + 同节目合并 + 条件请求），前端不再自拼循环 */
  async function refreshLibrary() {
    libraryRefreshLoading.value = true
    try {
      const states = await library.refreshAllShows()
      await loadSubscriptions()
      const failed = states.filter(s => s.refresh_error).length
      if (failed > 0) {
        notify(t('podcast.libraryRefreshPartial', { n: failed }), 'error')
      } else {
        notify(t('podcast.libraryRefreshed'), 'success')
      }
    } catch (e: unknown) {
      const message = e instanceof Error ? e.message : String(e)
      notify(t('podcast.libraryRefreshFailed', { message }), 'error')
    } finally {
      libraryRefreshLoading.value = false
    }
  }

  function openAddDialog() {
    resetAddDialog()
    showAddDialog.value = true
  }

  function closeAddDialog() {
    if (addLoading.value) return
    showAddDialog.value = false
    resetAddDialog()
  }

  function resetAddDialog() {
    retryUrl.value = ''
  }

  /** 添加对话框确认了一个解析成功的订阅：入库并选中（重新订阅恢复既有关系，AC-13） */
  async function confirmAddSubscription(sub: PodcastSubscription) {
    try {
      subscriptions.value = await saveSubscription(sub)
      notify(t('podcast.subscribed', { title: sub.title }), 'success')
      void library.loadHome()
      selectSubscription(sub)
    } catch (e: unknown) {
      const message = e instanceof Error ? e.message : String(e)
      notify(t('podcast.subscribeFailed', { message }), 'error')
    }
  }

  /** OPML 导入完成（AddSubscriptionDialog 的 imported 事件） */
  function handleImportResult(result: OpmlImportResult) {
    // 先算新增数，再覆盖列表
    const before = new Set(subscriptions.value.map(s => s.rss_url))
    importAddedCount.value = result.subscriptions.filter(s => !before.has(s.rss_url)).length
    subscriptions.value = result.subscriptions
    importFailures.value = result.failures

    if (importFailures.value.length > 0) {
      showImportReport.value = true
    } else if (importAddedCount.value > 0) {
      notify(t('podcast.importAdded', { n: importAddedCount.value }), 'success')
    } else {
      notify(t('podcast.importNothingNew'), 'info')
    }
    void library.loadHome()
  }

  /** 失败条目「手动添加」：关报告、开添加框并回填链接 */
  function retryFailure(failure: OpmlImportFailure) {
    showImportReport.value = false
    retryUrl.value = failure.xml_url
    showAddDialog.value = true
  }

  /** 取消订阅：历史与进度保留（后端 cancelled 状态），历史入口仍可查看（AC-13） */
  async function unsubscribe(sub: PodcastSubscription) {
    if (!confirm(`Unsubscribe from "${sub.title}"?`)) return
    try {
      subscriptions.value = await removeSubscription(sub.rss_url)
      if (currentSub.value?.rss_url === sub.rss_url) {
        goBack()
      }
      void library.loadHome()
    } catch (e: unknown) {
      const message = e instanceof Error ? e.message : String(e)
      notify(t('podcast.operationFailed', { message }), 'error')
    }
  }

  function formatMonth(dateStr?: string): string {
    if (!dateStr) return ''
    const date = new Date(dateStr)
    return date.toLocaleDateString('en-US', { month: 'short' }).toUpperCase()
  }

  function formatDay(dateStr?: string): string {
    if (!dateStr) return ''
    const date = new Date(dateStr)
    return date.getDate().toString()
  }

  function setupEpisodesObserver() {
    if (episodesObserver) {
      episodesObserver.disconnect()
    }

    episodesObserver = new IntersectionObserver(entries => {
      const entry = entries[0]
      if (!entry.isIntersecting) return
      if (visibleEpisodeCount.value >= filteredEpisodes.value.length) return
      visibleEpisodeCount.value = Math.min(
        visibleEpisodeCount.value + EpisodesPageSize,
        filteredEpisodes.value.length
      )
    })

    if (episodesLoadMoreTrigger.value) {
      episodesObserver.observe(episodesLoadMoreTrigger.value)
    }
  }

  function cleanup() {
    if (episodesObserver) {
      episodesObserver.disconnect()
      episodesObserver = null
    }
  }

  onMounted(async () => {
    loading.value = true
    await loadSubscriptions()
    void library.loadHome()
    void library.loadRefreshStates()
    loading.value = false
  })

  onBeforeUnmount(cleanup)

  return {
    // State
    subscriptions,
    currentSub,
    episodes,
    episodesLoading,
    detailRefreshError,
    loading,
    searchQuery,
    statusFilter,
    visibleEpisodes,
    visibleEpisodeCount,
    episodesLoadMoreTrigger,
    currentView,
    showAddDialog,
    addLoading,
    refreshLoading,
    libraryRefreshLoading,
    showShowNotesDialog,
    currentShowNotesEpisode,
    // Audio
    currentPlaying,
    currentPlayingSubUrl,
    showImportReport,
    importFailures,
    importAddedCount,
    retryUrl,
    // Actions
    loadSubscriptions,
    selectSubscription,
    retryDetailRefresh,
    goBack,
    openHistory,
    playLatestEpisode,
    playEpisode,
    episodeDomKey,
    subUrlForEpisode,
    openRecentUpdate,
    scrollToPlaying,
    openShowNotes,
    refreshSub,
    refreshLibrary,
    openAddDialog,
    closeAddDialog,
    confirmAddSubscription,
    handleImportResult,
    retryFailure,
    unsubscribe,
    formatMonth,
    formatDay,
    notify,
  }
}
