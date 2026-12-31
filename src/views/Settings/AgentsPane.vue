<template>
  <div class="pane-body">
    <header class="pane-title title-row">
      <div>
        <h1>{{ t('desktop.settings.sections.agents') }}</h1>
        <small>{{ t('desktop.settings.agents.subtitle') }}</small>
      </div>
      <button type="button" class="btn outline" :disabled="hub.scanning" @click="redetect">
        <v-icon :icon="mdiMagnify" size="18" />
        {{ hub.scanning ? t('desktop.settings.agents.detecting') : t('desktop.settings.agents.redetect') }}
      </button>
    </header>

    <div class="tabs" role="tablist" @keydown="navigateTabs" :aria-label="t('desktop.settings.sections.agents')">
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

    <!-- 本地执行器 -->
    <div v-if="activeTab === 'executors'" class="stack">
      <div v-if="hub.error" class="notice error">
        {{ t('desktop.settings.agents.detectFailed', { message: hub.error }) }}
      </div>

      <div class="box soft">
        <div class="item flat-item">
          <span class="grow">
            <b>{{ t('desktop.settings.agents.defaultEngine') }}</b>
            <small>{{ t('desktop.settings.agents.defaultEngineHint') }}</small>
          </span>
          <select
            class="sel"
            :disabled="!prefs.loaded"
            :value="prefs.engine"
            :aria-label="t('desktop.settings.agents.defaultEngine')"
            @change="onEngineChange(($event.target as HTMLSelectElement).value)"
          >
            <option value="">{{ t('desktop.settings.agents.engineAuto') }}</option>
            <option v-if="missingSelectedEngine" :value="prefs.engine">
              {{ t('desktop.settings.agents.engineMissing', { id: prefs.engine }) }}
            </option>
            <option v-for="engine in hub.engines" :key="engine.id" :value="engine.id">
              {{ engineOptionLabel(engine) }}
            </option>
          </select>
        </div>
      </div>

      <div>
        <h2>{{ t('desktop.settings.agents.localAgents') }}</h2>
        <div v-if="externalEngines.length" class="items">
          <div v-for="engine in externalEngines" :key="engine.id" class="item">
            <span class="tile">
              <v-icon :icon="mdiConsole" size="20" />
            </span>
            <span class="grow">
              <b>{{ engine.name }}</b>
              <small>{{ engine.location }} · {{ statusLabel(engine) }}</small>
            </span>
            <span v-if="engine.tier === 'B'" class="tag">{{ t('desktop.settings.agents.tierPending') }}</span>
          </div>
        </div>
        <p v-else class="empty">{{ t('desktop.settings.agents.localEmpty') }}</p>
      </div>

      <RouterLink to="/space" class="link-row">
        <v-icon :icon="mdiFolderOpenOutline" size="18" />
        {{ t('desktop.settings.agents.perWorkspace') }}
        <v-icon :icon="mdiChevronRight" size="15" />
      </RouterLink>
    </div>

    <!-- 技能 -->
    <div v-else-if="activeTab === 'skills'" class="stack">
      <div v-if="skills.error" class="notice error">
        {{ t('desktop.settings.agents.skillsLoadFailed', { message: skills.error }) }}
      </div>

      <h2>{{ t('desktop.settings.agents.skillsTitle') }}</h2>
      <template v-if="builtinSkills.length">
        <div class="group-label">{{ t('desktop.settings.agents.skillsBuiltin') }}</div>
        <div class="items">
          <div v-for="skill in builtinSkills" :key="skill.name" class="item">
            <span class="grow">
              <b>{{ skill.name }}</b>
              <small>{{ skill.description }}</small>
            </span>
            <button
              type="button"
              class="switch-btn"
              :class="{ on: skills.isSkillEnabled(skill.name) }"
              role="switch"
              :aria-checked="skills.isSkillEnabled(skill.name)"
              :aria-label="skill.name"
              @click="skills.toggleSkill(skill.name, !skills.isSkillEnabled(skill.name))"
            ></button>
          </div>
        </div>
      </template>

      <template v-if="userSkills.length">
        <div class="group-label">{{ t('desktop.settings.agents.skillsUser') }}</div>
        <div class="items">
          <div v-for="skill in userSkills" :key="skill.name" class="item">
            <span class="grow">
              <b>{{ skill.name }}</b>
              <small>{{ skill.description }}</small>
            </span>
            <button
              type="button"
              class="switch-btn"
              :class="{ on: skills.isSkillEnabled(skill.name) }"
              role="switch"
              :aria-checked="skills.isSkillEnabled(skill.name)"
              :aria-label="skill.name"
              @click="skills.toggleSkill(skill.name, !skills.isSkillEnabled(skill.name))"
            ></button>
          </div>
        </div>
      </template>

      <p v-if="!builtinSkills.length && !userSkills.length" class="empty">
        {{ t('desktop.settings.agents.skillsUserEmpty') }}
      </p>
    </div>

    <!-- MCP 服务 -->
    <div v-else class="stack">
      <div class="between">
        <h2>{{ t('desktop.settings.agents.mcpTitle') }}</h2>
        <button type="button" class="btn outline" @click="formOpen = !formOpen">
          <v-icon :icon="mdiPlus" size="18" />
          {{ t('desktop.settings.agents.mcpAdd') }}
        </button>
      </div>
      <p class="hint">{{ t('desktop.settings.agents.mcpHint') }}</p>

      <div v-if="mcp.error" class="notice error">
        {{ t('desktop.settings.agents.mcpConnectFailed', { message: mcp.error }) }}
      </div>

      <div v-if="mcp.servers.length" class="items">
        <div v-for="server in mcp.servers" :key="server.id" class="item">
          <span class="tile">
            <v-icon :icon="mdiPowerPlugOutline" size="20" />
          </span>
          <span class="grow">
            <b>{{ server.name }}</b>
            <small>{{ serverSummary(server) }}</small>
          </span>
          <span v-if="server.url" class="tag">{{ t('desktop.settings.agents.mcpRemoteBadge') }}</span>
          <span class="status-text" :class="{ ok: mcp.isConnected(server.id) }">
            {{ mcpStatus(server.id) }}
          </span>
          <button
            type="button"
            class="switch-btn"
            :class="{ on: mcp.isConnected(server.id) }"
            role="switch"
            :aria-checked="mcp.isConnected(server.id)"
            :aria-label="server.name"
            :disabled="mcp.isConnecting(server.id)"
            @click="toggleServer(server)"
          ></button>
          <button
            type="button"
            class="btn outline small"
            :class="{ 'danger-armed': armedId === server.id }"
            @click="removeServer(server.id)"
          >
            {{ armedId === server.id ? t('desktop.settings.agents.mcpRemoveConfirm') : t('desktop.settings.agents.mcpRemove') }}
          </button>
        </div>
      </div>
      <p v-else class="empty">{{ t('desktop.settings.agents.mcpEmpty') }}</p>

      <div v-if="formOpen" class="box stack">
        <label class="field">
          <span>{{ t('desktop.settings.agents.mcpName') }}</span>
          <input
            v-model="form.name"
            class="txt"
            type="text"
            :placeholder="t('desktop.settings.agents.mcpNamePlaceholder')"
          />
        </label>
        <label class="field">
          <span>{{ t('desktop.settings.agents.mcpCommand') }}</span>
          <input
            v-model="form.command"
            class="txt"
            type="text"
            :placeholder="t('desktop.settings.agents.mcpCommandPlaceholder')"
          />
        </label>
        <label class="field">
          <span>{{ t('desktop.settings.agents.mcpArgs') }}</span>
          <input v-model="form.args" class="txt" type="text" />
        </label>
        <label class="field">
          <span>{{ t('desktop.settings.agents.mcpUrl') }}</span>
          <input
            v-model="form.url"
            class="txt"
            type="text"
            :placeholder="t('desktop.settings.agents.mcpUrlPlaceholder')"
          />
        </label>
        <small v-if="formError" class="notice error">{{ formError }}</small>
        <div class="between">
          <button type="button" class="btn outline" @click="closeForm">
            {{ t('desktop.settings.agents.mcpCancel') }}
          </button>
          <button type="button" class="btn primary" @click="saveServer">
            {{ t('desktop.settings.agents.mcpSave') }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import {
  mdiChevronRight,
  mdiConsole,
  mdiFolderOpenOutline,
  mdiMagnify,
  mdiPlus,
  mdiPowerPlugOutline,
} from '@mdi/js'
import { computed, onMounted, reactive, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import type { EngineDescriptor } from '@/agent/hub/types'
import { navigateTabs } from '@/components/common/tabNavigation'
import { useTwoStepConfirm } from '@/composables/useTwoStepConfirm'
import { useAgentHubStore } from '@/stores/agentHub'
import { useAssistantPrefsStore } from '@/stores/assistantPrefs'
import type { McpServerConfig } from '@/stores/mcpClient'
import { useMcpClientStore } from '@/stores/mcpClient'
import { useSkillsStore } from '@/stores/skills'

const { t } = useI18n()
const hub = useAgentHubStore()
const skills = useSkillsStore()
const mcp = useMcpClientStore()
const prefs = useAssistantPrefsStore()

const tabs = computed(() => [
  { value: 'executors', label: t('desktop.settings.agents.tabs.executors') },
  { value: 'skills', label: t('desktop.settings.agents.tabs.skills') },
  { value: 'mcp', label: t('desktop.settings.agents.tabs.mcp') },
])
const activeTab = ref('executors')

// ---- 本地执行器 ----
const externalEngines = computed(() => hub.engines.filter(engine => engine.tier !== 'builtin'))

/** 保存的选择在当前检测结果里找不到时，保留下拉里真实可见的一项 */
const missingSelectedEngine = computed(
  () => !!prefs.engine && !hub.engines.some(engine => engine.id === prefs.engine)
)

function engineOptionLabel(engine: EngineDescriptor): string {
  if (engine.tier === 'builtin') return t('desktop.settings.agents.engineBuiltin')
  return engine.location ? `${engine.name} · ${engine.location}` : engine.name
}

function statusLabel(engine: EngineDescriptor): string {
  switch (engine.installation?.status) {
    case 'ready':
      return t('desktop.settings.agents.statusReady')
    case 'needs_auth':
      return t('desktop.settings.agents.statusNeedsAuth')
    case 'invalid_path':
      return t('desktop.settings.agents.statusInvalid')
    default:
      return t('desktop.settings.agents.statusUnknown')
  }
}

function onEngineChange(id: string) {
  prefs.setEngine(id)
}

function redetect() {
  void hub.detect(true)
}

// ---- 技能 ----
const builtinSkills = computed(() => skills.allSkills.filter(skill => skill.source === 'builtin'))
const userSkills = computed(() => skills.allSkills.filter(skill => skill.source === 'user'))

// ---- MCP 服务（真实 mcpClient：持久化配置 + 连接/断开 + 工具桥接） ----
const formOpen = ref(false)
const formError = ref('')
const form = reactive({ name: '', command: '', args: '', url: '' })
const { armedId, arm } = useTwoStepConfirm()

function serverSummary(server: McpServerConfig): string {
  if (server.url) return server.url
  return [server.command, ...server.args].filter(Boolean).join(' ')
}

function mcpStatus(id: string): string {
  if (mcp.isConnecting(id)) return t('desktop.settings.agents.mcpConnecting')
  return mcp.isConnected(id)
    ? t('desktop.settings.agents.mcpConnected')
    : t('desktop.settings.agents.mcpDisconnected')
}

async function toggleServer(server: McpServerConfig) {
  formError.value = ''
  try {
    if (mcp.isConnected(server.id)) {
      await mcp.disconnect(server.id)
    } else {
      await mcp.connect(server.id)
    }
  } catch {
    // 失败原因已在 mcp.error 中，模板统一呈现
  }
}

function removeServer(id: string) {
  if (!arm(id)) return
  void mcp.removeServer(id).catch(() => undefined)
}

function closeForm() {
  formOpen.value = false
  formError.value = ''
  form.name = ''
  form.command = ''
  form.args = ''
  form.url = ''
}

function saveServer() {
  const name = form.name.trim()
  const command = form.command.trim()
  const url = form.url.trim()
  if (!command && !url) {
    formError.value = t('desktop.settings.agents.mcpCommandRequired')
    return
  }
  const args = form.args.trim().split(/\s+/).filter(Boolean)
  mcp.addServer({
    id: `mcp-${Date.now()}`,
    name: name || command || url,
    command,
    args,
    env: [],
    ...(url ? { url } : {}),
  })
  closeForm()
}

onMounted(() => {
  void prefs.init()
  void skills.loadConfig().catch(() => undefined)
  mcp.loadFromStorage()
  void hub.detect().catch(() => undefined)
})
</script>

<style scoped>
/* 默认执行器选择行嵌在 box 内，去掉列表行自身的留白与发丝线 */
.item.flat-item {
  min-height: 0;
  padding: 0;
  border-bottom: 0;
}

.status-text {
  flex-shrink: 0;
  font-size: 12px;
  color: var(--text-subtle);
  white-space: nowrap;
}

.status-text.ok {
  color: var(--success);
}
</style>
