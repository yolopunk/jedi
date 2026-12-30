<template>
  <div class="settings-page">
    <!-- 设置自带左栏（普通侧栏由 App.vue 在 /settings 路由下隐藏） -->
    <aside class="rail" :class="{ open: navOpen }" :aria-label="t('desktop.settings.title')">
      <RouterLink to="/home" class="nav nav-back" @click="navOpen = false">
        <v-icon :icon="mdiArrowLeft" size="18" />
        <span>{{ t('desktop.settings.back') }}</span>
      </RouterLink>
      <div class="rail-title">{{ t('desktop.settings.title') }}</div>

      <div class="rail-label">{{ t('desktop.settings.groups.app') }}</div>
      <RouterLink
        v-for="entry in sectionEntries.filter(entry => entry.group === 'app')"
        :key="entry.id"
        :to="`/settings/${entry.id}`"
        class="nav"
        :class="{ selected: section === entry.id }"
        :aria-current="section === entry.id ? 'page' : undefined"
        @click="navOpen = false"
      >
        <v-icon :icon="entry.icon" size="18" />
        <span class="nav-text">{{ t(`desktop.settings.sections.${entry.id}`) }}</span>
      </RouterLink>

      <div class="rail-label">{{ t('desktop.settings.groups.assistant') }}</div>
      <RouterLink
        v-for="entry in sectionEntries.filter(entry => entry.group === 'assistant')"
        :key="entry.id"
        :to="`/settings/${entry.id}`"
        class="nav"
        :class="{ selected: section === entry.id }"
        :aria-current="section === entry.id ? 'page' : undefined"
        @click="navOpen = false"
      >
        <v-icon :icon="entry.icon" size="18" />
        <span class="nav-text">{{ t(`desktop.settings.sections.${entry.id}`) }}</span>
      </RouterLink>

      <div class="rail-label">{{ t('desktop.settings.groups.manage') }}</div>
      <RouterLink to="/space" class="nav" @click="navOpen = false">
        <v-icon :icon="mdiFolderOutline" size="18" />
        <span class="nav-text">{{ t('desktop.settings.sections.workspace') }}</span>
      </RouterLink>

      <div class="appgroup">
        <button
          type="button"
          class="appgroup-toggle"
          :aria-expanded="desktop.appsExpanded"
          :aria-label="t('desktop.shell.nav.expandApps')"
          @click="desktop.toggleAppsExpanded()"
        >
          <span>{{ t('desktop.shell.nav.appsGroup') }}</span>
          <v-icon
            :icon="mdiChevronDown"
            size="14"
            :class="{ 'chevron-folded': !desktop.appsExpanded }"
          />
        </button>
        <RouterLink
          to="/apps/pins"
          class="manage-link"
          :aria-label="t('desktop.shell.nav.manage')"
          :title="t('desktop.shell.nav.manage')"
          @click="navOpen = false"
        >
          <v-icon :icon="mdiPageLayoutSidebarLeft" size="15" />
        </RouterLink>
      </div>
      <template v-if="desktop.appsExpanded">
        <RouterLink
          v-for="app in desktop.pinnedApps"
          :key="app.id"
          :to="app.path"
          class="nav"
          @click="navOpen = false"
        >
          <v-icon :icon="app.icon" size="18" />
          <span class="nav-text">{{ t(app.nameKey) }}</span>
        </RouterLink>
      </template>
      <RouterLink to="/apps" class="nav" @click="navOpen = false">
        <v-icon :icon="mdiViewGridOutline" size="18" />
        <span class="nav-text">{{ t('desktop.settings.sections.allApps') }}</span>
      </RouterLink>
    </aside>

    <div v-if="navOpen" class="rail-scrim" @click="navOpen = false"></div>

    <main class="main">
      <header class="head">
        <button
          type="button"
          class="icon-btn"
          :aria-label="t('desktop.settings.openNav')"
          @click="navOpen = !navOpen"
        >
          <v-icon :icon="mdiMenu" size="18" />
        </button>
        <span></span>
        <button type="button" class="done" @click="finish">
          {{ t('desktop.settings.done') }}
          <v-icon :icon="mdiCheck" size="15" />
        </button>
      </header>

      <div class="sheet-scroll">
        <GeneralPane v-if="section === 'general'" />
        <AgentsPane v-else-if="section === 'agents'" />
        <PrivacyPane v-else />
      </div>
    </main>
  </div>
</template>

<script setup lang="ts">
import './settings.css'
import {
  mdiArrowLeft,
  mdiCheck,
  mdiChevronDown,
  mdiCogOutline,
  mdiFolderOutline,
  mdiMenu,
  mdiPageLayoutSidebarLeft,
  mdiRobotOutline,
  mdiShieldCheckOutline,
  mdiViewGridOutline,
} from '@mdi/js'
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { useAssistantPrefsStore } from '@/stores/assistantPrefs'
import { useDesktopStore } from '@/stores/desktop'
import AgentsPane from '@/views/Settings/AgentsPane.vue'
import GeneralPane from '@/views/Settings/GeneralPane.vue'
import PrivacyPane from '@/views/Settings/PrivacyPane.vue'

type SettingsSection = 'general' | 'agents' | 'privacy'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const desktop = useDesktopStore()
const prefs = useAssistantPrefsStore()

/** route.params.section 驱动；未知或缺失回退 general */
const section = computed<SettingsSection>(() => {
  const value = route.params.section
  return value === 'agents' || value === 'privacy' ? value : 'general'
})

const SECTION_ICONS: Record<SettingsSection, string> = {
  general: mdiCogOutline,
  privacy: mdiShieldCheckOutline,
  agents: mdiRobotOutline,
}

const sectionEntries = computed(() =>
  (['general', 'privacy', 'agents'] as const).map(id => ({
    id,
    group: id === 'general' ? 'app' : 'assistant',
    icon: SECTION_ICONS[id],
  }))
)

/** 小窗抽屉；路由切换后自动收回 */
const navOpen = ref(false)

watch(
  () => route.params.section,
  () => {
    navOpen.value = false
  }
)

/** 完成回到主入口；由路由守卫处理"返回原页面" */
function finish() {
  void router.push({ path: '/home' })
}

onMounted(() => {
  void desktop.init()
  void prefs.init()
})
</script>
