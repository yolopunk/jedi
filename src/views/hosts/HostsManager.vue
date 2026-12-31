<template>
  <div class="hosts-page scifi-page">
    <!-- 页头（Hosts 稿：标题 + 全局开关 + 检查冲突） -->
    <header class="hosts-head">
      <div class="head-titles">
        <h1 class="page-heading head-title">{{ t('desktop.hosts.title') }}</h1>
        <small class="head-subtitle">{{ t('desktop.hosts.subtitle') }}</small>
      </div>
      <div class="head-actions page-toolbar">
        <span class="global-switch">
          <span class="switch-label">{{ t('desktop.hosts.globalSwitch.label') }}</span>
          <button
            type="button"
            role="switch"
            class="switch-pill"
            :class="{ on: hostsResolveSwitch }"
            :aria-checked="hostsResolveSwitch"
            :aria-label="t('desktop.hosts.globalSwitch.label')"
            :title="hostsResolveSwitch ? t('desktop.hosts.globalSwitch.onHint') : t('desktop.hosts.globalSwitch.offHint')"
            @click="toggleGlobalSwitch"
          >
            <span class="knob"></span>
          </button>
          <span class="switch-state" :class="{ on: hostsResolveSwitch }">
            {{ hostsResolveSwitch ? t('desktop.hosts.globalSwitch.on') : t('desktop.hosts.globalSwitch.off') }}
          </span>
        </span>
        <button type="button" class="outline-btn" @click="openConflicts">
          <v-icon :icon="mdiShieldCheckOutline" size="16" aria-hidden="true" />
          <span>{{ t('desktop.hosts.checkConflicts') }}</span>
        </button>
      </div>
    </header>

    <div class="studio-body">
      <!-- 列表模式：分组侧栏 + 映射表 / 行内编辑器 -->
      <template v-if="activePanel === 'list'">
        <div class="stripe">
          <hosts-group-panel
            v-model="selectedGroup"
            :groups="groups"
            :remote-group-names="remoteGroupNames"
            :syncing="syncing"
            :refreshing-name="syncingSource"
            @create="onCreateGroup"
            @bulk-import="dialogs.addGroup = true"
            @rename-group="openRenameGroupDialog"
            @delete-group="openDeleteGroupDialog"
            @refresh-group="handleRefreshGroup"
            @manage-subscription="openSources"
            @manage-sources="openSources"
            class="side-panel"
          />

          <div class="wide-stack">
            <!-- 行内映射编辑器（Entry 稿）：始终绑定打开时的分组，切分组即收起 -->
            <host-entry-editor
              v-if="entryEditor && editorGroup"
              :group="editorGroup"
              :host="entryEditor.mode === 'edit' ? entryEditor.host : null"
              @cancel="closeEntryEditor"
              @save="onEntrySave"
              @remove="onEntryRemove"
            />

            <template v-else-if="currentGroup">
              <div class="group-head">
                <h2 class="group-title">{{ currentGroup.name }}</h2>
                <!-- 新增入口只保留这一个；远程订阅分组只读，不提供新增 -->
                <button v-if="!isCurrentRemote" type="button" class="primary-btn" @click="openEntryCreate">
                  <v-icon :icon="mdiPlus" size="14" aria-hidden="true" />
                  <span>{{ t('desktop.hosts.entries.add') }}</span>
                </button>
              </div>

              <hosts-table
                :current-group="currentGroup"
                v-model:search="search"
                :loading="loading"
                :locked="!hostsResolveSwitch"
                :remote-readonly="isCurrentRemote"
                :conflicted-domains="conflictedDomains"
                @update-status="onToggleStatus"
                @edit-host="onEditHost"
                @open-domain="handleOpenDomain"
                class="hosts-table-panel"
              />

              <small class="page-hint">
                {{ hostsResolveSwitch ? t('desktop.hosts.globalSwitch.onHint') : t('desktop.hosts.globalSwitch.offHint') }}
              </small>
            </template>

            <!-- 空状态 -->
            <div v-else class="empty-state">
              <v-icon :icon="mdiDomain" size="40" aria-hidden="true" class="empty-icon" />
              <b class="empty-title">{{ t('desktop.hosts.empty.title') }}</b>
              <p class="empty-description">{{ t('desktop.hosts.empty.description') }}</p>
              <div class="empty-actions">
                <button type="button" class="primary-btn" @click="dialogs.addGroup = true">
                  {{ t('desktop.hosts.empty.addGroup') }}
                </button>
                <button type="button" class="outline-btn" @click="initializeDefaultConfig">
                  {{ t('desktop.hosts.empty.useDefault') }}
                </button>
              </div>
            </div>
          </div>
        </div>
      </template>

      <!-- 远程订阅面板（Sources 稿） -->
      <hosts-sources-panel
        v-else-if="activePanel === 'sources'"
        :sources="remoteSources"
        :groups="groups"
        :syncing="syncing"
        :syncing-source="syncingSource"
        :focus-name="sourcesFocus"
        @back="activePanel = 'list'"
        @refresh="handleRefreshGroup"
        @save-url="handleSaveSource"
        @add="onAddSubscription"
      />

      <!-- 冲突检查上下文面板（HostAI 稿） -->
      <hosts-conflict-panel
        v-else-if="activePanel === 'conflict'"
        :conflicts="hostConflicts"
        :active-index="conflictIndex"
        :scan="conflictScan"
        :proposal-visible="conflictProposalVisible"
        :resolving="conflictResolving"
        @close="closeConflicts"
        @navigate="goToConflict"
        @propose="showConflictProposal"
        @cancel-proposal="cancelConflictProposal"
        @confirm="onConfirmResolve"
      />
    </div>

    <!-- 分组重命名 -->
    <v-dialog v-model="dialogs.renameGroup" max-width="400">
      <v-card class="scifi-card">
        <v-card-title class="console-title-bar">
          <span class="dialog-title">{{ $t('hosts.dialog.renameGroupTitle') }}</span>
        </v-card-title>
        <v-card-text class="console-card-text">
          <div class="input-wrapper">
            <input
              v-model="renameGroupName"
              type="text"
              class="console-input"
              :placeholder="$t('hosts.dialog.groupNameLabel')"
              :aria-label="$t('hosts.dialog.groupNameLabel')"
            />
          </div>
        </v-card-text>
        <v-card-actions class="console-card-actions">
          <v-spacer />
          <button type="button" class="console-btn" @click="dialogs.renameGroup = false">
            <span class="btn-text">{{ t('common.cancel') }}</span>
          </button>
          <button type="button" class="console-btn primary" @click="handleConfirmRenameGroup">
            <span class="btn-text">{{ t('common.save') }}</span>
          </button>
        </v-card-actions>
      </v-card>
    </v-dialog>

    <!-- 分组删除确认 -->
    <v-dialog v-model="dialogs.deleteGroup" max-width="420">
      <v-card class="scifi-card">
        <v-card-title class="console-title-bar">
          <span class="dialog-title">{{ $t('hosts.dialog.deleteGroupTitle') }}</span>
        </v-card-title>
        <v-card-text class="console-card-text">
          <p class="delete-group-text">
            {{
              $t('hosts.dialog.deleteGroupConfirm', {
                name: groupToDelete,
                count: groupToDeleteCount,
              })
            }}
          </p>
          <p v-if="groupToDeleteIsRemote" class="delete-group-hint">
            {{ $t('hosts.dialog.deleteGroupRemoteHint') }}
          </p>
        </v-card-text>
        <v-card-actions class="console-card-actions">
          <v-spacer />
          <button type="button" class="console-btn" @click="dialogs.deleteGroup = false">
            <span class="btn-text">{{ t('common.cancel') }}</span>
          </button>
          <button type="button" class="console-btn danger" @click="handleConfirmDeleteGroup">
            <span class="btn-text">{{ t('hosts.dialog.deleteGroupBtn') }}</span>
          </button>
        </v-card-actions>
      </v-card>
    </v-dialog>

    <!-- 批量粘贴导入 / 远程分组（保留原有能力入口） -->
    <add-group-dialog
      v-model="dialogs.addGroup"
      @add="addGroup"
      @error="showNotification($event, 'error')"
    />

    <AppNotification />
  </div>
</template>

<script setup lang="ts">
import { mdiDomain, mdiPlus, mdiShieldCheckOutline } from '@mdi/js'
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { updateHostsWithGroups } from '@/api/hosts'
import AppNotification from '@/components/common/AppNotification.vue'
import HostEntryEditor from '@/components/hosts/common/HostEntryEditor.vue'
import HostsConflictPanel from '@/components/hosts/common/HostsConflictPanel.vue'
import HostsGroupPanel from '@/components/hosts/common/HostsGroupPanel.vue'
import HostsSourcesPanel from '@/components/hosts/common/HostsSourcesPanel.vue'
import AddGroupDialog from '@/components/hosts/dialogs/AddGroupDialog.vue'
import HostsTable from '@/components/hosts/tables/HostsTable.vue'
import { useAppNotification } from '@/composables/useAppNotification'
import { hasEnabledEntries, useHostsConflict } from '@/composables/useHostsConflict'
import { useHostsData } from '@/composables/useHostsData'
import type { HostEntry } from '@/types/hosts'

const { t } = useI18n()

type ActivePanel = 'list' | 'sources' | 'conflict'
/** 编辑器记住打开时的分组：保存与移除只作用于这个分组，不随当前选中分组漂移。 */
type EntryEditorState =
  | { mode: 'create'; groupName: string }
  | { mode: 'edit'; groupName: string; host: HostEntry }

const activePanel = ref<ActivePanel>('list')
const entryEditor = ref<EntryEditorState | null>(null)
const sourcesFocus = ref<string | null>(null)
const search = ref('')

const dialogs = ref({
  addGroup: false,
  renameGroup: false,
  deleteGroup: false,
})

const groupToDelete = ref('')
const groupToDeleteCount = ref(0)
const groupToDeleteIsRemote = ref(false)
const renameGroupOriginalName = ref('')
const renameGroupName = ref('')

const { notify } = useAppNotification()

function showNotification(text: string, color: 'success' | 'error' | 'info' | 'warning') {
  notify(text, color)
}

const {
  groups,
  selectedGroup,
  hostsResolveSwitch,
  loading,
  currentGroup,
  remoteSources,
  syncing,
  syncingSource,
  isRemoteGroup,
  loadSystemHosts,
  handleHostsSwitch,
  initializeDefaultConfig,
  addGroup,
  addHost,
  editHost,
  updateHostStatus,
  setSubscriptionOverride,
  confirmDeleteHost,
  deleteGroup,
  renameGroup,
  refreshSource,
} = useHostsData(showNotification)

// 远程订阅分组名（来源标记 / 只读语义 / 冲突分析入参）
const remoteGroupNames = computed(() => remoteSources.value.map(source => source.name))

const isCurrentRemote = computed(() =>
  remoteGroupNames.value.includes(currentGroup.value?.name ?? '')
)

// ===== 冲突检查 =====

const conflictCtl = useHostsConflict({
  groups,
  remoteGroupNames,
  persist: async next => {
    await updateHostsWithGroups(next)
  },
})

const {
  activeIndex: conflictIndex,
  proposalVisible: conflictProposalVisible,
  resolving: conflictResolving,
  conflicts: hostConflicts,
  scanSummary: conflictScan,
  openPanel: openConflictPanel,
  closePanel: closeConflictPanel,
  goToConflict,
  showProposal: showConflictProposal,
  cancelProposal: cancelConflictProposal,
  applyResolution,
} = conflictCtl

const conflictedDomains = computed(() =>
  hostConflicts.value.map(conflict => conflict.domain.trim().toLowerCase())
)

function openConflicts() {
  openConflictPanel()
  activePanel.value = 'conflict'
}

function closeConflicts() {
  closeConflictPanel()
  activePanel.value = 'list'
}

async function onConfirmResolve() {
  const result = await applyResolution()
  if (result.ok) {
    // 目标停用后重算全局开关：可能刚好停掉了最后一条启用条目
    hostsResolveSwitch.value = hasEnabledEntries(groups.value)
    showNotification(t('desktop.hosts.conflict.resolved'), 'success')
    return
  }
  if (result.reason === 'target-missing') {
    showNotification(t('desktop.hosts.conflict.targetMissing'), 'error')
    return
  }
  if (result.reason === 'busy') {
    showNotification(t('desktop.hosts.conflict.busy'), 'info')
    return
  }
  const message = result.error instanceof Error ? result.error.message : String(result.error ?? '')
  showNotification(t('desktop.hosts.conflict.failed', { message }), 'error')
}

// ===== 分组 =====

async function onCreateGroup(name: string) {
  await addGroup({ name, isRemote: false })
}

function openRenameGroupDialog(name: string) {
  renameGroupOriginalName.value = name
  renameGroupName.value = name
  dialogs.value.renameGroup = true
}

async function handleConfirmRenameGroup() {
  const trimmed = renameGroupName.value.trim()
  if (!trimmed) {
    showNotification(t('desktop.hosts.groups.nameRequired'), 'error')
    return
  }
  await renameGroup(renameGroupOriginalName.value, trimmed)
  dialogs.value.renameGroup = false
}

function openDeleteGroupDialog(name: string) {
  const group = groups.value.find(item => item.name === name)
  if (!group) return
  groupToDelete.value = name
  groupToDeleteCount.value = group.hosts.length
  groupToDeleteIsRemote.value = remoteGroupNames.value.includes(name)
  dialogs.value.deleteGroup = true
}

async function handleConfirmDeleteGroup() {
  const name = groupToDelete.value
  if (!name) return
  dialogs.value.deleteGroup = false
  await deleteGroup(name)
}

async function handleRefreshGroup(name: string) {
  const source = remoteSources.value.find(item => item.name === name)
  if (!source) return
  await refreshSource(source)
}

// 与原悬浮开关等价：先乐观翻转状态，再调用统一切换逻辑（失败时由 useHostsData 回滚）
function toggleGlobalSwitch() {
  const next = !hostsResolveSwitch.value
  hostsResolveSwitch.value = next
  handleHostsSwitch(next)
}

// ===== 远程订阅面板 =====

function openSources(name?: string) {
  sourcesFocus.value = name ?? null
  activePanel.value = 'sources'
}

async function handleSaveSource(payload: { name: string; url: string }) {
  const source = remoteSources.value.find(item => item.name === payload.name)
  if (!source) return
  // 换 URL 后立即按新地址同步一次：只有同步成功才会持久化新地址，失败保留旧地址
  await refreshSource({ ...source, url: payload.url })
}

async function onAddSubscription(payload: { name: string; url: string }) {
  await addGroup({ name: payload.name, isRemote: true, url: payload.url })
  sourcesFocus.value = payload.name
  // addGroup 只保存订阅；立即按新地址拉一次内容，失败时订阅保留（与原有语义一致）
  const source = remoteSources.value.find(item => item.name === payload.name)
  if (source) await refreshSource(source)
}

// ===== 行内映射编辑器 =====

const entrySaving = ref(false)

/** 编辑器绑定的分组对象（打开时的那个）；分组被删除时编辑器随之失效 */
const editorGroup = computed(
  () => groups.value.find(group => group.name === entryEditor.value?.groupName) ?? null
)

function openEntryCreate() {
  const group = currentGroup.value
  if (!group) return
  if (isRemoteGroup(group.name)) {
    showNotification(t('desktop.hosts.entries.remoteReadonly'), 'info')
    return
  }
  entryEditor.value = { mode: 'create', groupName: group.name }
}

function onEditHost(host: HostEntry) {
  const group = currentGroup.value
  if (!group) return
  if (isRemoteGroup(group.name)) {
    showNotification(t('desktop.hosts.entries.remoteReadonly'), 'info')
    return
  }
  entryEditor.value = { mode: 'edit', groupName: group.name, host }
}

function closeEntryEditor() {
  entryEditor.value = null
}

// 切换分组就收起未保存的编辑器：编辑永远不会被提交到另一个分组
watch(selectedGroup, (name, previous) => {
  if (previous && name !== previous) entryEditor.value = null
})

async function onEntrySave(payload: {
  originalHost: HostEntry | null
  ip: string
  domain: string
  enabled: boolean
}) {
  const editor = entryEditor.value
  // 保存进行中忽略再次点击（双击），不排第二次写入
  if (!editor || entrySaving.value) return
  entrySaving.value = true
  try {
    // IP、域名与启用状态一次写入：禁用的映射不会先写成启用再改禁用
    const result =
      editor.mode === 'create'
        ? await addHost({
            groupName: editor.groupName,
            ip: payload.ip,
            domain: payload.domain,
            enabled: payload.enabled,
          })
        : await editHost({
            groupName: editor.groupName,
            originalHost: editor.host,
            ip: payload.ip,
            domain: payload.domain,
            enabled: payload.enabled,
          })
    // 失败或被拒绝（域名重复、远程只读）时数据未变：编辑器保持打开供修正
    if (!result.ok) return
    // 期间用户可能已取消或切分组：只收起这一次的编辑器
    if (entryEditor.value === editor) entryEditor.value = null
  } finally {
    entrySaving.value = false
  }
}

async function onEntryRemove(host: HostEntry) {
  const editor = entryEditor.value
  if (!editor || entrySaving.value) return
  entrySaving.value = true
  try {
    const result = await confirmDeleteHost(host, editor.groupName)
    // 删除失败时条目已回滚到原位，编辑器保留
    if (!result.ok) return
    if (entryEditor.value === editor) entryEditor.value = null
  } finally {
    entrySaving.value = false
  }
}

/** 行内开关：显式带上当前分组；订阅只调整本地启用状态 */
function onToggleStatus(host: HostEntry, enabled: boolean) {
  const name = currentGroup.value?.name
  if (!name) return
  if (isCurrentRemote.value) {
    void setSubscriptionOverride(name, host.domain, host.ip, enabled)
    return
  }
  void updateHostStatus(host, enabled, name)
}

function handleOpenDomain(_domain: string, message: string) {
  showNotification(message, 'info')
}

onMounted(loadSystemHosts)
</script>

<style scoped>
.hosts-page {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  overflow: hidden;
  position: relative;
  /* 两栏 / 单栏由本页自身宽度决定（而不是窗口宽度）：侧栏展开、窗口 980 宽时同样适用 */
  container-type: inline-size;
}

/* 页头 */
.hosts-head {
  position: relative;
  z-index: 2;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
  flex-shrink: 0;
  min-height: 60px;
  padding: 12px var(--page-gutter);
  background: var(--bg);
  border-bottom: 1px solid var(--border);
}

.head-titles {
  min-width: 0;
}

.head-title {
  margin: 0;
  font-size: 20px;
  font-weight: 600;
  letter-spacing: -0.4px;
  color: var(--text);
  font-family: var(--jedi-font-ui);
}

.head-subtitle {
  display: block;
  margin-top: 2px;
  font-size: 12px;
  color: var(--text-subtle);
}

.head-actions {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
}

.global-switch {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  font-size: 13px;
  color: var(--text-muted);
}

.switch-label {
  font-family: var(--jedi-font-ui);
}

.switch-pill {
  position: relative;
  width: 36px;
  height: 20px;
  padding: 0;
  border: none;
  border-radius: 999px;
  background: rgb(var(--ink-rgb) / 0.22);
  cursor: pointer;
  flex-shrink: 0;
  transition: background var(--motion-fast);
}

.switch-pill .knob {
  position: absolute;
  top: 2px;
  left: 2px;
  width: 16px;
  height: 16px;
  border-radius: 50%;
  background: #fff;
  box-shadow: 0 1px 2px rgb(var(--ink-rgb) / 0.3);
  transition: transform var(--motion-fast);
}

.switch-pill.on {
  background: var(--accent);
}

.switch-pill.on .knob {
  transform: translateX(16px);
}

.switch-pill:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

.switch-state {
  font-size: 12px;
  color: var(--text-subtle);
  min-width: 3em;
}

.switch-state.on {
  color: var(--success);
}

.outline-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  min-height: 32px;
  padding: 0 12px;
  font-size: 13px;
  font-family: var(--jedi-font-ui);
  color: var(--text-muted);
  background: transparent;
  border: 1px solid var(--border);
  border-radius: 8px;
  cursor: pointer;
  transition: color var(--motion-fast), border-color var(--motion-fast);
}

.outline-btn:hover {
  color: var(--accent);
  border-color: rgb(var(--accent-rgb) / 0.5);
}

.outline-btn:focus-visible,
.primary-btn:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.6);
  outline-offset: 1px;
}

/* 主体（设计稿 .studio/.stripe 布局） */
.studio-body {
  position: relative;
  z-index: 1;
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 16px 20px 20px;
}

/* 两栏：不换行，右栏吃掉剩余宽度。旧实现靠 wrap 兜底，窄一点就把侧栏挤到下一行，
   而 sticky 侧栏又会浮在表格上把它盖住。 */
.stripe {
  display: flex;
  align-items: flex-start;
  gap: 20px;
}

.side-panel {
  flex: 0 1 clamp(180px, 17vw, 224px);
  min-width: 170px;
  position: sticky;
  top: 0;
}

.wide-stack {
  flex: 1 1 0;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.group-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}

.group-title {
  margin: 0;
  font-size: 16px;
  font-weight: 600;
  color: var(--text);
  font-family: var(--jedi-font-ui);
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.primary-btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-height: 32px;
  padding: 0 14px;
  font-size: 13px;
  font-weight: 600;
  font-family: var(--jedi-font-ui);
  color: var(--on-accent);
  background: var(--accent);
  border: none;
  border-radius: 8px;
  cursor: pointer;
  transition: background var(--motion-fast);
}

.primary-btn:hover {
  background: var(--accent-hover);
}

.hosts-table-panel {
  min-height: 0;
}

.page-hint {
  font-size: 12px;
  color: var(--text-subtle);
  line-height: 1.6;
}

/* 空状态 */
.empty-state {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 10px;
  padding: 64px 16px;
  text-align: center;
}

.empty-icon {
  color: var(--text-subtle);
  opacity: 0.6;
}

.empty-title {
  font-size: 16px;
  font-weight: 600;
  color: var(--text);
  font-family: var(--jedi-font-ui);
}

.empty-description {
  margin: 0;
  max-width: 420px;
  font-size: 13px;
  color: var(--text-muted);
}

.empty-actions {
  display: flex;
  align-items: center;
  gap: 10px;
  padding-top: 6px;
  flex-wrap: wrap;
  justify-content: center;
}

/* 对话框（沿用全局 console 风格） */
.console-title-bar {
  background: var(--bg);
  border-bottom: 1px solid var(--border);
  padding: 14px 16px;
}

.dialog-title {
  font-size: 15px;
  font-weight: 600;
  color: var(--text);
  font-family: var(--jedi-font-ui);
}

.console-card-text {
  background: var(--bg-terminal);
  padding: 20px 16px;
}

.console-card-actions {
  background: var(--bg-terminal);
  border-top: 1px solid rgb(var(--accent-rgb) / 0.15);
  padding: 12px 16px;
}

.delete-group-text {
  margin: 0;
  font-size: 13px;
  line-height: 1.6;
  color: rgb(var(--text-rgb) / 0.85);
}

.delete-group-hint {
  margin: 10px 0 0;
  font-size: 11px;
  line-height: 1.5;
  color: rgb(var(--danger-rgb) / 0.75);
}

/* 页面自身放不下两栏（约 680px 以下）时改上下排列：侧栏回到文档流，不再 sticky 悬浮 */
@container (max-width: 680px) {
  .stripe {
    flex-direction: column;
  }

  .side-panel {
    position: static;
    flex: none;
    width: 100%;
    min-width: 0;
  }
}

@media (max-width: 720px) {
  .hosts-head {
    padding: 10px 14px;
  }

  .studio-body {
    padding: 12px 12px 16px;
  }
}
</style>
