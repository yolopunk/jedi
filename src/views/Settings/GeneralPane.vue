<template>
  <div class="pane-body">
    <header class="pane-title">
      <h1>{{ t('desktop.settings.sections.general') }}</h1>
      <small>{{ t('desktop.settings.general.subtitle') }}</small>
    </header>

    <div class="tabs" role="tablist" @keydown="navigateTabs" :aria-label="t('desktop.settings.sections.general')">
      <button
        v-for="tab in tabs"
        :key="tab.value"
        type="button"
        role="tab"
        class="tab"
        :class="{ selected: activeTab === tab.value }"
        :aria-selected="activeTab === tab.value"
        :tabindex="activeTab === tab.value ? 0 : -1"
        @click="activeTab = tab.value"
      >
        {{ tab.label }}
      </button>
    </div>

    <!-- 外观与启动 -->
    <div v-if="activeTab === 'appearance'" class="stack">
      <h2>{{ t('desktop.settings.general.theme') }}</h2>
      <div class="swatches">
        <button
          type="button"
          class="swatch"
          :class="{ selected: themeMode === 'light' }"
          :aria-pressed="themeMode === 'light'"
          @click="setTheme('light')"
        >
          <span class="sw-preview sw-light" aria-hidden="true">
            <span class="sw-side"><i class="accent"></i><i></i><i></i><i></i></span>
            <span class="sw-main">
              <span class="sw-dot"></span>
              <span class="sw-line"></span>
              <span class="sw-input"><i></i></span>
            </span>
          </span>
          {{ t('desktop.settings.general.themeLight') }}
        </button>
        <button
          type="button"
          class="swatch"
          :class="{ selected: themeMode === 'dark' }"
          :aria-pressed="themeMode === 'dark'"
          @click="setTheme('dark')"
        >
          <span class="sw-preview sw-dark" aria-hidden="true">
            <span class="sw-side"><i class="accent"></i><i></i><i></i><i></i></span>
            <span class="sw-main">
              <span class="sw-dot"></span>
              <span class="sw-line"></span>
              <span class="sw-input"><i></i></span>
            </span>
          </span>
          {{ t('desktop.settings.general.themeDark') }}
        </button>
        <button
          type="button"
          class="swatch"
          :class="{ selected: themeMode === 'system' }"
          :aria-pressed="themeMode === 'system'"
          @click="setTheme('system')"
        >
          <span class="sw-preview sw-system" aria-hidden="true">
            <span class="sw-side"><i class="accent"></i><i></i><i></i><i></i></span>
            <span class="sw-main">
              <span class="sw-dot"></span>
              <span class="sw-line"></span>
              <span class="sw-input"><i></i></span>
            </span>
          </span>
          {{ t('desktop.settings.general.themeSystem') }}
        </button>
      </div>

      <div class="items">
        <div class="item">
          <b class="grow">{{ t('desktop.settings.general.language') }}</b>
          <select
            class="sel"
            :value="locale"
            :aria-label="t('desktop.settings.general.language')"
            @change="changeLanguage(($event.target as HTMLSelectElement).value)"
          >
            <option value="zh">{{ t('desktop.settings.general.languageZh') }}</option>
            <option value="en">{{ t('desktop.settings.general.languageEn') }}</option>
          </select>
        </div>
        <div class="item">
          <span class="grow">
            <b>{{ t('desktop.settings.general.autostart') }}</b>
            <small>{{ t('desktop.settings.general.autostartHint') }}</small>
          </span>
          <button
            type="button"
            class="switch-btn"
            :class="{ on: autostartEnabled }"
            role="switch"
            :aria-checked="autostartEnabled"
            :aria-label="t('desktop.settings.general.autostart')"
            :disabled="autostartLoading"
            @click="toggleAutostart(!autostartEnabled)"
          ></button>
        </div>
        <div v-if="autostartError" class="item error-line">
          <small class="notice error">{{ t('desktop.settings.general.autostartFailed', { message: autostartError }) }}</small>
        </div>
        <!-- 关闭驻留托盘是发布版的固定行为（见 src-tauri main.rs CloseRequested），
             当前没有可写开关，按真实状态呈现为说明行而不是假开关。 -->
        <div class="item">
          <span class="grow">
            <b>{{ t('desktop.settings.general.tray') }}</b>
            <small>{{ t('desktop.settings.general.trayHint') }}</small>
          </span>
        </div>
        <div class="item">
          <span class="grow">
            <b>{{ t('desktop.settings.general.autoUpdate') }}</b>
            <small>{{ t('desktop.settings.general.autoUpdateHint') }}</small>
          </span>
          <button
            type="button"
            class="switch-btn"
            :class="{ on: autoUpdateEnabled }"
            role="switch"
            :aria-checked="autoUpdateEnabled"
            :aria-label="t('desktop.settings.general.autoUpdate')"
            @click="autoUpdateEnabled = !autoUpdateEnabled"
          ></button>
        </div>
        <div class="item">
          <span class="grow">
            <b>{{ t('desktop.settings.general.checkUpdate') }} <AppVersion /></b>
            <small v-if="hasUpdate && !isScoopInstall">
              {{ t('desktop.settings.general.updateAvailable', { version: updateInfo?.version }) }}
            </small>
            <small v-else-if="hasUpdate && isScoopInstall">
              {{ t('desktop.settings.general.scoopUpdateHint') }}
            </small>
            <small v-else-if="isChecking">{{ t('desktop.settings.general.checking') }}</small>
            <small v-else>{{ formatLastCheckTime() }}</small>
          </span>
          <button type="button" class="btn outline small" :disabled="isChecking" @click="handleManualCheck">
            {{ t('desktop.settings.general.checkUpdate') }}
          </button>
        </div>
      </div>

      <UpdateDialog
        v-if="updateInfo"
        v-model="showUpdateDialog"
        :update-info="updateInfo"
        :is-installing="isInstalling"
        :is-scoop-install="isScoopInstall"
        :progress="installProgress"
        :error="installError"
        @install="handleInstallUpdate"
      ></UpdateDialog>
    </div>

    <!-- 快捷键与通知 -->
    <div v-else-if="activeTab === 'keys'" class="stack">
      <div class="items">
        <div class="item">
          <span class="grow">
            <b>{{ t('desktop.settings.general.screenshotHotkey') }}</b>
            <small>{{ t('desktop.settings.general.screenshotHotkeyHint') }}</small>
          </span>
          <span class="hotkey-row">
            <button
              ref="hotkeyRecorderEl"
              type="button"
              class="hotkey-recorder"
              :class="{ recording: recordingHotkey, failed: !!hotkeyError }"
              :disabled="hotkeyBusy"
              :aria-label="t('desktop.settings.general.screenshotHotkey')"
              @click="toggleHotkeyRecording"
              @keydown="onHotkeyKeydown"
              @blur="recordingHotkey = false"
            >
              {{ recordingHotkey ? t('desktop.settings.general.hotkeyRecording') : prettyHotkey }}
            </button>
            <button
              type="button"
              class="btn outline small"
              :disabled="hotkey === defaultHotkey || hotkeyBusy"
              @click="resetHotkey"
            >
              {{ t('desktop.settings.general.hotkeyReset') }}
            </button>
          </span>
        </div>
        <div v-if="hotkeyError" class="item error-line" role="alert">
          <small class="notice error">{{ t('desktop.settings.general.hotkeyFailed', { message: hotkeyError }) }}</small>
        </div>
        <div class="item">
          <span class="grow">
            <b>{{ t('desktop.settings.general.notify') }}</b>
            <small>{{ t('desktop.settings.general.notifyHint') }}</small>
          </span>
          <button
            type="button"
            class="switch-btn"
            :class="{ on: prefs.notify }"
            role="switch"
            :disabled="!prefs.loaded"
            :aria-checked="prefs.notify"
            :aria-label="t('desktop.settings.general.notify')"
            @click="prefs.notify = !prefs.notify"
          ></button>
        </div>
        <div class="item">
          <span class="grow">
            <b>{{ t('desktop.settings.general.silent') }}</b>
            <small>{{ t('desktop.settings.general.silentHint') }}</small>
          </span>
          <button
            type="button"
            class="switch-btn"
            :class="{ on: prefs.silent }"
            role="switch"
            :disabled="!prefs.loaded"
            :aria-checked="prefs.silent"
            :aria-label="t('desktop.settings.general.silent')"
            @click="prefs.silent = !prefs.silent"
          ></button>
        </div>
      </div>
    </div>

    <!-- 桌面壁纸 -->
    <div v-else-if="activeTab === 'wallpaper'" class="stack">
      <div class="wp-preview">
        <img v-if="wallpaperSrc" :src="wallpaperSrc" :alt="t('desktop.settings.general.currentWallpaper')" />
        <span v-else class="wp-empty">
          {{
            wallpaperLoadFailed
              ? t('desktop.settings.general.wallpaperLoadFailed')
              : t('desktop.settings.general.currentWallpaperEmpty')
          }}
        </span>
        <span class="wp-label">{{ t('desktop.settings.general.currentWallpaper') }}</span>
      </div>

      <div class="items">
        <div class="item">
          <span class="grow">
            <b>{{ t('desktop.settings.general.wallpaperRotate') }}</b>
            <small>{{ t('desktop.settings.general.wallpaperRotateHint') }}</small>
          </span>
          <button
            type="button"
            class="switch-btn"
            :class="{ on: wallpaperSettings.autoUpdate }"
            role="switch"
            :aria-checked="wallpaperSettings.autoUpdate"
            :aria-label="t('desktop.settings.general.wallpaperRotate')"
            @click="toggleWallpaperRotate()"
          ></button>
        </div>
        <div v-if="wallpaperSettings.autoUpdate" class="item">
          <b class="grow">{{ t('desktop.settings.general.wallpaperFrequency') }}</b>
          <span class="freq-row">
            <input
              v-model.number="wallpaperSettings.frequencyDays"
              class="txt freq-input"
              type="number"
              min="1"
              :aria-label="t('desktop.settings.general.wallpaperFrequency')"
              @change="saveWallpaperSettings(wallpaperSettings)"
            />
            <small>{{ t('desktop.settings.general.wallpaperFrequencyUnit') }}</small>
          </span>
        </div>
        <div class="item">
          <b class="grow">{{ t('desktop.settings.general.wallpaperCategories') }}</b>
          <v-menu location="bottom end">
            <template #activator="{ props: menuProps }">
              <button v-bind="menuProps" type="button" class="btn outline small">
                {{
                  t('desktop.settings.general.wallpaperCategoryCount', {
                    n: wallpaperSettings.selectedCategories?.length || 0,
                  })
                }}
              </button>
            </template>
            <div class="console-menu">
              <div
                v-for="cat in allCategories"
                :key="cat"
                class="menu-item"
                :class="{ active: wallpaperSettings.selectedCategories?.includes(cat) }"
                @click="toggleCategory(cat)"
              >
                <span class="menu-check">
                  {{ wallpaperSettings.selectedCategories?.includes(cat) ? '▣' : '▢' }}
                </span>
                <span class="menu-text">{{ cat }}</span>
              </div>
            </div>
          </v-menu>
        </div>
        <div class="item">
          <small>
            {{
              t('desktop.settings.general.wallpaperLastUpdate', {
                time: wallpaperSettings.lastUpdate
                  ? new Date(wallpaperSettings.lastUpdate).toLocaleString()
                  : t('desktop.settings.general.never'),
              })
            }}
          </small>
        </div>
      </div>
    </div>

    <!-- 高级（沿用现有真实配置与状态） -->
    <div v-else class="stack">
      <div class="items">
        <div class="item">
          <b class="grow">{{ t('desktop.settings.general.advancedHostsPath') }}</b>
          <span class="hosts-row">
            <input class="txt hosts-path" type="text" readonly :value="hostsPath" :aria-label="t('desktop.settings.general.advancedHostsPath')" />
            <button
              type="button"
              class="btn outline small"
              :disabled="pathLoadFailed"
              :aria-label="t('desktop.settings.general.openFolder')"
              :title="t('desktop.settings.general.openFolder')"
              @click="openHostsFile"
            >
              <v-icon :icon="mdiFolderOpenOutline" size="16" />
            </button>
          </span>
        </div>
        <div v-if="pathLoadFailed" class="item error-line">
          <small class="notice error">{{ t('desktop.settings.general.advancedPathFailed') }}</small>
        </div>
        <div class="item">
          <span class="grow">
            <b>{{ t('desktop.settings.general.advancedBackup') }}</b>
            <small>{{ t('desktop.settings.general.advancedUnavailable') }}</small>
          </span>
          <button type="button" class="btn outline small" disabled :title="t('desktop.settings.general.advancedUnavailable')">
            {{ t('desktop.settings.general.advancedBackupBtn') }}
          </button>
        </div>
        <div class="item">
          <span class="grow">
            <b>{{ t('desktop.settings.general.advancedReset') }}</b>
            <small>{{ t('desktop.settings.general.advancedUnavailable') }}</small>
          </span>
          <button type="button" class="btn outline small" disabled :title="t('desktop.settings.general.advancedUnavailable')">
            {{ t('desktop.settings.general.advancedResetBtn') }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { mdiFolderOpenOutline } from '@mdi/js'
import { convertFileSrc } from '@tauri-apps/api/core'
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  isScoopInstall as detectScoopInstall,
  disableAutostart,
  enableAutostart,
  isAutostartEnabled,
} from '@/api/app'
import { getHostsPath } from '@/api/hosts'
import { getCurrentWallpaper, getWallpapers, showInFolder } from '@/api/wallpaper'
import AppVersion from '@/components/common/AppVersion.vue'
import { navigateTabs } from '@/components/common/tabNavigation'
import UpdateDialog from '@/components/dialogs/UpdateDialog.vue'
import { acceleratorFromEvent, useScreenshotHotkey } from '@/composables/useScreenshotHotkey'
import { useStorage } from '@/composables/useStorage'
import { useTheme } from '@/composables/useTheme'
import { useUpdate } from '@/composables/useUpdate'
import { useWallpaper } from '@/composables/useWallpaper'
import { useAssistantPrefsStore } from '@/stores/assistantPrefs'

const { locale, t } = useI18n()
const { setItem } = useStorage()
const { themeMode, setTheme } = useTheme()
const prefs = useAssistantPrefsStore()

const tabs = computed(() => [
  { value: 'appearance', label: t('desktop.settings.general.tabs.appearance') },
  { value: 'keys', label: t('desktop.settings.general.tabs.keys') },
  { value: 'wallpaper', label: t('desktop.settings.general.tabs.wallpaper') },
  { value: 'advanced', label: t('desktop.settings.general.tabs.advanced') },
])
const activeTab = ref('appearance')

// ---- 界面语言（与 GeneralSettingsTab 同一持久化键） ----
const changeLanguage = async (lang: string) => {
  locale.value = lang
  await setItem('language', lang)
}

// ---- 开机自启动 ----
const autostartEnabled = ref(false)
const autostartLoading = ref(false)
const autostartError = ref('')

async function toggleAutostart(value: boolean) {
  autostartError.value = ''
  autostartLoading.value = true
  try {
    if (value) {
      await enableAutostart()
      autostartEnabled.value = true
    } else {
      await disableAutostart()
      autostartEnabled.value = false
    }
  } catch (error) {
    autostartError.value = error instanceof Error ? error.message : String(error)
  } finally {
    autostartLoading.value = false
  }
}

// ---- 更新（复用 useUpdate 的真实持久化与检查逻辑） ----
const {
  hasUpdate,
  updateInfo,
  isChecking,
  isInstalling,
  installProgress,
  installError,
  autoUpdateEnabled,
  checkForUpdate,
  installUpdate,
  formatLastCheckTime,
} = useUpdate()

const showUpdateDialog = ref(false)
const isScoopInstall = ref(false)

async function handleManualCheck() {
  await checkForUpdate()
  if (hasUpdate.value) {
    showUpdateDialog.value = true
  }
}

async function handleInstallUpdate() {
  showUpdateDialog.value = false
  try {
    await installUpdate()
  } catch (error) {
    console.error('Failed to install update:', error)
  }
}

// ---- 截图快捷键（复用 useScreenshotHotkey 的录制与注册链路） ----
const { hotkey, hotkeyBusy, hotkeyError, applyHotkey, defaultHotkey } = useScreenshotHotkey()
const recordingHotkey = ref(false)
const hotkeyRecorderEl = ref<HTMLButtonElement | null>(null)
const prettyHotkey = computed(
  () => hotkey.value.split('+').join(' + ') || t('desktop.settings.general.hotkeyUnbound')
)

function toggleHotkeyRecording() {
  recordingHotkey.value = !recordingHotkey.value
  if (recordingHotkey.value) {
    hotkeyRecorderEl.value?.focus()
  }
}

async function onHotkeyKeydown(event: KeyboardEvent) {
  if (!recordingHotkey.value) return
  event.preventDefault()
  event.stopPropagation()
  if (event.key === 'Escape') {
    recordingHotkey.value = false
    return
  }
  const accelerator = acceleratorFromEvent(event)
  if (!accelerator) return
  recordingHotkey.value = false
  await applyHotkey(accelerator)
}

async function resetHotkey() {
  recordingHotkey.value = false
  await applyHotkey(defaultHotkey)
}

// ---- 壁纸（复用 useWallpaper 的共享配置与持久化） ----
const {
  settings: wallpaperSettings,
  saveSettings: saveWallpaperSettings,
  loadSettings,
  startAutoUpdateCheck,
} = useWallpaper()
const allCategories = ref<string[]>([])
const wallpaperSrc = ref('')
const wallpaperLoadFailed = ref(false)

function toggleWallpaperRotate() {
  wallpaperSettings.value.autoUpdate = !wallpaperSettings.value.autoUpdate
  void saveWallpaperSettings(wallpaperSettings.value)
}

async function toggleCategory(cat: string) {
  if (!wallpaperSettings.value.selectedCategories) {
    wallpaperSettings.value.selectedCategories = []
  }
  const index = wallpaperSettings.value.selectedCategories.indexOf(cat)
  if (index > -1) {
    wallpaperSettings.value.selectedCategories.splice(index, 1)
  } else {
    wallpaperSettings.value.selectedCategories.push(cat)
  }
  await saveWallpaperSettings(wallpaperSettings.value)
}

// useWallpaper 卸载时会停掉自动轮换定时器；设置页不拥有该生命周期，
// 离开页面时若轮换仍开启则把检查循环还回去（App.vue 启动时已开启一次）。
onUnmounted(() => {
  if (wallpaperSettings.value.autoUpdate) startAutoUpdateCheck()
})

// ---- 高级：Hosts 路径 ----
const hostsPath = ref('')
const pathLoadFailed = ref(false)

async function openHostsFile() {
  if (pathLoadFailed.value || !hostsPath.value) return
  try {
    await showInFolder(hostsPath.value)
  } catch (error) {
    console.error('Failed to open hosts file:', error)
  }
}

onMounted(async () => {
  void prefs.init()

  try {
    autostartLoading.value = true
    autostartEnabled.value = await isAutostartEnabled()
  } catch (error) {
    console.error('检查自启动状态失败:', error)
  } finally {
    autostartLoading.value = false
  }

  isScoopInstall.value = await detectScoopInstall().catch(() => false)

  await loadSettings()
  try {
    const wallpapers = await getWallpapers()
    allCategories.value = Array.from(new Set(wallpapers.map(w => w.category))).sort()
  } catch (error) {
    console.error('Failed to load wallpaper categories', error)
  }

  try {
    const path = await getCurrentWallpaper()
    wallpaperSrc.value = path ? convertFileSrc(path) : ''
  } catch (error) {
    console.error('Failed to load current wallpaper', error)
    wallpaperLoadFailed.value = true
  }

  try {
    hostsPath.value = await getHostsPath()
  } catch (error) {
    console.error('Failed to get hosts file path:', error)
    pathLoadFailed.value = true
  }
})
</script>

<style scoped>
/* 错误行更矮一些；全局 .item 的发丝线交给 :last-child 处理 */
.item.error-line {
  min-height: 0;
  padding-top: 2px;
}

.item.error-line small {
  margin-top: 0;
}

.hotkey-row,
.freq-row,
.hosts-row {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}

.freq-input {
  width: 84px;
}

.hosts-path {
  width: min(320px, 52vw);
  color: var(--text-muted);
  font-family: var(--jedi-font-mono);
  font-size: 12px;
}
</style>
