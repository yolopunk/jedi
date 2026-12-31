<template>
  <div class="pane-body">
    <header class="pane-title">
      <h1>{{ t('desktop.settings.sections.privacy') }}</h1>
      <small>{{ t('desktop.settings.privacy.subtitle') }}</small>
    </header>

    <div class="tabs" role="tablist" @keydown="navigateTabs" :aria-label="t('desktop.settings.sections.privacy')">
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

    <!-- 访问权限 -->
    <div v-if="activeTab === 'permissions'" class="stack">
      <div class="tintbox">
        <v-icon :icon="mdiShieldCheckOutline" size="26" />
        <span class="grow">
          <b>{{ t('desktop.settings.privacy.policyTitle') }}</b>
          <small>{{ t('desktop.settings.privacy.policyHint') }}</small>
        </span>
      </div>

      <h2>{{ t('desktop.settings.privacy.scopeTitle') }}</h2>
      <template v-for="group in toolGroups" :key="group.risk">
        <div class="group-label">{{ group.title }}</div>
        <div class="items">
          <div v-for="tool in group.tools" :key="tool.id" class="item">
            <span class="grow">
              <b>{{ toolLabel(tool) }}</b>
              <small>{{ toolHint(tool) }}</small>
            </span>
            <select
              :disabled="!tools.loaded"
              class="sel"
              :value="toolPermission(tool)"
              :aria-label="toolLabel(tool)"
              @change="onPermissionChange(tool, ($event.target as HTMLSelectElement).value)"
            >
              <template v-if="isWriteLike(tool)">
                <option value="ask">{{ t('desktop.settings.privacy.permAsk') }}</option>
                <option value="always">{{ t('desktop.settings.privacy.permAlways') }}</option>
                <option value="deny">{{ t('desktop.settings.privacy.permDeny') }}</option>
              </template>
              <template v-else>
                <option value="allow">{{ t('desktop.settings.privacy.permAllow') }}</option>
                <option value="deny">{{ t('desktop.settings.privacy.permDeny') }}</option>
              </template>
            </select>
          </div>
        </div>
      </template>

      <div class="between">
        <h2>{{ t('desktop.settings.privacy.approvalsTitle') }}</h2>
        <button type="button" class="btn outline small" @click="openTaskCenter('', undefined)">
          <v-icon :icon="mdiInboxOutline" size="16" />
          {{ t('desktop.settings.privacy.openTaskCenter') }}
        </button>
      </div>
      <small class="hint">{{ t('desktop.settings.privacy.approvalsHint') }}</small>
      <div v-if="agents.approvals.length" class="items">
        <div v-for="approval in agents.approvals" :key="approval.id" class="item">
          <span class="tile warn-tile">
            <v-icon :icon="mdiKeyOutline" size="20" />
          </span>
          <span class="grow">
            <b>{{ approval.toolName }}</b>
            <small>{{ approval.memberName }}<template v-if="groupName(approval.groupId)"> · {{ groupName(approval.groupId) }}</template></small>
          </span>
          <button
            type="button"
            class="btn outline small"
            @click="openTaskCenter('', undefined, approval.runId)"
          >
            {{ t('desktop.settings.privacy.openTaskCenter') }}
          </button>
        </div>
      </div>
      <p v-else class="empty">{{ t('desktop.settings.privacy.approvalsEmpty') }}</p>
    </div>

    <!-- 个人记忆 -->
    <div v-else class="stack">
      <div class="item memory-switch-item">
        <span class="grow">
          <b>{{ t('desktop.settings.privacy.memoryEnable') }}</b>
          <small>{{ t('desktop.settings.privacy.memoryEnableHint') }}</small>
        </span>
        <button
          type="button"
          class="switch-btn"
          :class="{ on: prefs.enabled }"
          role="switch"
          :disabled="!prefs.loaded"
          :aria-checked="prefs.enabled"
          :aria-label="t('desktop.settings.privacy.memoryEnable')"
          @click="prefs.enabled = !prefs.enabled"
        ></button>
      </div>

      <div class="box stack">
        <div class="between">
          <b>{{ t('desktop.settings.privacy.memoryTitle') }}</b>
          <small>
            {{
              prefs.enabled
                ? t('desktop.settings.privacy.memoryStatusOn')
                : t('desktop.settings.privacy.memoryStatusOff')
            }}
          </small>
        </div>
        <label class="field">
          <span>{{ t('desktop.settings.privacy.memoryMemoLabel') }}</span>
          <textarea
            :disabled="!prefs.loaded"
            v-model="draft"
            class="ta"
            rows="3"
            :placeholder="t('desktop.settings.privacy.memoryMemoPlaceholder')"
            :aria-label="t('desktop.settings.privacy.memoryMemoLabel')"
          ></textarea>
        </label>
        <div class="between">
          <small v-if="isDirty" class="hint">{{ t('desktop.settings.privacy.memoryDirty') }}</small>
          <small v-else-if="savedFlash" class="notice ok">{{ t('desktop.settings.privacy.memorySaved') }}</small>
          <span v-else class="grow"></span>
        </div>
        <div class="between">
          <button type="button" class="btn outline" :disabled="!prefs.loaded" @click="deleteMemo">
            {{ t('desktop.settings.privacy.memoryDelete') }}
          </button>
          <button type="button" class="btn primary" :disabled="!prefs.loaded" @click="saveMemo">
            {{ t('desktop.settings.privacy.memorySave') }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { mdiInboxOutline, mdiKeyOutline, mdiShieldCheckOutline } from '@mdi/js'
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { openTaskCenter } from '@/agent/taskInbox'
import type { Tool, ToolRisk } from '@/agent/tools/types'
import { navigateTabs } from '@/components/common/tabNavigation'
import { useAgentsStore } from '@/stores/agents'
import { useAssistantPrefsStore } from '@/stores/assistantPrefs'
import { useToolsStore } from '@/stores/tools'

const { t } = useI18n()
const tools = useToolsStore()
const agents = useAgentsStore()
const prefs = useAssistantPrefsStore()

const tabs = computed(() => [
  { value: 'permissions', label: t('desktop.settings.privacy.tabs.permissions') },
  { value: 'memory', label: t('desktop.settings.privacy.tabs.memory') },
])
const activeTab = ref('permissions')

// ---- 操作范围：真实工具开关 + 始终允许白名单 ----
type PermissionGroup = {
  risk: ToolRisk
  title: string
  tools: Tool[]
}

const BUILTIN_LABEL_KEYS: Record<string, { label: string; hint: string }> = {
  filesystem: { label: 'toolFilesystem', hint: 'toolFilesystemHint' },
  terminal: { label: 'toolTerminal', hint: 'toolTerminalHint' },
  web_search: { label: 'toolWebSearch', hint: 'toolWebSearchHint' },
  web_fetch: { label: 'toolWebFetch', hint: 'toolWebFetchHint' },
  browser: { label: 'toolBrowser', hint: 'toolBrowserHint' },
  memory: { label: 'toolMemory', hint: 'toolMemoryHint' },
  hosts: { label: 'toolHosts', hint: 'toolHostsHint' },
  podcast: { label: 'toolPodcast', hint: 'toolPodcastHint' },
  wallpaper: { label: 'toolWallpaper', hint: 'toolWallpaperHint' },
}

function isWriteLike(tool: Tool): boolean {
  return tool.risk === 'write' || tool.risk === 'system'
}

function toolLabel(tool: Tool): string {
  const keys = BUILTIN_LABEL_KEYS[tool.id]
  if (keys) return t(`desktop.settings.privacy.${keys.label}`)
  return tool.name || tool.id
}

function toolHint(tool: Tool): string {
  const keys = BUILTIN_LABEL_KEYS[tool.id]
  if (keys) return t(`desktop.settings.privacy.${keys.hint}`)
  return tool.description
}

const toolGroups = computed<PermissionGroup[]>(() => {
  const all = [...tools.allTools]
  const byRisk = (risk: ToolRisk) =>
    all
      .filter(tool => (tool.risk ?? 'read') === risk)
      .sort((a, b) => toolLabel(a).localeCompare(toolLabel(b)))
  const groups: Array<{ risk: ToolRisk; titleKey: string }> = [
    { risk: 'read', titleKey: 'riskRead' },
    { risk: 'write', titleKey: 'riskWrite' },
    { risk: 'system', titleKey: 'riskSystem' },
  ]
  return groups
    .map(group => ({
      risk: group.risk,
      title: t(`desktop.settings.privacy.${group.titleKey}`),
      tools: byRisk(group.risk),
    }))
    .filter(group => group.tools.length > 0)
})

/** deny / ask / always / allow 的当前值 */
function toolPermission(tool: Tool): string {
  if (!tools.isToolEnabled(tool.id)) return 'deny'
  if (isWriteLike(tool)) {
    return tools.isAlwaysAllowed(tool.id) ? 'always' : 'ask'
  }
  return 'allow'
}

function onPermissionChange(tool: Tool, value: string) {
  if (value === 'deny') {
    tools.toggleTool(tool.id, false)
    return
  }
  tools.toggleTool(tool.id, true)
  if (isWriteLike(tool)) {
    tools.setAlwaysAllowed(tool.id, value === 'always')
  }
}

// ---- 待确认授权（agents store 的真实审批请求） ----
function groupName(groupId: string): string {
  return agents.groups.find(group => group.id === groupId)?.name ?? ''
}

// ---- 个人记忆（memo 缓冲编辑，保存/删除才落盘） ----
const draft = ref('')
const savedFlash = ref(false)
let flashTimer: ReturnType<typeof setTimeout> | null = null

const isDirty = computed(() => draft.value !== prefs.memo)

function saveMemo() {
  prefs.saveMemo(draft.value)
  savedFlash.value = true
  if (flashTimer) clearTimeout(flashTimer)
  flashTimer = setTimeout(() => {
    savedFlash.value = false
    flashTimer = null
  }, 2000)
}

function deleteMemo() {
  prefs.clearMemo()
  draft.value = ''
  savedFlash.value = false
}

onMounted(async () => {
  void tools.loadToolsConfig()
  // 工具开关配置由 skills 的启动链路加载；进入设置页时幂等补一次
  await prefs.init()
  draft.value = prefs.memo
  void agents.init().catch(() => undefined)
})

onUnmounted(() => {
  if (flashTimer) {
    clearTimeout(flashTimer)
    flashTimer = null
  }
})
</script>

<style scoped>
.warn-tile {
  background: rgb(var(--warning-rgb) / 0.14);
  color: var(--warning);
}

.memory-switch-item {
  border: 1px solid var(--border);
  border-radius: 13px;
  padding: 13px 16px;
}
</style>
