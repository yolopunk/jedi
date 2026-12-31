<template>
  <div
    id="app-header"
    class="app-header"
    data-tauri-drag-region
    @mousedown="onDragMouseDown"
    @dblclick="onDragDoubleClick"
  >
    <div class="header-left" :class="{ 'header-left--mac': isMac() }">
      <button
        v-if="showSidebarToggle"
        type="button"
        class="sidebar-toggle"
        :aria-expanded="sidebarOpen"
        :aria-label="$t(sidebarOpen ? 'sidebar.collapse' : 'sidebar.expand')"
        :title="$t(sidebarOpen ? 'sidebar.collapse' : 'sidebar.expand')"
        @click="$emit('toggle-sidebar')"
      >
        <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <rect x="2" y="3.5" width="20" height="17" rx="3.5" />
          <path d="M9 4v16" />
          <path v-if="sidebarOpen" d="M5.5 7v10" stroke-width="3.5" opacity=".25" />
          <path :d="sidebarOpen ? 'M17 9l-3 3 3 3' : 'M14 9l3 3-3 3'" />
        </svg>
      </button>
      <div class="window-brand" data-tauri-drag-region>
        <img :src="logoSrc" alt="" width="22" height="22" />
        <strong>{{ $t('desktop.shell.brand') }}</strong>
        <AppVersion v-if="showSidebarToggle" />
      </div>
    </div>

    <div class="header-center" />

    <div class="header-right">
      <div class="global-actions">
        <!-- 全局快速问答（Main 稿顶栏）：带入空上下文打开问答卡，内容由用户在卡片里选择是否附加 -->
        <button
          type="button"
          class="quick-ask-btn"
          :title="$t('desktop.home.ask.quickHint')"
          :aria-label="$t('desktop.home.ask.quickHint')"
          @click="openQuickAsk"
        >
          <v-icon :icon="mdiCropFree" size="14" />
          <span class="quick-ask-label">{{ $t('desktop.home.ask.quickLabel') }}</span>
        </button>

        <v-btn
          :icon="!(hasUpdate || isInstalling || installError)"
          size="x-small"
          variant="text"
          class="header-action-btn"
          :class="{ 'update-progress-btn': hasUpdate || isInstalling || installError }"
          :aria-busy="isInstalling"
          :aria-label="updateStatus"
          @click="handleCheckUpdate"
        >
          <v-progress-circular
            v-if="isChecking || isInstalling"
            :size="15"
            :width="2"
            :indeterminate="!isInstalling || installProgress == null || installProgress >= 100"
            :model-value="installProgress ?? 0"
          />

          <v-icon
            v-if="!isChecking && !isInstalling"
            :icon="installError ? mdiAlertCircle : hasUpdate ? mdiDownloadCircle : mdiCloudSyncOutline"
            size="16"
            :class="{ 'update-available': hasUpdate || installError }"
          />
          <span v-if="hasUpdate || isInstalling || installError" class="update-progress-label">{{ updateStatus }}</span>
          <span v-if="isInstalling && installProgress != null && installProgress < 100" class="download-track" aria-hidden="true"><span :style="{ width: `${installProgress}%` }" /></span>
          <v-tooltip activator="parent" location="bottom">
            {{ updateStatus }}
          </v-tooltip>
        </v-btn>

        <v-btn
          icon
          size="x-small"
          variant="text"
          class="header-action-btn"
          :aria-label="$t(themeTooltip)"
          @click="toggleTheme"
        >
          <v-icon :icon="themeIcon" size="16" />
          <v-tooltip activator="parent" location="bottom">
            {{ $t(themeTooltip) }}
          </v-tooltip>
        </v-btn>

        <button
          type="button"
          class="lang-btn"
          :title="localeTooltip"
          :aria-label="localeTooltip"
          @click="toggleLanguage"
        >{{ currentLocale }}</button>

        <v-btn
          icon
          size="x-small"
          variant="text"
          class="header-action-btn action-primary"
          :aria-label="$t('header.settings')"
          @click="$emit('show-settings')"
        >
          <v-icon :icon="mdiCog" size="16" />
          <v-tooltip activator="parent" location="bottom">
            {{ $t('header.settings') }}
          </v-tooltip>
        </v-btn>
      </div>

      <div v-if="SHOW_WINDOW_CONTROLS" class="window-controls">
        <button type="button"
          class="window-btn"
          :aria-label="$t('windowControls.minimize')"
          @click="handleMinimize"
        >
          <v-icon :icon="mdiWindowMinimize" size="16" />
        </button>
        <button type="button"
          class="window-btn"
          :aria-label="isMaximized ? $t('windowControls.restore') : $t('windowControls.maximize')"
          @click="handleMaximize"
        >
          <v-icon :icon="isMaximized ? mdiWindowRestore : mdiWindowMaximize" size="16" />
        </button>
        <button type="button"
          class="window-btn window-btn-close"
          :aria-label="$t('windowControls.close')"
          @click="handleClose"
        >
          <v-icon :icon="mdiClose" size="16" />
        </button>
      </div>
    </div>

    <UpdateDialog
      v-if="updateInfo"
      v-model="showUpdateDialog"
      :update-info="updateInfo"
      :is-scoop-install="isScoopInstall"
      :is-installing="isInstalling"
      :progress="installProgress"
      :error="installError"
      @install="handleInstallUpdate"
    />
  </div>
</template>

<script setup lang="ts">
import {
  mdiAlertCircle,
  mdiClose,
  mdiCloudSyncOutline,
  mdiCog,
  mdiCropFree,
  mdiDownloadCircle,
  mdiWindowMaximize,
  mdiWindowMinimize,
  mdiWindowRestore,
} from '@mdi/js'
import { getCurrentWindow, type Window as TauriWindow } from '@tauri-apps/api/window'
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { openAsk, pendingAsk } from '@/agent/desktopAsk'
import { isScoopInstall as detectScoopInstall } from '@/api/app'
import AppVersion from '@/components/common/AppVersion.vue'
import UpdateDialog from '@/components/dialogs/UpdateDialog.vue'
import { useStorage } from '@/composables/useStorage'
import { useTheme, useThemeToggle } from '@/composables/useTheme'
import { useUpdate } from '@/composables/useUpdate'
import { isMac, SHOW_WINDOW_CONTROLS } from '@/utils/platform'

defineProps<{
  showSidebarToggle: boolean
  sidebarOpen: boolean
}>()

defineEmits<{
  (e: 'toggle-sidebar'): void
  (e: 'show-settings'): void
}>()

const { locale, t } = useI18n()
const { setItem } = useStorage()

let appWindow: TauriWindow | null = null

const isMaximized = ref(false)
const showUpdateDialog = ref(false)
const isScoopInstall = ref(false)

onMounted(async () => {
  isScoopInstall.value = await detectScoopInstall().catch(() => false)
})

// 使用透明品牌标记，与侧栏底色融为一体（深浅色各一份）。
const { isDark } = useTheme()
const logoSrc = computed(() =>
  isDark.value
    ? '/branding/jedi-mark-white.svg?v=jedi-koala-20261003'
    : '/branding/jedi-mark.svg?v=jedi-koala-20261003'
)

const { themeIcon, themeTooltip, toggleTheme } = useThemeToggle()
const {
  hasUpdate,
  updateInfo,
  isChecking,
  isInstalling,
  installProgress,
  installError,
  checkForUpdate,
  installUpdate,
} = useUpdate()

// 语言切换（原底栏入口迁移至标题栏）
const currentLocale = computed(() => (locale.value === 'zh' ? 'zh-CN' : 'en-US'))

const localeTooltip = computed(() => t('desktop.shell.header.language'))

/**
 * 全局快速问答：以空上下文打开问答卡。已有问答卡打开时不覆盖它，
 * 否则会把用户正在编辑的上下文和问题清空。
 */
function openQuickAsk() {
  if (pendingAsk.value) return
  openAsk({ title: '', text: '' })
}

const toggleLanguage = async () => {
  const newLang = locale.value === 'zh' ? 'en' : 'zh'
  locale.value = newLang
  await setItem('language', newLang)
}

const updateStatus = computed(() => {
  if (isInstalling.value) {
    return installProgress.value != null && installProgress.value < 100
      ? `${t('dialogs.update.downloading')} ${installProgress.value}%`
      : t('dialogs.update.inProgress')
  }
  if (installError.value) return t('dialogs.update.failed')
  if (isChecking.value) return t('settings.updateChecking')
  return hasUpdate.value && updateInfo.value
    ? t('settings.updateAvailable', { version: updateInfo.value.version })
    : t('settings.checkUpdate')
})

const handleCheckUpdate = async () => {
  if (!hasUpdate.value) {
    await checkForUpdate()
  }
  if (updateInfo.value) {
    showUpdateDialog.value = true
  }
}

const handleInstallUpdate = async () => {
  showUpdateDialog.value = false
  try {
    await installUpdate()
    showUpdateDialog.value = false
  } catch (error) {
    console.error('Failed to install update:', error)
  }
}

const checkMaximized = async () => {
  if (!appWindow) return
  try {
    isMaximized.value = await appWindow.isMaximized()
  } catch {
    // ignore
  }
}

let unlisten: (() => void) | null = null

onMounted(async () => {
  try {
    appWindow = getCurrentWindow()
  } catch (err) {
    console.error('[Jedi TitleBar] Failed to getCurrentWindow:', err)
    return
  }
  await checkMaximized()
  try {
    unlisten = await appWindow.onResized(() => {
      checkMaximized()
    })
  } catch {
    // ignore
  }
})

onUnmounted(() => {
  unlisten?.()
})

const onDragMouseDown = async (e: MouseEvent) => {
  if (!appWindow) return
  if (e.button !== 0) return
  const target = e.target as HTMLElement
  if (target.closest('.header-right, .global-actions, .header-left button, .update-notice')) {
    return
  }
  try {
    await appWindow.startDragging()
  } catch (err) {
    console.error('[Jedi TitleBar] startDragging failed:', err)
  }
}

const onDragDoubleClick = async (e: MouseEvent) => {
  if (isMac()) return

  e.preventDefault()
  if (!appWindow) return
  const target = e.target as HTMLElement
  if (target.closest('.header-right, .global-actions, .header-left button, .update-notice')) {
    return
  }
  try {
    await appWindow.toggleMaximize()
  } catch (err) {
    console.error('[Jedi TitleBar] toggleMaximize failed:', err)
  }
}

const handleMinimize = async () => {
  if (!appWindow) return
  try {
    await appWindow.minimize()
  } catch {
    // ignore
  }
}

const handleMaximize = async () => {
  if (!appWindow) return
  try {
    await appWindow.toggleMaximize()
  } catch {
    // ignore
  }
}

const handleClose = async () => {
  if (!appWindow) return
  try {
    await appWindow.close()
  } catch {
    // ignore
  }
}
</script>

<style scoped>
.app-header {
  position: fixed;
  top: 0;
  left: 0;
  right: 0;
  z-index: 50;
  display: flex;
  align-items: center;
  justify-content: space-between;
  height: 32px;
  background: linear-gradient(
    180deg,
    rgba(var(--v-theme-surface), 0.92) 0%,
    rgba(var(--v-theme-surface), 0.98) 100%
  );
  backdrop-filter: blur(12px);
  border-bottom: 1px solid rgba(var(--v-theme-on-surface), 0.08);
  user-select: none;
  -webkit-user-select: none;
  padding: 0 4px;
  -webkit-app-region: drag;
}

.header-left {
  display: flex;
  align-items: center;
  min-width: 8px;
}

.header-left--mac {
  padding-left: 78px;
}

.sidebar-toggle {
  -webkit-app-region: no-drag;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  height: 28px;
  width: 34px;
  border-radius: 5px;
  color: var(--text-muted);
  cursor: pointer;
}

.window-brand {
  display: flex;
  align-items: center;
  gap: 6px;
  margin-left: 6px;
  padding-left: 12px;
  height: 16px;
  border-left: 1px solid var(--border);
  color: var(--text);
  font-size: 15px;
  letter-spacing: -0.4px;
}

.window-brand > * {
  pointer-events: none;
}

.window-brand .app-version {
  margin-left: 2px;
  padding: 1px 5px;
  border-radius: 5px;
  background: rgb(var(--text-rgb) / 0.055);
  font-size: 11px;
  line-height: 15px;
  letter-spacing: 0;
}

@media (max-width: 560px) {
  .window-brand {
    display: none;
  }
}

.sidebar-toggle:hover {
  background: rgb(var(--text-rgb) / 0.06);
  color: var(--text);
}

.sidebar-toggle:focus-visible {
  outline: 2px solid var(--accent);
}

.header-center {
  flex: 1;
  min-width: 0;
  display: flex;
  justify-content: center;
  padding: 0 8px;
  overflow: hidden;
}

.global-actions {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  height: 26px;
  padding: 1px 4px;
  -webkit-app-region: no-drag;
}

.header-action-btn {
  border-radius: 4px;
  height: 22px !important;
  width: 22px !important;
  min-width: 22px !important;
  padding: 0 !important;
  color: rgba(var(--v-theme-on-surface), 0.68);
  transition:
    background 0.15s ease,
    color 0.15s ease;
}

.update-progress-btn {
  width: auto !important;
  max-width: min(250px, 32vw);
  padding: 0 8px !important;
  gap: 6px;
  background: rgb(var(--accent-rgb) / 0.08);
  color: rgb(var(--v-theme-primary));
}

.update-progress-label {
  font-size: 11px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.download-track { position: absolute; bottom: 0; left: 0; right: 0; height: 2px; background: rgb(var(--accent-rgb) / 0.15); }
.download-track span { display: block; height: 100%; background: var(--accent); }

.header-action-btn:hover {
  background: rgba(var(--v-theme-primary), 0.12);
  color: rgb(var(--v-theme-primary));
}

.header-action-btn:active {
  background: rgba(var(--v-theme-primary), 0.2);
}

.action-primary {
  color: rgb(var(--v-theme-primary));
}

.update-available {
  color: rgb(var(--v-theme-error));
}

/* 语言切换（原底栏文字按钮迁移至标题栏） */
.lang-btn {
  display: inline-flex;
  align-items: center;
  height: 22px;
  padding: 0 7px;
  border: 0;
  border-radius: 4px;
  background: none;
  color: rgba(var(--v-theme-on-surface), 0.68);
  font: inherit;
  font-size: 11px;
  cursor: pointer;
  transition: background 0.15s ease, color 0.15s ease;
}

.lang-btn:hover {
  background: rgba(var(--v-theme-primary), 0.12);
  color: rgb(var(--v-theme-primary));
}

.lang-btn:focus-visible {
  outline: 2px solid rgb(var(--v-theme-primary));
  outline-offset: 1px;
}

/* 全局快速问答：带可见文字；位于 .global-actions（no-drag）内，不参与标题栏拖拽 */
.quick-ask-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  height: 22px;
  padding: 0 7px;
  border: 0;
  border-radius: 4px;
  background: none;
  color: rgba(var(--v-theme-on-surface), 0.68);
  font: inherit;
  font-size: 11px;
  white-space: nowrap;
  cursor: pointer;
  transition: background 0.15s ease, color 0.15s ease;
}

.quick-ask-btn:hover {
  background: rgba(var(--v-theme-primary), 0.12);
  color: rgb(var(--v-theme-primary));
}

.quick-ask-btn:focus-visible {
  outline: 2px solid rgb(var(--v-theme-primary));
  outline-offset: 1px;
}

/* 小窗口：只留图标，文字由 title / aria-label 提供 */
@media (max-width: 760px) {
  .quick-ask-label {
    display: none;
  }

  .quick-ask-btn {
    width: 22px;
    padding: 0;
    justify-content: center;
  }
}

.header-right {
  display: flex;
  align-items: center;
  gap: 6px;
  padding-right: 4px;
  justify-content: flex-end;
  -webkit-app-region: no-drag;
}

.window-controls {
  display: flex;
  align-items: center;
}

.window-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border-radius: 4px;
  height: 24px !important;
  width: 24px !important;
  min-width: 24px !important;
  padding: 0 !important;
  margin: 0 1px;
  border: 0;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  transition: background 0.15s ease, color 0.15s ease;
}

.window-btn:hover {
  background: rgb(var(--text-rgb) / 0.08);
  color: var(--text);
}

.window-btn .v-icon {
  opacity: 0.6;
  transition: opacity 0.15s ease;
}

.window-btn:hover .v-icon {
  opacity: 1;
}

.window-btn-close:hover {
  background: rgb(var(--danger-rgb) / 0.9) !important;
}

.window-btn-close:hover .v-icon {
  color: white !important;
  opacity: 1;
}
</style>
