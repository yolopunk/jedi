<template>
  <!-- 映射列表面板（Hosts 稿 hostrow 网格） -->
  <div class="hosts-panel">
    <!-- 工具栏：筛选。新增入口统一放在分组标题行（远程订阅分组不提供），这里不再重复一个 -->
    <div class="hosts-toolbar">
      <div class="search-field">
        <v-icon :icon="mdiMagnify" size="16" class="search-icon" aria-hidden="true" />
        <input
          v-model="searchModel"
          type="text"
          class="search-input"
          :placeholder="t('desktop.hosts.entries.searchPlaceholder')"
          :aria-label="t('desktop.hosts.entries.searchPlaceholder')"
        />
      </div>
    </div>

    <!-- 列表 -->
    <div ref="tableWrapperRef" class="hosts-scroll">
      <div v-if="filteredItems.length" class="hosts-grid">
        <div class="hostrow head-row">
          <small>{{ t('desktop.hosts.entries.colIp') }}</small>
          <small>{{ t('desktop.hosts.entries.colDomain') }}</small>
          <small>{{ t('desktop.hosts.entries.colEnabled') }}</small>
          <small>{{ t('desktop.hosts.entries.colEdit') }}</small>
        </div>
        <div
          v-for="item in displayItems"
          :key="item.id"
          class="hostrow data-row"
          :class="{ disabled: !item.enabled }"
        >
          <span class="mono cell-ip">{{ item.ip }}</span>
          <span class="cell-domain">
            <span
              v-if="isConflicted(item.domain)"
              class="conflict-dot"
              :title="t('desktop.hosts.entries.conflictMark')"
              :aria-label="t('desktop.hosts.entries.conflictMark')"
            ></span>
            <button
              type="button"
              class="domain-link mono"
              :title="item.domain"
              @click="handleOpenDomain(item.domain)"
            >
              {{ item.domain }}
            </button>
          </span>
          <span class="cell-switch">
            <button
              type="button"
              role="switch"
              class="row-switch"
              :class="{ on: item.enabled }"
              :aria-checked="item.enabled"
              :aria-label="t('desktop.hosts.entries.toggleAria')"
              :disabled="locked"
              :title="remoteReadonly ? t('desktop.hosts.entries.remoteReadonly') : locked ? t('desktop.hosts.entries.lockedAria') : undefined"
              @click="toggleItemEnabled(item)"
            >
              <span class="knob"></span>
            </button>
          </span>
          <span class="cell-edit">
            <button
              v-if="!remoteReadonly"
              type="button"
              class="icon-action"
              :aria-label="t('desktop.hosts.entries.editAria')"
              :title="t('desktop.hosts.entries.editAria')"
              @click="$emit('edit-host', item.originalMap)"
            >
              <v-icon :icon="mdiPencilOutline" size="16" aria-hidden="true" />
            </button>
            <v-icon
              v-else
              :icon="mdiLockOutline"
              size="14"
              class="readonly-mark"
              :aria-label="t('desktop.hosts.entries.remoteReadonly')"
              :title="t('desktop.hosts.entries.remoteReadonly')"
            />
          </span>
        </div>
      </div>

      <!-- Loading -->
      <div v-if="loading" class="hosts-state">
        <v-progress-circular indeterminate size="20" width="2" color="primary" />
        <span>{{ t('common.loading') }}</span>
      </div>

      <!-- Empty -->
      <EmptyResult
        v-else-if="!filteredItems.length"
        :icon="filterActive ? mdiMagnify : mdiServerNetworkOff"
        :message="filterActive ? t('desktop.hosts.entries.emptyFiltered') : t('desktop.hosts.entries.emptyGroup')"
        :action="filterActive ? t('common.clearFilters') : undefined"
        @reset="searchModel = ''"
      />

      <!-- 无限滚动哨兵：进入可视区即续载下一页 -->
      <div ref="sentinelRef" class="load-sentinel" aria-hidden="true"></div>
    </div>

    <!-- 状态行 -->
    <div class="hosts-statusbar">
      <span class="group-label">{{ currentGroup.name }}</span>
      <span class="counts">
        {{
          t('desktop.hosts.entries.statusCount', {
            total: filteredItems.length,
            active: activeCount,
          })
        }}
      </span>
    </div>
  </div>
</template>

<script setup lang="ts">
import { mdiLockOutline, mdiMagnify, mdiPencilOutline, mdiServerNetworkOff } from '@mdi/js'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import EmptyResult from '@/components/common/EmptyResult.vue'
import type { Group, HostEntry } from '@/types/hosts'
import { getHostsAsItems, openDomainLink } from '@/utils/hostsUtils'

const { t } = useI18n()

const props = withDefaults(
  defineProps<{
    currentGroup: Group
    search?: string
    loading?: boolean
    /** 全局解析关闭时锁定行开关（设计稿：locked = !enabled） */
    locked?: boolean
    /** 当前分组是否为远程订阅分组（条目只读） */
    remoteReadonly?: boolean
    /** 存在启用冲突的域名（小写归一化），行内打点提示 */
    conflictedDomains?: string[]
  }>(),
  {
    search: '',
    loading: false,
    locked: false,
    remoteReadonly: false,
    conflictedDomains: () => [],
  }
)

const emit = defineEmits<{
  (e: 'update:search', value: string): void
  (e: 'update-status', host: HostEntry, enabled: boolean): void
  (e: 'edit-host', host: HostEntry): void
  (e: 'add-host', name: string): void
  (e: 'open-domain', domain: string, message: string): void
}>()

const tableWrapperRef = ref<HTMLElement | null>(null)
const sentinelRef = ref<HTMLElement | null>(null)
const itemsPerPage = 15
const currentDisplayCount = ref(itemsPerPage)

const searchModel = computed({
  get: () => props.search,
  set: value => emit('update:search', value),
})

// 设计稿过滤规则：ip + domain 拼串后 includes（大小写不敏感）
const filteredItems = computed(() => {
  if (props.loading && !props.currentGroup?.hosts) return []
  const query = props.search.trim().toLowerCase()
  const items = getHostsAsItems(props.currentGroup.hosts)
  if (!query) return items
  return items.filter(item => `${item.ip} ${item.domain}`.toLowerCase().includes(query))
})

const filterActive = computed(() => props.search.trim().length > 0)

const activeCount = computed(() => filteredItems.value.filter(item => item.enabled).length)

const displayItems = computed(() => filteredItems.value.slice(0, currentDisplayCount.value))

const hasMore = computed(() => currentDisplayCount.value < filteredItems.value.length)

const conflictedSet = computed(() => new Set(props.conflictedDomains))

function isConflicted(domain: string): boolean {
  return conflictedSet.value.has(domain.trim().toLowerCase())
}

// 只在「换分组 / 条目数变化」时重置分页：开关某一条会重算 filteredItems，
// 但那时不该把用户滚到的位置重置回第一页
watch(
  () => [props.currentGroup?.name, props.currentGroup?.hosts.length] as const,
  () => {
    currentDisplayCount.value = itemsPerPage
    // 数据到达/切换分组后主动补一次视口：首次观察哨兵时可能还没有数据，
    // 而哨兵此后一直可见、交叉状态不再变化，IO 不会再回调（会卡在第一页）
    nextTick(() => {
      void fillViewport()
    })
  }
)

watch(searchModel, () => {
  currentDisplayCount.value = itemsPerPage
})

function loadMore() {
  if (hasMore.value) {
    currentDisplayCount.value += itemsPerPage
  }
}

/** 哨兵是否已进入（或接近）滚动容器可视区 */
function isSentinelNearView(root: HTMLElement, sentinel: HTMLElement, margin = 240): boolean {
  return sentinel.getBoundingClientRect().top <= root.getBoundingClientRect().bottom + margin
}

/**
 * 内容不足一屏时主动续载，直到撑满视口（或没有更多数据）。
 * 这是无限滚动的兜底：大窗口、条目少、容器不可滚动时不会有 scroll/交叉变化。
 */
let filling = false

async function fillViewport() {
  const root = tableWrapperRef.value
  const sentinel = sentinelRef.value
  if (!root || !sentinel || filling) return

  filling = true
  try {
    let guard = 0
    while (guard < 100 && hasMore.value && isSentinelNearView(root, sentinel)) {
      loadMore()
      guard += 1
      await nextTick()
    }
  } finally {
    filling = false
  }
}

function toggleItemEnabled(item: {
  domain: string
  ip: string
  enabled: boolean
  originalMap: HostEntry
}) {
  // 远程订阅分组只读；全局解析关闭时开关已禁用，这里再拦一次
  if (props.locked) return
  item.enabled = !item.enabled
  emit('update-status', item.originalMap, item.enabled)
}

function handleOpenDomain(domain: string) {
  openDomainLink(domain)
    .then(message => {
      emit('open-domain', domain, message)
    })
    .catch(error => {
      console.error('打开域名失败:', error)
      emit('open-domain', domain, `打开域名失败: ${domain}`)
    })
}

let scrollObserver: IntersectionObserver | null = null
let resizeObserver: ResizeObserver | null = null

/**
 * 无限滚动：底部哨兵进入滚动容器可视区就补一页。
 *
 * 用 IntersectionObserver 而不是 scroll 事件，是因为内容不足一屏（大窗口、条目少）
 * 时容器根本不会滚动、也就没有 scroll 事件；此时哨兵直接可见，观察器会立刻触发续载。
 * 滚动/交叉变化之外，再由 fillViewport（数据到达、容器尺寸变化时调用）兜底。
 */
function setupInfiniteScroll() {
  const root = tableWrapperRef.value
  const target = sentinelRef.value
  if (!root || !target) return

  if (typeof IntersectionObserver !== 'undefined') {
    scrollObserver = new IntersectionObserver(
      entries => {
        if (entries.some(entry => entry.isIntersecting)) {
          loadMore()
        }
      },
      { root, rootMargin: '0px 0px 240px 0px' }
    )
    scrollObserver.observe(target)
  }

  // 窗口最大化/侧栏收起等让容器变高时，重新判断要不要续载
  if (typeof ResizeObserver !== 'undefined') {
    resizeObserver = new ResizeObserver(() => {
      void fillViewport()
    })
    resizeObserver.observe(root)
  }
}

function teardownInfiniteScroll() {
  scrollObserver?.disconnect()
  scrollObserver = null
  resizeObserver?.disconnect()
  resizeObserver = null
}

onMounted(() => {
  // 等首屏渲染完再观察，避免拿到空容器尺寸
  nextTick(() => {
    setupInfiniteScroll()
    void fillViewport()
  })
})

onUnmounted(() => {
  teardownInfiniteScroll()
})
</script>

<style scoped>
.hosts-panel {
  display: flex;
  flex-direction: column;
  min-height: 0;
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: 12px;
  overflow: hidden;
}

/* Toolbar */
.hosts-toolbar {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 10px 14px;
  border-bottom: 1px solid var(--border);
}

.search-field {
  position: relative;
  display: flex;
  align-items: center;
  flex: 1;
  max-width: 360px;
}

.search-icon {
  position: absolute;
  left: 9px;
  color: var(--text-subtle);
  pointer-events: none;
}

.search-input {
  width: 100%;
  height: 32px;
  padding: 0 10px 0 30px;
  background: var(--bg-input);
  border: 1px solid var(--border);
  border-radius: 8px;
  color: var(--text);
  font-size: 13px;
  font-family: inherit;
  outline: none;
  transition: border-color var(--motion-fast), box-shadow var(--motion-fast);
}

.search-input::placeholder {
  color: var(--text-subtle);
}

.search-field .search-input:focus {
  outline: none;
  border-color: var(--accent);
  box-shadow: 0 0 0 2px rgb(var(--accent-rgb) / 0.18);
}

/* Scroll region */
.hosts-scroll {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
}

/* hostrow grid（设计稿：minmax(0,1fr) minmax(0,1.45fr) 54px 54px） */
.hosts-grid {
  display: flex;
  flex-direction: column;
}

.hostrow {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1.45fr) 54px 54px;
  gap: 10px;
  align-items: center;
  min-height: 44px;
  padding: 4px 14px;
  border-bottom: 1px solid var(--border);
}

.hostrow:last-child {
  border-bottom: 0;
}

.head-row {
  position: sticky;
  top: 0;
  z-index: 1;
  min-height: 38px;
  background: var(--bg-elevated);
  border-bottom: 1px solid var(--border);
}

.head-row small {
  margin: 0;
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.04em;
  text-transform: uppercase;
  color: var(--text-subtle);
}

.head-row small:nth-of-type(n + 3) {
  text-align: center;
}

.data-row:hover {
  background: var(--bg-elevated);
}

.data-row > span {
  min-width: 0;
}

.mono {
  font-family: var(--jedi-font-mono);
  font-size: 12.5px;
  overflow-wrap: anywhere;
}

.cell-ip {
  color: var(--text-muted);
}

.cell-domain {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.conflict-dot {
  flex-shrink: 0;
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--warning);
}

.domain-link {
  max-width: 100%;
  padding: 0;
  color: var(--text);
  text-align: left;
  background: none;
  border: none;
  cursor: pointer;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.domain-link:hover {
  color: var(--accent);
  text-decoration: underline;
}

.data-row.disabled .mono,
.data-row.disabled .domain-link {
  color: var(--text-subtle);
}

.cell-switch,
.cell-edit {
  display: flex;
  align-items: center;
  justify-content: center;
}

/* Signature: enable/disable switch */
.row-switch {
  position: relative;
  width: 34px;
  height: 18px;
  padding: 0;
  border: none;
  border-radius: 999px;
  background: rgb(var(--ink-rgb) / 0.22);
  cursor: pointer;
  flex-shrink: 0;
  transition: background var(--motion-fast);
}

.row-switch .knob {
  position: absolute;
  top: 2px;
  left: 2px;
  width: 14px;
  height: 14px;
  border-radius: 50%;
  background: #fff;
  box-shadow: 0 1px 2px rgb(var(--ink-rgb) / 0.3);
  transition: transform var(--motion-fast);
}

.row-switch.on {
  background: var(--accent);
}

.row-switch.on .knob {
  transform: translateX(16px);
}

.row-switch:disabled {
  opacity: 0.45;
  cursor: default;
}

.row-switch:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

.icon-action {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  border: none;
  border-radius: 6px;
  background: none;
  color: var(--text-subtle);
  cursor: pointer;
  transition: background var(--motion-fast), color var(--motion-fast);
}

.icon-action:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 1px;
}

.icon-action:hover {
  background: rgb(var(--ink-rgb) / 0.06);
  color: var(--text);
}

.readonly-mark {
  color: var(--text-subtle);
  opacity: 0.6;
}

/* States */
.hosts-state {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 10px;
  padding: 56px 16px;
  color: var(--text-subtle);
  font-size: 13px;
}

/* 无限滚动哨兵：仅用于观察，不占视觉空间 */
.load-sentinel {
  width: 100%;
  height: 1px;
}

/* Status line */
.hosts-statusbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 8px 14px;
  border-top: 1px solid var(--border);
  font-size: 12px;
  color: var(--text-subtle);
}

.hosts-statusbar .group-label {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-weight: 500;
  color: var(--text-muted);
}

@media (max-width: 600px) {
  .hostrow {
    grid-template-columns: minmax(0, 1fr) 46px 46px;
    gap: 6px;
  }

  .cell-ip {
    grid-column: 1 / -1;
  }
}
</style>
