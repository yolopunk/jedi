import { mdiCrop, mdiDns, mdiPodcast, mdiWallpaper } from '@mdi/js'
import { defineStore } from 'pinia'
import { computed, ref, watch } from 'vue'
import { useStorage } from '@/composables/useStorage'

/**
 * 桌面 shell（侧栏 / 应用库 / 管理侧栏）共享状态。
 * 目录固定为四个工具应用；顺序、固定集合与折叠偏好本地持久化，
 * 侧栏 rail、应用库和管理页共用同一份数据。
 */

/** 应用库目录项：id 稳定，作为排序与固定的持久化键。 */
export interface DesktopAppDefinition {
  id: string
  /** 应用内路由路径（路由由 src/router/index.ts 管理）。 */
  path: string
  icon: string
  /** i18n 键（desktop.shell 命名空间，见 desktop-shell-{zh,en}.ts）。 */
  nameKey: string
  descKey: string
  /** 应用库卡片/管理行 tile 的配色档位。 */
  tile: 'blue' | 'green' | 'orange' | 'purple'
}

export const DESKTOP_APPS: DesktopAppDefinition[] = [
  {
    id: 'screenshot',
    path: '/screenshot',
    icon: mdiCrop,
    nameKey: 'desktop.shell.apps.capture',
    descKey: 'desktop.shell.apps.captureDesc',
    tile: 'blue',
  },
  {
    id: 'hosts',
    path: '/hosts',
    icon: mdiDns,
    nameKey: 'desktop.shell.apps.hosts',
    descKey: 'desktop.shell.apps.hostsDesc',
    tile: 'green',
  },
  {
    id: 'wallpapers',
    path: '/wallpapers',
    icon: mdiWallpaper,
    nameKey: 'desktop.shell.apps.wallpapers',
    descKey: 'desktop.shell.apps.wallpapersDesc',
    tile: 'orange',
  },
  {
    id: 'podcast',
    path: '/podcast',
    icon: mdiPodcast,
    nameKey: 'desktop.shell.apps.podcast',
    descKey: 'desktop.shell.apps.podcastDesc',
    tile: 'purple',
  },
]

const ORDER_KEY = 'desktop.app-order'
const PINNED_KEY = 'desktop.pinned-apps'
const EXPANDED_KEY = 'desktop.apps-expanded'
const COLLAPSED_KEY = 'desktop.sidebar-collapsed'
// 旧 shell（图标栏模式）的折叠键：语义兼容（旧折叠 → 新隐藏），做一次性迁移种子。
const LEGACY_COLLAPSED_KEY = 'sidebar-collapsed'

function defaultIds(): string[] {
  return DESKTOP_APPS.map(app => app.id)
}

/** 顺序只保留已知 id；新目录项按默认顺序补在末尾。 */
function sanitizeOrder(ids: unknown): string[] {
  const known = defaultIds()
  if (!Array.isArray(ids)) return known
  const valid = sanitizePins(ids)
  for (const id of known) {
    if (!valid.includes(id)) valid.push(id)
  }
  return valid
}

/** 固定集合与已知 id 取交集并去重。 */
function sanitizePins(ids: unknown): string[] {
  const known = new Set(defaultIds())
  if (!Array.isArray(ids)) return [...known]
  return [...new Set(ids.filter((id): id is string => typeof id === 'string' && known.has(id)))]
}

function seedCollapsed(): boolean {
  try {
    return localStorage.getItem(LEGACY_COLLAPSED_KEY) === 'true'
  } catch {
    return false
  }
}

export const useDesktopStore = defineStore('desktop', () => {
  const storage = useStorage()

  const appOrder = ref<string[]>(defaultIds())
  const pinnedIds = ref<string[]>(defaultIds())
  /** 侧栏“应用”分组是否展开（设计稿的 compact 反向量）。 */
  const appsExpanded = ref(true)
  /** rail 是否收起（宽窗下隐藏整条 rail；小窗由 App.vue 以抽屉处理）。 */
  const sidebarCollapsed = ref(seedCollapsed())
  /** init 完成前不回写，避免用默认值覆盖已存偏好。 */
  const loaded = ref(false)

  let initializing: Promise<void> | undefined

  function init(): Promise<void> {
    initializing ??= restore()
    return initializing
  }

  async function restore(): Promise<void> {
    const [order, pins, expanded, collapsed] = await Promise.all([
      storage.getItem<string[]>(ORDER_KEY),
      storage.getItem<string[]>(PINNED_KEY),
      storage.getItem<boolean>(EXPANDED_KEY),
      storage.getItem<boolean>(COLLAPSED_KEY),
    ])
    appOrder.value = sanitizeOrder(order)
    pinnedIds.value = sanitizePins(pins)
    if (typeof expanded === 'boolean') appsExpanded.value = expanded
    if (typeof collapsed === 'boolean') sidebarCollapsed.value = collapsed
    loaded.value = true
  }

  // 同步执行，避免恢复产生的回调在 loaded 置 true 之后回写。
  const sync = { flush: 'sync' } as const
  watch(
    appOrder,
    () => {
      if (loaded.value) void storage.setItem(ORDER_KEY, [...appOrder.value])
    },
    sync
  )
  watch(
    pinnedIds,
    () => {
      if (loaded.value) void storage.setItem(PINNED_KEY, [...pinnedIds.value])
    },
    sync
  )
  watch(
    appsExpanded,
    value => {
      if (loaded.value) void storage.setItem(EXPANDED_KEY, value)
    },
    sync
  )
  watch(
    sidebarCollapsed,
    value => {
      if (loaded.value) void storage.setItem(COLLAPSED_KEY, value)
    },
    sync
  )

  const orderedApps = computed(() =>
    appOrder.value
      .map(id => DESKTOP_APPS.find(app => app.id === id))
      .filter((app): app is DesktopAppDefinition => app !== undefined)
  )
  /** 侧栏 rail 上展示的固定应用（保持用户排序）。 */
  const pinnedApps = computed(() =>
    orderedApps.value.filter(app => pinnedIds.value.includes(app.id))
  )

  function isPinned(id: string): boolean {
    return pinnedIds.value.includes(id)
  }

  function togglePin(id: string): void {
    if (!loaded.value) return void init().then(() => togglePin(id))
    pinnedIds.value = isPinned(id)
      ? pinnedIds.value.filter(pinned => pinned !== id)
      : [...pinnedIds.value, id]
  }

  /** 把 fromIndex 上的应用移动到 toIndex（越界时收拢到边界）。 */
  function moveApp(fromIndex: number, toIndex: number): void {
    const total = appOrder.value.length
    if (total === 0) return
    const from = Math.min(total - 1, Math.max(0, Math.round(fromIndex)))
    const to = Math.min(total - 1, Math.max(0, Math.round(toIndex)))
    if (from === to) return
    const next = [...appOrder.value]
    const [moved] = next.splice(from, 1)
    next.splice(to, 0, moved)
    appOrder.value = next
  }

  function moveAppById(id: string, toIndex: number): void {
    const from = appOrder.value.indexOf(id)
    if (from >= 0) moveApp(from, toIndex)
  }

  /** 恢复设计稿默认：默认顺序、全部固定、应用分组展开。 */
  function restoreDefaults(): void {
    if (!loaded.value) return void init().then(() => restoreDefaults())
    appOrder.value = defaultIds()
    pinnedIds.value = defaultIds()
    appsExpanded.value = true
  }

  function setSidebarCollapsed(value: boolean): void {
    if (!loaded.value) return void init().then(() => setSidebarCollapsed(value))
    sidebarCollapsed.value = value
  }

  function toggleSidebar(): void {
    if (!loaded.value) return void init().then(() => toggleSidebar())
    sidebarCollapsed.value = !sidebarCollapsed.value
  }

  function toggleAppsExpanded(): void {
    if (!loaded.value) return void init().then(() => toggleAppsExpanded())
    appsExpanded.value = !appsExpanded.value
  }

  function setAppsExpanded(value: boolean): void {
    if (!loaded.value) return void init().then(() => setAppsExpanded(value))
    appsExpanded.value = value
  }

  return {
    appOrder,
    pinnedIds,
    appsExpanded,
    sidebarCollapsed,
    loaded,
    init,
    orderedApps,
    pinnedApps,
    isPinned,
    togglePin,
    moveApp,
    moveAppById,
    restoreDefaults,
    setSidebarCollapsed,
    toggleSidebar,
    toggleAppsExpanded,
    setAppsExpanded,
  }
})
