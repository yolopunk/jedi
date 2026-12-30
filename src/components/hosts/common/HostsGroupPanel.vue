<template>
  <!-- 配置分组侧栏（Hosts 稿左侧 quiet 面板） -->
  <aside class="group-panel quiet-panel">
    <div class="panel-head">
      <b class="panel-title">{{ t('desktop.hosts.groups.panelTitle') }}</b>
      <button type="button" class="tiny-btn" @click="adding = !adding">
        <v-icon :icon="mdiPlus" size="14" aria-hidden="true" />
        <span>{{ t('desktop.hosts.groups.create') }}</span>
      </button>
    </div>

    <div v-if="adding" class="add-area">
      <input
        v-model="draftName"
        type="text"
        class="group-input"
        :placeholder="t('desktop.hosts.groups.namePlaceholder')"
        :aria-label="t('desktop.hosts.groups.namePlaceholder')"
        @keyup.enter="confirmCreate"
      />
      <button type="button" class="primary-btn stretch-btn" @click="confirmCreate">
        <v-icon :icon="mdiCheck" size="14" aria-hidden="true" />
        <span>{{ t('desktop.hosts.groups.saveGroup') }}</span>
      </button>
      <button type="button" class="link-btn" @click="$emit('bulk-import')">
        {{ t('desktop.hosts.groups.bulkImport') }}
      </button>
      <p v-if="addError" class="panel-error" role="alert">{{ addError }}</p>
    </div>

    <nav class="group-nav" :aria-label="t('desktop.hosts.groups.panelTitle')">
      <button
        v-for="group in groups"
        :key="group.name"
        type="button"
        class="group-item"
        :class="{ selected: group.name === modelValue }"
        :aria-current="group.name === modelValue ? 'true' : undefined"
        @click="$emit('update:modelValue', group.name)"
      >
        <v-icon :icon="mdiFolderOutline" size="16" aria-hidden="true" />
        <span class="group-name">{{ group.name }}</span>
        <v-icon
          v-if="isRemote(group.name)"
          :icon="mdiLinkVariant"
          size="12"
          class="remote-badge"
          :aria-label="t('desktop.hosts.groups.remoteBadge')"
        />
        <span class="group-count">{{ group.hosts.length }}</span>
      </button>
    </nav>

    <!-- 选中分组的操作行：刷新 / 菜单（重命名、管理订阅、删除） -->
    <div v-if="selectedGroup" class="selected-actions">
      <button
        v-if="isRemote(selectedGroup.name)"
        type="button"
        class="action-btn"
        :disabled="syncing || refreshingName === selectedGroup.name"
        :aria-label="t('desktop.hosts.groups.refresh')"
        :title="t('desktop.hosts.groups.refresh')"
        @click="$emit('refresh-group', selectedGroup.name)"
      >
        <v-icon
          :icon="mdiRefresh"
          size="16"
          aria-hidden="true"
          :class="{ spinning: syncing || refreshingName === selectedGroup.name }"
        />
      </button>
      <v-menu location="bottom end" offset="6">
        <template v-slot:activator="{ props: activatorProps }">
          <button
            v-bind="activatorProps"
            type="button"
            class="action-btn"
            :aria-label="t('desktop.hosts.groups.more')"
            :title="t('desktop.hosts.groups.more')"
          >
            <v-icon :icon="mdiDotsVertical" size="16" aria-hidden="true" />
          </button>
        </template>
        <div class="console-menu group-menu">
          <button
            v-if="isRemote(selectedGroup.name)"
            type="button"
            class="menu-item"
            @click="$emit('manage-subscription', selectedGroup.name)"
          >
            <v-icon :icon="mdiLinkVariant" size="x-small" aria-hidden="true" />
            <span>{{ t('desktop.hosts.groups.manageSubscription') }}</span>
          </button>
          <button type="button" class="menu-item" @click="$emit('rename-group', selectedGroup.name)">
            <v-icon :icon="mdiPencil" size="x-small" aria-hidden="true" />
            <span>{{ t('hosts.dialog.renameGroupTitle') }}</span>
          </button>
          <div class="menu-divider"></div>
          <button
            type="button"
            class="menu-item danger"
            @click="$emit('delete-group', selectedGroup.name)"
          >
            <v-icon :icon="mdiDeleteOutline" size="x-small" aria-hidden="true" />
            <span>{{ t('hosts.groups.delete') }}</span>
          </button>
        </div>
      </v-menu>
    </div>

    <div class="keyline">
      <button type="button" class="group-item sources-link" @click="$emit('manage-sources')">
        <v-icon :icon="mdiCloudOutline" size="16" aria-hidden="true" />
        <span>{{ t('desktop.hosts.groups.manageSources') }}</span>
      </button>
    </div>
  </aside>
</template>

<script setup lang="ts">
import {
  mdiCheck,
  mdiCloudOutline,
  mdiDeleteOutline,
  mdiDotsVertical,
  mdiFolderOutline,
  mdiLinkVariant,
  mdiPencil,
  mdiPlus,
  mdiRefresh,
} from '@mdi/js'
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import type { Group } from '@/types/hosts'

const { t } = useI18n()

const props = withDefaults(
  defineProps<{
    modelValue: string
    groups: Group[]
    /** 远程订阅分组名（显示来源标记、刷新入口与只读语义） */
    remoteGroupNames?: string[]
    syncing?: boolean
    refreshingName?: string | null
  }>(),
  {
    remoteGroupNames: () => [],
    syncing: false,
    refreshingName: null,
  }
)

const emit = defineEmits<{
  (e: 'update:modelValue', value: string): void
  (e: 'create', name: string): void
  (e: 'bulk-import'): void
  (e: 'rename-group', name: string): void
  (e: 'delete-group', name: string): void
  (e: 'refresh-group', name: string): void
  (e: 'manage-subscription', name: string): void
  (e: 'manage-sources'): void
}>()

const adding = ref(false)
const draftName = ref('')
const addError = ref('')

const selectedGroup = computed(
  () => props.groups.find(group => group.name === props.modelValue) ?? null
)

function isRemote(name: string): boolean {
  return props.remoteGroupNames.includes(name)
}

function confirmCreate() {
  const name = draftName.value.trim()
  if (!name || props.groups.some(group => group.name === name)) {
    addError.value = t('desktop.hosts.groups.nameRequired')
    return
  }
  addError.value = ''
  emit('create', name)
  draftName.value = ''
  adding.value = false
}
</script>

<style scoped>
.quiet-panel {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 14px;
  background: var(--bg-elevated);
  border: 1px solid var(--border);
  border-radius: 12px;
}

.panel-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.panel-title {
  font-size: 14px;
  font-weight: 600;
  color: var(--text);
  font-family: var(--jedi-font-ui);
}

.tiny-btn {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  min-height: 26px;
  padding: 0 8px;
  font-size: 12px;
  font-family: var(--jedi-font-ui);
  color: var(--text-muted);
  background: transparent;
  border: 1px solid var(--border);
  border-radius: 7px;
  cursor: pointer;
  transition: color var(--motion-fast), border-color var(--motion-fast);
}

.tiny-btn:hover {
  color: var(--accent);
  border-color: rgb(var(--accent-rgb) / 0.5);
}

.tiny-btn:focus-visible,
.group-item:focus-visible,
.action-btn:focus-visible,
.primary-btn:focus-visible,
.link-btn:focus-visible,
.sources-link:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.6);
  outline-offset: 1px;
}

.add-area {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px;
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: 9px;
}

.group-input {
  width: 100%;
  min-height: 30px;
  padding: 4px 10px;
  font-size: 13px;
  color: var(--text);
  background: var(--bg-input);
  border: 1px solid var(--border);
  border-radius: 7px;
  outline: none;
  transition: border-color var(--motion-fast), box-shadow var(--motion-fast);
}

.group-input:focus {
  border-color: var(--accent);
  box-shadow: 0 0 0 2px rgb(var(--accent-rgb) / 0.18);
}

.primary-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  min-height: 30px;
  padding: 0 12px;
  font-size: 13px;
  font-weight: 600;
  font-family: var(--jedi-font-ui);
  color: var(--on-accent);
  background: var(--accent);
  border: none;
  border-radius: 7px;
  cursor: pointer;
  transition: background var(--motion-fast);
}

.primary-btn:hover {
  background: var(--accent-hover);
}

.stretch-btn {
  width: 100%;
}

.link-btn {
  align-self: flex-start;
  padding: 0;
  font-size: 12px;
  color: var(--text-muted);
  background: none;
  border: none;
  cursor: pointer;
  text-decoration: underline;
  text-underline-offset: 3px;
}

.link-btn:hover {
  color: var(--accent);
}

.panel-error {
  margin: 0;
  font-size: 12px;
  color: var(--danger);
}

.group-nav {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.group-item {
  display: flex;
  align-items: center;
  gap: 9px;
  width: 100%;
  min-height: 34px;
  padding: 4px 10px;
  font-size: 13px;
  font-family: var(--jedi-font-ui);
  color: var(--text-muted);
  text-align: left;
  background: transparent;
  border: none;
  border-radius: 8px;
  cursor: pointer;
  transition: background-color var(--motion-fast), color var(--motion-fast);
}

.group-item:hover {
  background: var(--bg-elevated-2);
  color: var(--text);
}

.group-item.selected {
  background: rgb(var(--accent-rgb) / 0.14);
  color: var(--accent);
  font-weight: 600;
}

.group-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.remote-badge {
  flex-shrink: 0;
  color: var(--text-subtle);
}

.group-count {
  flex-shrink: 0;
  font-size: 11px;
  color: var(--text-subtle);
  font-variant-numeric: tabular-nums;
}

.selected-actions {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 2px;
  min-height: 28px;
}

.action-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 26px;
  height: 26px;
  background: transparent;
  border: none;
  border-radius: 6px;
  color: var(--text-subtle);
  cursor: pointer;
  transition: background-color var(--motion-fast), color var(--motion-fast);
}

.action-btn:hover:not(:disabled) {
  background: var(--bg-elevated-2);
  color: var(--text);
}

.action-btn:disabled {
  opacity: 0.45;
  cursor: default;
}

.group-menu {
  min-width: 160px;
}

.group-menu .menu-item {
  width: 100%;
  background: transparent;
  border: 0;
  text-align: left;
}

.group-menu .menu-item.danger {
  color: rgb(var(--danger-rgb) / 0.85);
}

.group-menu .menu-item.danger:hover {
  background: rgb(var(--danger-rgb) / 0.1);
  color: var(--danger);
}

.spinning {
  animation: group-refresh-spin 1s linear infinite;
}

@keyframes group-refresh-spin {
  from {
    transform: rotate(0deg);
  }
  to {
    transform: rotate(360deg);
  }
}

.keyline {
  margin-top: auto;
  padding-top: 10px;
  border-top: 1px solid var(--border);
}

.sources-link {
  color: var(--text-muted);
}

.sources-link:hover {
  color: var(--accent);
}
</style>
