<template>
  <div class="tools-page">
    <!-- 页头：标题 + 技能与连接入口（与全部应用页的助手能力同源） -->
    <header class="page-head">
      <h1 class="page-heading">{{ $t('desktop.tools.title') }}</h1>
      <RouterLink to="/skills" class="btn btn-outline">
        <v-icon :icon="mdiRobotOutline" size="18" />
        {{ $t('desktop.tools.skills') }}
      </RouterLink>
    </header>

    <!-- 截图问答主卡：按首页现有动线，先进入截图页取图；
         截图页通过 openAsk 把待确认上下文带回首页问答卡片，本页不新增逻辑 -->
    <section class="hero">
      <div class="hero-copy">
        <span class="hero-context">
          <v-icon :icon="mdiCrop" size="20" />
          {{ $t('desktop.tools.hero.context') }}
        </span>
        <h2>{{ $t('desktop.tools.hero.heading') }}</h2>
        <p>{{ $t('desktop.tools.hero.hint') }}</p>
      </div>
      <RouterLink to="/screenshot" class="btn btn-primary">
        {{ $t('desktop.tools.hero.cta') }}
        <v-icon :icon="mdiChevronRight" size="16" />
      </RouterLink>
    </section>

    <!-- 所有工具 + 仅看固定项筛选 -->
    <div class="section-head">
      <h2>{{ $t('desktop.tools.allTools') }}</h2>
      <label class="switch-label">
        <span>{{ $t('desktop.tools.onlyPinned') }}</span>
        <v-switch
          v-model="onlyPinned"
          hide-details
          density="compact"
          :aria-label="$t('desktop.tools.onlyPinned')"
        />
      </label>
    </div>

    <div class="toolgrid">
      <section v-for="tool in visibleTools" :key="tool.id" class="tool-card">
        <div class="card-top">
          <span class="tile" :class="`tile--${tool.tile}`">
            <v-icon :icon="tool.icon" size="22" />
          </span>
          <button
            type="button"
            class="pin-btn"
            :class="isToolPinned(tool) ? 'is-on' : 'is-off'"
            :aria-pressed="isToolPinned(tool)"
            :aria-label="`${pinLabel(tool)} ${$t(tool.nameKey)}`"
            :title="pinHint(tool)"
            @click="toggleToolPin(tool)"
          >
            <v-icon :icon="mdiPinOutline" size="18" />
          </button>
        </div>
        <RouterLink :to="tool.path" class="card-link">
          <b>{{ $t(tool.nameKey) }}</b>
          <v-icon :icon="mdiChevronRight" size="14" />
        </RouterLink>
        <small class="card-desc">{{ $t(tool.descKey) }}</small>
      </section>
    </div>

    <EmptyResult
      v-if="showEmpty"
      :message="$t('desktop.tools.empty')"
      :icon="mdiPinOutline"
      :action="$t('common.clearFilters')"
      @reset="onlyPinned = false"
    />
  </div>
</template>

<script setup lang="ts">
import {
  mdiChevronRight,
  mdiClockOutline,
  mdiCrop,
  mdiFolderOutline,
  mdiPinOutline,
  mdiRobotOutline,
} from '@mdi/js'
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import EmptyResult from '@/components/common/EmptyResult.vue'
import { useStorage } from '@/composables/useStorage'
import { DESKTOP_APPS, useDesktopStore } from '@/stores/desktop'

// 工具库（Tools 设计稿 07）。图钉动作按条目分流：
//  - 截图/播客/Hosts/壁纸是桌面应用，固定状态双向复用 desktop store，
//    与侧栏 rail、全部应用、管理侧栏同源同步；
//  - 自动化与项目目录只在本页收藏（独立持久化键），不影响侧栏。
// /tools 路由与 desktop.tools 命名空间由架构师接入。
const { t } = useI18n()
const desktop = useDesktopStore()
const storage = useStorage()

type ToolKind = 'app' | 'fav'
type ToolTile = 'blue' | 'green' | 'orange' | 'purple' | 'rose' | 'steel'

interface ToolCard {
  id: string
  path: string
  icon: string
  tile: ToolTile
  /** app：图钉走 desktop store；fav：走工具库收藏集合。 */
  kind: ToolKind
  nameKey: string
  descKey: string
}

/** 设计稿的展示顺序；固定状态仍按 id 与 desktop store 对应，不受顺序影响。 */
const APP_IDS_IN_DESIGN_ORDER = ['screenshot', 'podcast', 'hosts', 'wallpapers']

/** 四个应用卡片：身份（路由/图标/配色）取自 desktop store 目录，目录缺项时跳过不渲染。 */
const appTools: ToolCard[] = APP_IDS_IN_DESIGN_ORDER.flatMap((id): ToolCard[] => {
  const app = DESKTOP_APPS.find(candidate => candidate.id === id)
  if (!app) return []
  // store 目录 id 为 screenshot，文案键沿用设计稿的 capture。
  const key = id === 'screenshot' ? 'capture' : id
  return [
    {
      id,
      path: app.path,
      icon: app.icon,
      tile: app.tile,
      kind: 'app',
      nameKey: `desktop.tools.tools.${key}.name`,
      descKey: `desktop.tools.tools.${key}.desc`,
    },
  ]
})

/** 另外两项：仅作工具库收藏，不进侧栏；配色档为本页新增变体。 */
const favTools: ToolCard[] = [
  {
    id: 'automation',
    path: '/automation',
    icon: mdiClockOutline,
    tile: 'rose',
    kind: 'fav',
    nameKey: 'desktop.tools.tools.automation.name',
    descKey: 'desktop.tools.tools.automation.desc',
  },
  {
    id: 'space',
    path: '/space',
    icon: mdiFolderOutline,
    tile: 'steel',
    kind: 'fav',
    nameKey: 'desktop.tools.tools.space.name',
    descKey: 'desktop.tools.tools.space.desc',
  },
]

const tools: ToolCard[] = [...appTools, ...favTools]
const FAV_IDS = favTools.map(tool => tool.id)

// ---------------------------------------------------------------------------
// 工具库收藏（automation / space）：独立持久化，init 完成前不回写
// ---------------------------------------------------------------------------

const FAV_STORAGE_KEY = 'desktop.tool-favorites'

const favoriteIds = ref<string[]>([])
const favLoaded = ref(false)

onMounted(async () => {
  const saved = await storage.getItem<string[]>(FAV_STORAGE_KEY)
  if (Array.isArray(saved)) {
    favoriteIds.value = saved.filter(
      (id): id is string => typeof id === 'string' && FAV_IDS.includes(id)
    )
  }
  favLoaded.value = true
})

watch(favoriteIds, ids => {
  if (favLoaded.value) void storage.setItem(FAV_STORAGE_KEY, [...ids])
})

// ---------------------------------------------------------------------------
// 固定/收藏动作与「仅看固定项」筛选
// ---------------------------------------------------------------------------

const onlyPinned = ref(false)

function isFavorite(id: string): boolean {
  return favoriteIds.value.includes(id)
}

function isToolPinned(tool: ToolCard): boolean {
  return tool.kind === 'app' ? desktop.isPinned(tool.id) : isFavorite(tool.id)
}

function toggleToolPin(tool: ToolCard): void {
  if (tool.kind === 'app') {
    desktop.togglePin(tool.id)
    return
  }
  favoriteIds.value = isFavorite(tool.id)
    ? favoriteIds.value.filter(fav => fav !== tool.id)
    : [...favoriteIds.value, tool.id]
}

const visibleTools = computed(() =>
  onlyPinned.value ? tools.filter(tool => isToolPinned(tool)) : tools
)

const showEmpty = computed(() => onlyPinned.value && visibleTools.value.length === 0)

/** 图钉的可读状态：应用叫固定/已固定，收藏项叫收藏/已收藏，两类语义不混用。 */
function pinLabel(tool: ToolCard): string {
  const on = isToolPinned(tool)
  if (tool.kind === 'app') return on ? t('desktop.tools.pinned') : t('desktop.tools.pin')
  return on ? t('desktop.tools.faved') : t('desktop.tools.fav')
}

function pinHint(tool: ToolCard): string {
  return t(tool.kind === 'app' ? 'desktop.tools.pinHint' : 'desktop.tools.favHint')
}
</script>

<style scoped>
/* 对应设计稿 .wrap（工具库单栏，窄于 .studio 双栏页） */
.tools-page {
  display: flex;
  flex-direction: column;
  gap: 23px;
  width: 100%;
  max-width: 864px;
  min-width: 0;
  margin: 0 auto;
  padding: 16px clamp(20px, 3.4vw, 36px) 40px;
  overflow-y: auto;
  font-family: var(--jedi-font-ui);
  color: var(--text);
}

.page-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}

.page-head h1 {
  margin: 0;
  font-size: 27px;
  font-weight: 600;
  letter-spacing: -0.6px;
  line-height: 1.4;
}

/* 按钮（设计稿 .outline / .primary） */
.btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  min-height: 40px;
  padding: 0 14px;
  border: 0;
  border-radius: 10px;
  font: inherit;
  font-size: 14px;
  text-decoration: none;
  cursor: pointer;
  transition: background-color var(--motion-fast) ease, color var(--motion-fast) ease,
    border-color var(--motion-fast) ease, filter var(--motion-fast) ease;
}

.btn-outline {
  border: 1px solid var(--border);
  background: var(--bg);
  color: var(--text);
}

.btn-outline:hover {
  border-color: var(--border-strong);
  background: rgb(var(--accent-rgb) / 0.06);
  color: var(--accent);
}

.btn-primary {
  background: var(--accent);
  color: var(--on-accent, #fff);
  font-weight: 600;
}

.btn-primary:hover {
  filter: brightness(0.91);
}

.btn:active {
  transform: scale(0.985);
}

.btn:focus-visible,
.card-link:focus-visible,
.pin-btn:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

/* 截图问答主卡（设计稿 .box 的 tint 变体） */
.hero {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 18px;
  flex-wrap: wrap;
  padding: 28px;
  border-radius: 13px;
  background: rgb(var(--accent-rgb) / 0.1);
}

.hero-copy {
  flex: 1;
  min-width: 220px;
}

.hero-context {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  color: var(--accent);
}

.hero h2 {
  margin: 12px 0 6px;
  font-size: 23px;
  font-weight: 600;
  line-height: 1.35;
}

.hero p {
  margin: 0;
  font-size: 13px;
  color: var(--text-muted);
}

/* 所有工具 + 仅看固定项 */
.section-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}

.section-head h2 {
  margin: 0;
  font-size: 17px;
  font-weight: 600;
}

.switch-label {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  font-size: 13px;
  color: var(--text-muted);
  cursor: pointer;
}

/* 工具卡片网格（设计稿 .grid，minmax 245px 自适应） */
.toolgrid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(245px, 100%), 1fr));
  gap: 16px;
}

.tool-card {
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-width: 0;
  padding: 16px;
  border: 1px solid var(--border);
  border-radius: 13px;
  background: var(--bg);
  transition: border-color var(--motion-fast) ease, box-shadow var(--motion-fast) ease;
}

.tool-card:hover {
  border-color: var(--border-strong);
  box-shadow: var(--shadow-md);
}

.card-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

/* tile 配色：四应用沿用桌面目录的档位，收藏项为本页 rose / steel 变体 */
.tile {
  display: inline-grid;
  place-items: center;
  width: 40px;
  height: 40px;
  flex-shrink: 0;
  border: 1px solid rgb(var(--text-rgb) / 0.08);
  border-radius: 12px;
  background: rgb(var(--accent-rgb) / 0.1);
  color: var(--accent);
}

.tile--green {
  background: #e3f4ed;
  color: #197258;
}

.tile--orange {
  background: #fff0df;
  color: #96520e;
}

.tile--purple {
  background: #efe8ff;
  color: #6b46b6;
}

.tile--rose {
  background: #f9e7ec;
  color: #a73d66;
}

.tile--steel {
  background: #e5eef6;
  color: #36648f;
}

/* 深色主题统一回落到主题蓝染底（与应用库/管理侧栏一致） */
:global(.dark-theme) .tile--green,
:global(.dark-theme) .tile--orange,
:global(.dark-theme) .tile--purple,
:global(.dark-theme) .tile--rose,
:global(.dark-theme) .tile--steel {
  background: rgb(var(--accent-rgb) / 0.12);
  color: var(--accent);
}

/* 图钉：应用=固定（同步侧栏），收藏=仅本页；状态用选中/弱化色区分 */
.pin-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 40px;
  min-height: 40px;
  padding: 0;
  border: 0;
  border-radius: 10px;
  background: transparent;
  cursor: pointer;
  transition: background-color var(--motion-fast) ease, color var(--motion-fast) ease;
}

.pin-btn.is-on {
  color: var(--accent);
}

.pin-btn.is-off {
  color: var(--text-muted);
}

.pin-btn:hover {
  background: rgb(var(--accent-rgb) / 0.08);
  color: var(--accent);
}

.card-link {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  border-radius: 9px;
  color: inherit;
  text-decoration: none;
}

.card-link:hover {
  color: var(--accent);
}

.card-link b {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 14px;
  font-weight: 600;
}

.card-desc {
  font-size: 13px;
  color: var(--text-muted);
}

/* 小窗（设计稿 820 / 560 两档） */
@media (max-width: 820px) {
  .tools-page {
    padding-inline: 20px;
  }
}

@media (max-width: 560px) {
  .tools-page {
    gap: 16px;
    padding-inline: 16px;
  }

  .hero {
    padding: 20px;
  }

  .hero h2 {
    font-size: 20px;
  }

  .switch-label {
    gap: 4px;
  }
}

@media (prefers-reduced-motion: reduce) {
  .btn,
  .tool-card,
  .pin-btn {
    transition: none;
  }

  .btn:active {
    transform: none;
  }
}
</style>
