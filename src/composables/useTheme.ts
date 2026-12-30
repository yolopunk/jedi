import { mdiThemeLightDark, mdiWeatherNight, mdiWeatherSunny } from '@mdi/js'
import { invoke } from '@tauri-apps/api/core'
import { computed, ref } from 'vue'
import { useStorage } from '@/composables/useStorage'
import { vuetify } from '@/plugins/vuetify'

// 主题类型
export type ThemeMode = 'light' | 'dark' | 'system'

// 创建主题存储
const storage = useStorage()

const themeMode = ref<ThemeMode>('system')
const isDark = ref(false)
let revision = 0

function applyTheme(mode: ThemeMode) {
  const dark =
    mode === 'dark' ||
    (mode === 'system' && window.matchMedia('(prefers-color-scheme: dark)').matches)
  themeMode.value = mode
  isDark.value = dark
  document.documentElement.classList.toggle('dark-theme', dark)
  document.documentElement.classList.toggle('light-theme', !dark)
  vuetify.theme.global.name.value = dark ? 'dark' : 'light'
  void invoke('set_icon_theme', { dark }).catch(() => {})
}

function setTheme(mode: ThemeMode) {
  revision++
  applyTheme(mode)
  void storage.setItem('theme-mode', mode)
}

// 整个主窗口共享一个监听器。页面切换不重新读取设置。
function initTheme() {
  const query = window.matchMedia('(prefers-color-scheme: dark)')
  const initial = ++revision
  const update = () => {
    if (themeMode.value === 'system') applyTheme('system')
  }
  query.addEventListener('change', update)
  void storage.getItem<ThemeMode>('theme-mode').then(mode => {
    if (revision !== initial) return
    applyTheme(mode === 'dark' || mode === 'light' ? mode : 'system')
  })
  return () => {
    revision++
    query.removeEventListener('change', update)
  }
}

export function useTheme() {
  return { themeMode, isDark, setTheme, initTheme }
}

export function useThemeToggle() {
  const { themeMode, setTheme } = useTheme()

  const themeIcon = computed(() => {
    if (themeMode.value === 'dark') return mdiWeatherNight
    if (themeMode.value === 'light') return mdiWeatherSunny
    return mdiThemeLightDark
  })

  const themeTooltip = computed(() => {
    if (themeMode.value === 'dark') return 'theme.dark'
    if (themeMode.value === 'light') return 'theme.light'
    return 'theme.system'
  })

  function toggleTheme() {
    if (themeMode.value === 'light') {
      setTheme('dark')
    } else if (themeMode.value === 'dark') {
      setTheme('system')
    } else {
      setTheme('light')
    }
  }

  return { themeMode, themeIcon, themeTooltip, toggleTheme }
}
