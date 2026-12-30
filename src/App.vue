<template>
  <!-- 截图覆盖窗口等无框架路由：跳过主应用布局，只渲染页面本身 -->
  <router-view v-if="isBareLayout" />
  <v-app v-else>
    <div class="app-layout" :style="{ '--title-bar-height': `${TITLE_BAR_TOTAL_HEIGHT}px` }">
      <AppHeader
        :sidebar-hidden="headerToggleVisible"
        @toggle-sidebar="toggleSidebar"
        @show-settings="goSettings"
      />
      <div class="content-wrapper">
        <!-- Sidebar（设置路由自带左栏时隐藏；小窗以覆盖抽屉呈现） -->
        <app-sidebar
          v-if="railOpen"
          :overlay="isNarrow"
          @navigate="overlayOpen = false"
        />
        <div
          v-if="railOpen && isNarrow"
          class="rail-scrim"
          @click="overlayOpen = false"
        ></div>

        <!-- Main Content Area -->
        <div class="main-area">
          <!-- Content -->
          <v-main class="jedi-main-content">
            <v-container class="py-2 px-2" height="100%" fluid>
              <router-view v-slot="{ Component }">
                <div :key="route.path" class="workspace-page">
                  <component :is="Component" @open-settings="goSettings" />
                </div>
              </router-view>
            </v-container>
          </v-main>
        </div>
      </div>
    </div>

    <AskCard />
    <!-- Dialog Components -->
    <TaskCenter v-if="taskCenter && !isBareLayout" />
    <v-snackbar v-model="taskNoticeVisible" :timeout="7000">
      {{ t(noticeTextKey(taskNoticeKind)) }}
      <template #actions>
        <v-btn variant="text" @click="openNoticeRun">{{ t('taskInbox.title') }}</v-btn>
      </template>
    </v-snackbar>

    <!-- Global Audio Element -->
    <audio
      ref="audioEl"
      class="d-none"
      :src="currentPlaying?.audio_url"
      autoplay
    ></audio>

    <!-- Splash Screen (fades out once app init completes) -->
    <SplashScreen v-if="!splashDone" :leaving="splashLeaving" @ready="handleSplashReady" />
  </v-app>
</template>

<script setup lang="ts">
import { listen } from '@tauri-apps/api/event'
import { computed, defineAsyncComponent, onMounted, onUnmounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { pendingAsk } from '@/agent/desktopAsk'
import { openTaskCenter, taskCenter } from '@/agent/taskInbox'
import {
  applyTaskNotice,
  noticeTextKey,
  openNoticeRun,
  type TaskNoticePayload,
  taskNoticeKind,
  taskNoticeRunId,
  taskNoticeVisible,
} from '@/agent/taskNotice'
import { acknowledgePodcastExit } from '@/api/podcast'
import SplashScreen from '@/components/common/SplashScreen.vue'
import AppHeader from '@/components/layout/AppHeader.vue'
import AppSidebar from '@/components/layout/AppSidebar.vue'
import AskCard from '@/components/personal/AskCard.vue'
import { useAudioPlayer } from '@/composables/useAudioPlayer'
import { usePodcastLibrary } from '@/composables/usePodcastLibrary'
import { initScreenshotHotkey } from '@/composables/useScreenshotHotkey'
import { useStorage } from '@/composables/useStorage'
import { useTheme } from '@/composables/useTheme'
import { useUpdate } from '@/composables/useUpdate'
import { useWallpaper } from '@/composables/useWallpaper'
import { useAssistantPrefsStore } from '@/stores/assistantPrefs'
import { useDesktopStore } from '@/stores/desktop'
import { TITLE_BAR_TOTAL_HEIGHT } from '@/utils/platform'

const { locale, t } = useI18n()
const { getItem } = useStorage()
const { currentPlaying, setAudioRef, cleanupAudioRef, flushPodcastOnExit } = useAudioPlayer()
// Podcast 定时刷新（§3.4）：启动检查过期订阅 + 运行期按周期（默认 60 分钟）检查。
// 这是 App.vue 对 Podcast 模块的唯一接入点；UI 内的数据刷新由各视图自行触发。
const { startAutoRefresh, stopAutoRefresh } = usePodcastLibrary()
const { startAutoCheck } = useUpdate()
const router = useRouter()
const route = useRoute()
const desktop = useDesktopStore()
const prefs = useAssistantPrefsStore()
void prefs.init()

// 覆盖窗口等独立路由不渲染主布局
const isBareLayout = computed(() => route.meta.bare === true)

// 设置路由自带左栏，隐藏普通侧栏
const settingsActive = computed(() => route.path.startsWith('/settings'))

// 小窗（≤700px）时 rail 转为覆盖抽屉，由标题栏按钮开关
const NARROW_QUERY = '(max-width: 700px)'
const isNarrow = ref(false)
const overlayOpen = ref(false)
let narrowQuery: MediaQueryList | null = null
let onNarrowChange: ((event: MediaQueryListEvent) => void) | null = null

const railOpen = computed(() => {
  if (isBareLayout.value || settingsActive.value) return false
  return isNarrow.value ? overlayOpen.value : !desktop.sidebarCollapsed
})

const headerToggleVisible = computed(
  () => !isBareLayout.value && !settingsActive.value && !railOpen.value
)

const toggleSidebar = () => {
  if (isNarrow.value) {
    overlayOpen.value = !overlayOpen.value
    return
  }
  desktop.toggleSidebar()
}

// 设置入口：标题栏齿轮、Ctrl/Cmd+, 与视图的 open-settings 事件统一走该路由
const goSettings = () => {
  void router.push('/settings/general')
}

const onGlobalKeydown = (event: KeyboardEvent) => {
  if (pendingAsk.value) return
  if ((event.ctrlKey || event.metaKey) && event.key === ',') {
    event.preventDefault()
    goSettings()
    return
  }
  if (event.key === 'Escape' && overlayOpen.value) {
    overlayOpen.value = false
  }
}

// 路由变化后自动收回小窗抽屉
watch(
  () => route.path,
  () => {
    overlayOpen.value = false
  }
)

let unlistenTasks: (() => void) | undefined

// 异常卸载只能尝试发起结算，下一次启动从最后一次有效写入恢复。
const onBeforeUnload = () => {
  void flushPodcastOnExit()
}

// 正常退出先排空已确认的播放写入，原生侧限制等待时间。
let unlistenPodcastExit: (() => void) | null = null
const onPodcastExitFlush = async () => {
  try {
    await flushPodcastOnExit()
  } finally {
    await acknowledgePodcastExit().catch(() => {})
  }
}

const audioEl = ref<HTMLAudioElement | null>(null)

// Splash state
const SPLASH_MIN_MS = 1800
const SPLASH_FADE_MS = 600
// 初始化耗时过长时，完成后仍保证启动页至少完整展示这一段，避免闪现即淡出
const SPLASH_LEAVE_FLOOR_MS = 400
const splashLeaving = ref(false)
const splashDone = ref(false)

// 计时起点 = 启动页组件实际渲染完成（@ready），与初始化 await 耗时无关
let splashStartedAt = 0
const handleSplashReady = () => {
  splashStartedAt = Date.now()
}

// 初始化完成后补足最短停留，再淡出并卸载
const scheduleSplashLeave = () => {
  const start = splashStartedAt || Date.now()
  const remain = Math.max(SPLASH_LEAVE_FLOOR_MS, SPLASH_MIN_MS - (Date.now() - start))
  window.setTimeout(() => {
    splashLeaving.value = true
    window.setTimeout(() => {
      splashDone.value = true
    }, SPLASH_FADE_MS)
  }, remain)
}

// Initialize Audio Player
watch(audioEl, el => {
  if (el) {
    setAudioRef(el)
  }
})

// Initialize language
// Capture windows share the origin, but do not have permission to open the settings store.
const displayLanguageKey = 'jedi:display-language'
function syncCaptureLanguage() {
  try {
    const lang =
      localStorage.getItem(displayLanguageKey) ??
      JSON.parse(localStorage.getItem('language') ?? 'null')
    if (lang === 'zh' || lang === 'en') locale.value = lang
  } catch {
    // Keep the default locale if local storage is unavailable.
  }
}
function publishLanguage(lang: string) {
  if (isBareLayout.value || (lang !== 'zh' && lang !== 'en')) return
  try {
    localStorage.setItem(displayLanguageKey, lang)
  } catch {
    // An unavailable display cache must not interrupt startup.
  }
}
watch(locale, publishLanguage)
const initLanguage = async () => {
  const savedLang = await getItem<string>('language')
  if (savedLang === 'zh' || savedLang === 'en') locale.value = savedLang
  publishLanguage(locale.value)
}

// Listen for tray navigation events
const { initTheme } = useTheme()
let stopTheme: (() => void) | undefined
let unlistenTray: (() => void) | null = null
const TaskCenter = defineAsyncComponent(() => import('@/views/Agents/TaskCenter.vue'))
let unlistenScreenshot: (() => void) | null = null
let unlistenScreenshotEdit: (() => void) | null = null
let unlistenScreenshotOcr: (() => void) | null = null

onMounted(async () => {
  if (isBareLayout.value) {
    syncCaptureLanguage()
    window.addEventListener('storage', syncCaptureLanguage)
    return
  }
  stopTheme = initTheme()
  await initLanguage()
  void desktop.init()
  window.addEventListener('beforeunload', onBeforeUnload)
  window.addEventListener('keydown', onGlobalKeydown)

  // 小窗断路：跨越断点时收回覆盖抽屉
  narrowQuery = window.matchMedia(NARROW_QUERY)
  isNarrow.value = narrowQuery.matches
  onNarrowChange = event => {
    isNarrow.value = event.matches
    if (!event.matches) overlayOpen.value = false
  }
  narrowQuery.addEventListener('change', onNarrowChange)

  // 把用户保存的截图快捷键同步给后端（后端启动时先注册了默认值 F1）
  void initScreenshotHotkey()
    .then(async () => {
      if (localStorage.getItem('jedi.pinKeys') !== 'on') return
      const { setPinKeys } = await import('@/api/screenshot')
      await setPinKeys(true)
    })
    .catch(err => {
      localStorage.removeItem('jedi.pinKeys')
      console.warn(err)
    })

  // Check and run wallpaper auto-update
  const { startAutoUpdateCheck } = useWallpaper()
  startAutoUpdateCheck()

  // Initialize auto-update check
  startAutoCheck()

  // 启动时刷新过期订阅，并开始周期检查（应用关闭后无后台服务，§3.4）
  startAutoRefresh()

  unlistenPodcastExit = await listen('podcast-exit-flush', onPodcastExitFlush).catch(() => null)

  // Listen for tray navigation events
  try {
    unlistenTasks = await listen<TaskNoticePayload | null>('personal-task-changed', event => {
      // 通知侧状态集中在 taskNotice：收件箱版本、snackbar 与文案键由它维护，
      // 事件数据只带稳定 runId，无群名、正文或项目路径（A12/A13）。
      const textKey = applyTaskNotice(event.payload ?? null)
      if (!textKey) return
      if (
        document.hidden &&
        prefs.notify &&
        !prefs.silent &&
        window.Notification?.permission === 'granted'
      ) {
        // 闭包捕获本次通知对应的运行：点击准确打开产生该通知的那条记录。
        const runId = taskNoticeRunId.value
        try {
          const notice = new Notification('Jedi', { body: t(textKey) })
          notice.onclick = () => {
            window.focus()
            openTaskCenter('', undefined, runId)
          }
        } catch {
          // 构造失败不影响站内未读：记录已随终态落盘，任务中心仍可追溯（PA-06）。
        }
      }
    })
    unlistenTray = await listen<string>('tray-navigate', event => {
      if (event.payload) {
        router.push(event.payload)
      }
    })
  } catch {
    // ignore if listen fails (e.g. non-Tauri env)
  }

  // Listen for screenshots captured with the "send to AI" action: bring the
  // window up, land on the chat view and queue the image as an attachment.
  try {
    const { useAiChatStore } = await import('@/stores/aiChat')
    unlistenScreenshot = await listen<string>('screenshot-captured', async event => {
      const path = event.payload
      if (!path) return
      // 在唤醒窗口前绑定接收时的会话，避免等待期间切换会话导致附件串线。
      useAiChatStore().addPendingAttachment(path)
      const { getCurrentWindow } = await import('@tauri-apps/api/window')
      const win = getCurrentWindow()
      await win.show()
      await win.setFocus()
      await router.push('/agents/chat')
    })
  } catch {
    // ignore if listen fails (e.g. non-Tauri env)
  }

  // OCR from the capture overlay lands directly in the gallery preview.
  try {
    const openGallery = async (path: string, edit: boolean) => {
      if (!path) return
      const { getCurrentWindow } = await import('@tauri-apps/api/window')
      const win = getCurrentWindow()
      await win.show()
      await win.setFocus()
      await router.push('/screenshot')
      window.dispatchEvent(
        new CustomEvent(edit ? 'jedi-screenshot-edit' : 'jedi-screenshot-ocr', { detail: path })
      )
    }
    unlistenScreenshotOcr = await listen<string>('screenshot-ocr', event =>
      openGallery(event.payload, false)
    )
    unlistenScreenshotEdit = await listen<string>('screenshot-edit', event =>
      openGallery(event.payload, true)
    )
  } catch {
    // ignore if listen fails (e.g. non-Tauri env)
  }
  scheduleSplashLeave()
})

onUnmounted(() => {
  window.removeEventListener('storage', syncCaptureLanguage)
  stopTheme?.()
  window.removeEventListener('beforeunload', onBeforeUnload)
  window.removeEventListener('keydown', onGlobalKeydown)
  if (narrowQuery && onNarrowChange) {
    narrowQuery.removeEventListener('change', onNarrowChange)
    narrowQuery = null
    onNarrowChange = null
  }
  if (!isBareLayout.value) cleanupAudioRef()
  stopAutoRefresh()
  unlistenPodcastExit?.()
  unlistenTasks?.()
  unlistenTray?.()
  unlistenScreenshot?.()
  unlistenScreenshotEdit?.()
  unlistenScreenshotOcr?.()
})
</script>

<style scoped>
/* Ensure background is applied to the layout container */
.app-layout {
  display: flex;
  flex-direction: column;
  height: 100vh;
  overflow: hidden;
  background-color: rgb(var(--v-theme-background));
  padding-top: var(--title-bar-height);
}

.content-wrapper {
  display: flex;
  flex: 1;
  overflow: hidden;
  min-height: 0;
  position: relative;
}

.main-area {
  flex: 1;
  display: flex;
  flex-direction: column;
  min-width: 0;
  overflow: hidden;
}

.jedi-main-content {
  background-color: rgb(var(--v-theme-background));
  flex: 1;
  overflow: hidden;
  display: flex;
  flex-direction: column;
}

.jedi-main-content > .v-container {
  flex: 1;
  overflow: hidden;
  padding-bottom: 0 !important; /* Remove padding to allow full height apps */
  display: flex;
  flex-direction: column;
}

/* 小窗下覆盖抽屉的遮罩 */
.rail-scrim {
  position: fixed;
  inset: var(--title-bar-height, 32px) 0 0 0;
  z-index: 80;
  background: rgb(var(--ink-rgb, 0 0 0) / 0.32);
}
</style>
