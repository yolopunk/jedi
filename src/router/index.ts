import { createRouter, createWebHistory, type RouteRecordRaw } from 'vue-router'
import Agents from '@/views/Agents/index.vue'
import AiChat from '@/views/AiChat/index.vue'
import HostsManager from '@/views/hosts/HostsManager.vue'
import PodcastManager from '@/views/podcast/PodcastManager.vue'
import ScreenshotManager from '@/views/Screenshot/index.vue'
import ScreenshotOverlay from '@/views/Screenshot/Overlay.vue'
import ScreenshotPin from '@/views/Screenshot/PinWindow.vue'
import ScreenshotToolbar from '@/views/Screenshot/Toolbar.vue'
import SkillsManager from '@/views/skills/SkillsManager.vue'
import WallpaperManager from '@/views/wallpapers/WallpaperManager.vue'

const routes: Array<RouteRecordRaw> = [
  {
    path: '/',
    redirect: '/home',
  },
  { path: '/home', component: () => import('@/views/Home/index.vue') },
  { path: '/search', component: () => import('@/views/Search/index.vue') },
  { path: '/space', component: () => import('@/views/Space/index.vue') },
  { path: '/tools', component: () => import('@/views/Apps/ToolsView.vue') },
  { path: '/apps', component: () => import('@/views/Apps/index.vue') },
  { path: '/apps/pins', component: () => import('@/views/Apps/PinsView.vue') },
  { path: '/automation', component: () => import('@/views/Automation/index.vue') },
  { path: '/automation/new', component: () => import('@/views/Automation/index.vue') },
  { path: '/settings', redirect: '/settings/general' },
  {
    path: '/settings/:section',
    name: 'Settings',
    component: () => import('@/views/Settings/index.vue'),
  },
  {
    path: '/skills',
    name: 'Skills',
    component: SkillsManager,
    meta: {
      title: 'Skills',
    },
  },
  {
    path: '/hosts',
    name: 'Hosts',
    component: HostsManager,
    meta: {
      title: 'Hosts Manager',
    },
  },
  {
    path: '/wallpapers',
    name: 'Wallpapers',
    component: WallpaperManager,
    meta: {
      title: 'Wallpapers',
    },
  },
  {
    path: '/podcast',
    name: 'Podcast',
    component: PodcastManager,
    meta: {
      title: 'Podcast',
    },
  },
  {
    path: '/screenshot',
    name: 'Screenshot',
    component: ScreenshotManager,
    meta: {
      title: 'Screenshot',
    },
  },
  {
    // 截图覆盖窗口专用路由：绕过主布局，仅在有截图会话时由 Rust 创建的窗口加载
    path: '/screenshot-overlay',
    name: 'ScreenshotOverlay',
    component: ScreenshotOverlay,
    meta: {
      title: 'Screenshot Overlay',
      bare: true,
    },
  },
  {
    // 截图悬浮控制条窗口：滚动截长图 / 录屏模式由 Rust 创建
    path: '/screenshot-toolbar',
    name: 'ScreenshotToolbar',
    component: ScreenshotToolbar,
    meta: {
      title: 'Screenshot Toolbar',
      bare: true,
    },
  },
  {
    // 贴图窗口（置顶无边框）：贴图时由 Rust 创建，可同时存在多个
    path: '/screenshot-pin',
    name: 'ScreenshotPin',
    component: ScreenshotPin,
    meta: {
      title: 'Screenshot Pin',
      bare: true,
    },
  },
  {
    path: '/agents',
    name: 'Agents',
    component: Agents,
    meta: {
      title: 'Agents',
    },
  },
  {
    path: '/agents/chat',
    name: 'AiChat',
    component: AiChat,
    meta: {
      title: 'Chat',
    },
  },
  {
    path: '/chat',
    redirect: '/agents/chat',
  },
]

const router = createRouter({
  history: createWebHistory(),
  routes,
})

let returnPath = '/home'
router.afterEach((to, from, failure) => {
  if (!failure && to.name === 'Settings' && from.name !== 'Settings') {
    returnPath = from.matched.length && !from.meta.bare ? from.path : '/home'
  }
})
router.beforeEach((to, from) => {
  if (from.name === 'Settings' && to.fullPath === '/home' && returnPath !== '/home') {
    return { path: returnPath, replace: true }
  }
})

export default router
