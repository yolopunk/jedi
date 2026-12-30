<template>
  <!-- 远程订阅面板（Sources 稿：订阅列表 + 内容预览） -->
  <div class="sources-panel">
    <div class="panel-head">
      <div>
        <h2 class="panel-title">{{ t('desktop.hosts.sources.title') }}</h2>
        <small class="panel-subtitle">{{ t('desktop.hosts.sources.subtitle') }}</small>
      </div>
      <button type="button" class="outline-btn" @click="$emit('back')">
        <v-icon :icon="mdiArrowLeft" size="16" aria-hidden="true" />
        <span>{{ t('desktop.hosts.sources.back') }}</span>
      </button>
    </div>

    <div class="boxed">
      <div class="box-head">
        <h3 class="box-title">{{ t('desktop.hosts.sources.listTitle') }}</h3>
      </div>

      <div v-if="!sources.length" class="empty-sources">
        <p class="empty-text">{{ t('desktop.hosts.sources.emptyPreview') }}</p>
      </div>

      <div v-for="source in sources" :key="source.name" class="source-item">
        <div class="source-row">
          <span class="source-name">
            <v-icon :icon="mdiLinkVariant" size="14" aria-hidden="true" />
            {{ source.name }}
          </span>
          <small class="source-synced">
            {{
              source.lastSyncedAt
                ? t('desktop.hosts.sources.lastSyncedAt', { time: formatSyncTime(source.lastSyncedAt) })
                : t('desktop.hosts.sources.neverSynced')
            }}
          </small>
        </div>

        <!-- 编辑态：内联改地址（保存即按新地址同步，失败保留旧地址） -->
        <template v-if="editingName === source.name">
          <div class="url-edit-row">
            <input
              v-model="draftUrl"
              type="text"
              class="url-input mono-input"
              :placeholder="urlPlaceholder"
              :aria-label="t('desktop.hosts.sources.urlLabel')"
              spellcheck="false"
            />
            <button type="button" class="primary-btn" :disabled="urlDraftInvalid" @click="commitUrl(source.name)">
              {{ t('desktop.hosts.sources.saveUrl') }}
            </button>
            <button type="button" class="outline-btn" @click="cancelEditUrl">
              {{ t('common.cancel') }}
            </button>
          </div>
          <p v-if="urlError" class="item-error" role="alert">{{ urlError }}</p>
        </template>

        <!-- 展示态 -->
        <template v-else>
          <div class="url-view-row">
            <span class="url-text mono" :title="source.url">{{ source.url }}</span>
            <button
              type="button"
              class="icon-action"
              :aria-label="t('desktop.hosts.sources.editUrlAria')"
              :title="t('desktop.hosts.sources.editUrlAria')"
              @click="beginEditUrl(source)"
            >
              <v-icon :icon="mdiPencilOutline" size="16" aria-hidden="true" />
            </button>
            <button
              type="button"
              class="outline-btn small-btn"
              :disabled="syncing || syncingSource === source.name"
              @click="$emit('refresh', source.name)"
            >
              <v-icon
                :icon="mdiRefresh"
                size="14"
                aria-hidden="true"
                :class="{ spinning: syncing || syncingSource === source.name }"
              />
              <span>{{ t('desktop.hosts.sources.refresh') }}</span>
            </button>
          </div>
        </template>
      </div>

      <!-- 添加订阅 -->
      <div class="add-subscription">
        <b class="add-title">{{ t('desktop.hosts.sources.addTitle') }}</b>
        <div class="add-grid">
          <label class="stack-label">
            <span class="label-text">{{ t('desktop.hosts.sources.nameLabel') }}</span>
            <input
              v-model="draftName"
              type="text"
              class="url-input"
              :placeholder="t('desktop.hosts.groups.namePlaceholder')"
              :aria-label="t('desktop.hosts.sources.nameLabel')"
            />
          </label>
          <label class="stack-label">
            <span class="label-text">{{ t('desktop.hosts.sources.urlLabel') }}</span>
            <input
              v-model="addUrl"
              type="text"
              class="url-input mono-input"
              :placeholder="urlPlaceholder"
              :aria-label="t('desktop.hosts.sources.urlLabel')"
              spellcheck="false"
            />
          </label>
        </div>
        <div class="add-actions">
          <button type="button" class="primary-btn" @click="commitAdd">
            {{ t('desktop.hosts.sources.addSave') }}
          </button>
        </div>
        <p v-if="addError" class="item-error" role="alert">{{ addError }}</p>
      </div>
    </div>

    <div class="preview-section">
      <div class="preview-head">
        <h3 class="box-title">{{ t('desktop.hosts.sources.previewTitle') }}</h3>
        <small class="preview-meta">{{ previewGroup?.name }}</small>
      </div>
      <pre v-if="previewLines.length" class="preview-block mono">{{ previewLines.join('\n') }}</pre>
      <p v-else class="preview-empty muted-text">{{ t('desktop.hosts.sources.emptyPreview') }}</p>
      <small class="side-hint">{{ t('desktop.hosts.sources.autoSyncHint') }}</small>
    </div>
  </div>
</template>

<script setup lang="ts">
import { mdiArrowLeft, mdiLinkVariant, mdiPencilOutline, mdiRefresh } from '@mdi/js'
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import type { Group, HostsSource } from '@/types/hosts'

const { t, locale } = useI18n()

const props = withDefaults(
  defineProps<{
    sources: HostsSource[]
    groups: Group[]
    syncing?: boolean
    /** 正在手动刷新的分组名 */
    syncingSource?: string | null
    /** 外部指定的预览订阅（如从分组菜单跳转过来） */
    focusName?: string | null
  }>(),
  {
    syncing: false,
    syncingSource: null,
    focusName: null,
  }
)

const emit = defineEmits<{
  (e: 'back'): void
  (e: 'refresh', name: string): void
  (e: 'save-url', payload: { name: string; url: string }): void
  (e: 'add', payload: { name: string; url: string }): void
}>()

const editingName = ref<string | null>(null)
const draftUrl = ref('')
const urlError = ref('')

const draftName = ref('')
const addUrl = ref('')
const addError = ref('')

const previewName = ref('')

watch(
  () => props.focusName,
  name => {
    if (name) previewName.value = name
  },
  { immediate: true }
)

const urlPlaceholder = 'https://example.org/team/hosts.json'

const urlSchemeValid = (value: string): boolean => /^https?:\/\//i.test(value.trim())

const urlDraftInvalid = computed(() => !urlSchemeValid(draftUrl.value))

const LOCALE_TAGS: Record<string, string> = { zh: 'zh-CN', en: 'en-US' }

function formatSyncTime(seconds: number): string {
  const tag = LOCALE_TAGS[locale.value] ?? locale.value
  return new Date(seconds * 1000).toLocaleString(tag, {
    dateStyle: 'medium',
    timeStyle: 'short',
  })
}

function beginEditUrl(source: HostsSource) {
  editingName.value = source.name
  draftUrl.value = source.url
  urlError.value = ''
  previewName.value = source.name
}

function cancelEditUrl() {
  editingName.value = null
  draftUrl.value = ''
  urlError.value = ''
}

function commitUrl(name: string) {
  const url = draftUrl.value.trim()
  if (!urlSchemeValid(url)) {
    urlError.value = t('desktop.hosts.sources.errorUrlScheme')
    return
  }
  urlError.value = ''
  editingName.value = null
  previewName.value = name
  emit('save-url', { name, url })
}

function commitAdd() {
  const name = draftName.value.trim()
  const url = addUrl.value.trim()
  if (!name) {
    addError.value = t('desktop.hosts.sources.errorNameRequired')
    return
  }
  const nameTaken =
    props.groups.some(group => group.name === name) ||
    props.sources.some(source => source.name === name)
  if (nameTaken) {
    addError.value = t('desktop.hosts.sources.errorNameDuplicate')
    return
  }
  if (!url) {
    addError.value = t('desktop.hosts.sources.errorUrlRequired')
    return
  }
  if (!urlSchemeValid(url)) {
    addError.value = t('desktop.hosts.sources.errorUrlScheme')
    return
  }
  addError.value = ''
  draftName.value = ''
  addUrl.value = ''
  previewName.value = name
  emit('add', { name, url })
}

/** 预览优先显示最近操作的订阅，否则显示列表中的第一个 */
const previewGroup = computed<Group | null>(() => {
  const name = previewName.value || props.sources[0]?.name || ''
  return props.groups.find(group => group.name === name) ?? null
})

/** 与 Entry 稿一致：停用条目以 # 注释形式展示 */
const previewLines = computed<string[]>(() => {
  const group = previewGroup.value
  if (!group) return []
  return group.hosts.map(host => `${host.disabled ? '# ' : ''}${host.ip}  ${host.domain}`)
})
</script>

<style scoped>
.sources-panel {
  display: flex;
  flex-direction: column;
  gap: 16px;
  min-width: 0;
}

.panel-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}

.panel-title {
  margin: 0;
  font-size: 18px;
  font-weight: 600;
  color: var(--text);
  font-family: var(--jedi-font-ui);
}

.panel-subtitle {
  display: block;
  margin-top: 4px;
  font-size: 12px;
  color: var(--text-subtle);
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
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: 8px;
  cursor: pointer;
  transition: color var(--motion-fast), border-color var(--motion-fast);
}

.outline-btn:hover:not(:disabled) {
  color: var(--accent);
  border-color: rgb(var(--accent-rgb) / 0.5);
}

.outline-btn:disabled {
  opacity: 0.55;
  cursor: default;
}

.outline-btn:focus-visible,
.primary-btn:focus-visible,
.icon-action:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.6);
  outline-offset: 1px;
}

.small-btn {
  min-height: 28px;
  padding: 0 10px;
  font-size: 12px;
}

.boxed {
  display: flex;
  flex-direction: column;
  gap: 14px;
  padding: 18px;
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: 12px;
}

.box-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}

.box-title {
  margin: 0;
  font-size: 15px;
  font-weight: 600;
  color: var(--text);
  font-family: var(--jedi-font-ui);
}

.empty-sources {
  padding: 10px 0;
}

.empty-text {
  margin: 0;
  font-size: 13px;
  color: var(--text-subtle);
}

.source-item {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 12px;
  background: var(--bg-elevated);
  border-radius: 10px;
}

.source-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  flex-wrap: wrap;
}

.source-name {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 13px;
  font-weight: 600;
  color: var(--text);
  min-width: 0;
}

.source-synced {
  font-size: 11px;
  color: var(--text-subtle);
}

.url-view-row {
  display: flex;
  align-items: center;
  gap: 8px;
}

.url-text {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-size: 12px;
  color: var(--text-muted);
}

.mono-input {
  font-family: var(--jedi-font-mono);
}

.url-input {
  width: 100%;
  min-height: 32px;
  padding: 4px 10px;
  font-size: 13px;
  color: var(--text);
  background: var(--bg-input);
  border: 1px solid var(--border);
  border-radius: 8px;
  outline: none;
  transition: border-color var(--motion-fast), box-shadow var(--motion-fast);
}

.url-input:focus {
  border-color: var(--accent);
  box-shadow: 0 0 0 2px rgb(var(--accent-rgb) / 0.18);
}

.url-edit-row {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}

.url-edit-row .url-input {
  flex: 1;
  min-width: 220px;
}

.primary-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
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

.primary-btn:hover:not(:disabled) {
  background: var(--accent-hover);
}

.primary-btn:disabled {
  opacity: 0.45;
  cursor: default;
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

.icon-action:hover {
  background: rgb(var(--ink-rgb) / 0.06);
  color: var(--text);
}

.add-subscription {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 14px;
  border: 1px dashed var(--border);
  border-radius: 10px;
}

.add-title {
  font-size: 13px;
  font-weight: 600;
  color: var(--text);
}

.add-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(220px, 100%), 1fr));
  gap: 12px;
}

.stack-label {
  display: flex;
  flex-direction: column;
  gap: 7px;
}

.label-text {
  font-size: 12px;
  font-weight: 600;
  color: var(--text-subtle);
}

.add-actions {
  display: flex;
  justify-content: flex-end;
}

.item-error {
  margin: 0;
  font-size: 12px;
  color: var(--danger);
}

.preview-section {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.preview-head {
  display: flex;
  align-items: baseline;
  gap: 10px;
}

.preview-meta {
  font-size: 12px;
  color: var(--text-subtle);
}

.preview-block {
  margin: 0;
  padding: 14px;
  background: var(--bg-elevated);
  border-radius: 10px;
  font-size: 13px;
  line-height: 1.9;
  color: var(--text);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  max-height: 240px;
  overflow-y: auto;
}

.preview-empty {
  margin: 0;
  padding: 14px;
  background: var(--bg-elevated);
  border-radius: 10px;
  font-size: 13px;
}

.muted-text {
  color: var(--text-subtle);
}

.side-hint {
  font-size: 12px;
  color: var(--text-subtle);
  line-height: 1.6;
}

.spinning {
  animation: source-refresh-spin 1s linear infinite;
}

@keyframes source-refresh-spin {
  from {
    transform: rotate(0deg);
  }
  to {
    transform: rotate(360deg);
  }
}
</style>
