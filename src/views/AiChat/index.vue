<template>
  <div class="chat-console-page">
    <div class="chat-console-layout">
      <!-- 主聊天区域 -->
      <div class="chat-console-area">
        <!-- Chat toolbar -->
        <div class="chat-header">
          <div class="header-agent">
            <span class="header-kicker">{{ t('chatWorkspace.agentWorkspace') }}</span>
            <EngineSelector />
          </div>
          <div class="header-right">
            <button
              v-if="isBuiltinEngine"
              type="button"
              class="provider-display"
              :aria-label="t('chat.selectProvider')"
              :title="$t('chat.selectProvider')"
              @click="showModelSettings = true"
            >
              <v-icon :icon="mdiTuneVariant" size="16" aria-hidden="true" />
              <span class="provider-copy">
                <small>{{ t('chatWorkspace.provider') }}</small>
                <span class="provider-name">{{ currentProviderName }} · {{ currentModelName }}</span>
              </span>
            </button>
            <span class="header-divider" aria-hidden="true"></span>
            <button class="workers-btn" @click="showWorkersPanel = true" :title="t('chatWorkspace.workers')" :aria-label="t('chatWorkspace.workers')">
              <v-icon :icon="mdiAccountGroupOutline" size="17" aria-hidden="true" />
              <span v-if="workers.length > 0" class="workers-count">{{ workers.length }}</span>
            </button>
            <button class="workers-btn" @click="showMcpServers = true" :title="t('chatWorkspace.mcp')" :aria-label="t('chatWorkspace.mcp')">
              <v-icon :icon="mdiLanConnect" size="17" aria-hidden="true" />
              <span v-if="mcpClientStore.connectedIds.length > 0" class="workers-count">{{ mcpClientStore.connectedIds.length }}</span>
            </button>
            <button class="workers-btn" @click="showSkillsManager = true" :title="$t('skills.title')" :aria-label="$t('skills.title')">
              <v-icon :icon="mdiTools" size="17" aria-hidden="true" />
              <span v-if="skillsStore.enabledCount > 0" class="workers-count">{{ skillsStore.enabledCount }}</span>
            </button>
            <span class="header-divider" aria-hidden="true"></span>
            <button class="workers-btn" :title="t('chatWorkspace.newChat')" :aria-label="t('chatWorkspace.newChat')" @click="handleNewSession"><v-icon :icon="mdiPlus" size="18" /></button>
            <button class="workers-btn" :class="{ active: !isHistoryCollapsed }" :title="t('chatWorkspace.history')" :aria-label="t('chatWorkspace.history')" :aria-expanded="!isHistoryCollapsed" @click="isHistoryCollapsed = !isHistoryCollapsed"><v-icon :icon="mdiHistory" size="18" /></button>
          </div>
        </div>

        <!-- 消息容器 -->
        <div ref="messagesContainer" class="messages-container" @scroll="handleScroll" @click="handleMessagesClick">
          <!-- 新会话引导 -->
          <div v-if="!store.currentSession || store.currentSession.messages.length === 0" class="chat-empty">
            <span class="empty-kicker">{{ t('chatWorkspace.readyToRun') }}</span>
            <div class="empty-mark" :class="{ 'app-brand': isBuiltinEngine }">
              <AgentLogo :agent-id="currentAgentId" :size="36" />
            </div>
            <h1 class="empty-title">{{ currentAgentName }}</h1>
            <p class="empty-subtitle">{{ emptyAgentSubtitle }}</p>
            <div class="agent-context-card">
              <div class="agent-context-status"><span></span>{{ t('chatWorkspace.currentAgent') }}</div>
              <strong>{{ currentAgentName }}</strong>
              <span>{{ currentAgentContext }}</span>
              <small>{{ detectedAgentsLabel }}</small>
            </div>
            <button v-if="isBuiltinEngine && !statusReady" type="button" class="configure-provider-btn" @click="showModelSettings = true">
              <v-icon :icon="mdiTuneVariant" size="16" aria-hidden="true" />
              {{ t('chatWorkspace.configureProvider') }}
            </button>
            <div class="empty-examples">
              <button
                v-for="ex in examplePrompts"
                :key="ex"
                class="example-chip"
                @click="applyExample(ex)"
              >
                <span>{{ ex }}</span>
                <v-icon :icon="mdiArrowTopRight" size="16" aria-hidden="true" />
              </button>
            </div>
          </div>

          <!-- 消息列表 -->
          <div v-else class="messages-list">
            <div
              v-for="(message, index) in displayMessages"
              :key="messageKey(message, index)"
              class="console-message"
              :class="message.role"
            >
              <div class="message-row">
                <!-- 用户消息 -->
                <template v-if="message.role === 'user'">
                  <div class="msg-avatar user" aria-hidden="true">
                    <span class="avatar-monogram">YOU</span>
                  </div>
                  <div class="message-content user-message">
                    <div class="message-meta user-meta">
                      <span class="speaker-name">{{ t('chatWorkspace.you') }}</span>
                      <time>{{ formatTimestamp(message.timestamp) }}</time>
                    </div>
                    <div v-if="message.metadata?.attachments?.length" class="message-attachments">
                      <img
                        v-for="path in message.metadata.attachments"
                        :key="path"
                        :src="convertFileSrc(path)"
                        :alt="path"
                        draggable="false"
                      />
                    </div>
                    <div class="message-body">
                      <div class="markdown-body" v-html="renderMessage(message.content)"></div>
                    </div>
                  </div>
                </template>

                <!-- AI 消息 -->
                <template v-else>
                  <div
                    class="msg-avatar ai"
                    :class="{
                      thinking: store.runningHere && index === displayMessages.length - 1,
                      'app-brand': messageAgentId(message) === 'builtin',
                    }"
                    aria-hidden="true"
                  >
                    <AgentLogo :agent-id="messageAgentId(message)" :size="20" />
                  </div>
                  <div class="message-content ai-message">
                    <div class="message-meta">
                      <span class="speaker-name">{{ messageAgentName(message) }}</span>
                      <span class="model-badge" :title="messageRuntimeTitle(message)">{{ messageRuntimeLabel(message) }}</span>
                      <time>{{ formatTimestamp(message.timestamp) }}</time>
                    </div>
                    <div class="message-body">
                      <div class="markdown-body" v-html="renderMessage(message.content)"></div>
                      <!-- 工具调用（画板 02 收起详情）：默认折叠，展开为明细 -->
                      <ToolActivityDetails
                        v-if="messageToolItems(message).length"
                        :summary="t('agents.thread.toolActivity', { count: messageToolItems(message).length })"
                        :items="messageToolItems(message)"
                      />
                      <div v-if="message.error && message.metadata?.run?.errorHint" class="message-error-hint">
                        {{ message.metadata.run.errorHint }}
                      </div>
                      <details v-if="message.error && message.metadata?.run?.errorDetail" class="message-error-detail">
                        <summary>{{ $t('chatWorkspace.errorDetails') }}</summary>
                        <pre>{{ message.metadata.run.errorDetail }}</pre>
                      </details>
                      <!-- 流式输出指示器（内嵌于消息框内部） -->
                      <div v-if="message.isStreaming" class="streaming-indicator inline">
                        <div class="streaming-cursor"></div>
                        <span class="streaming-text">{{ messagePhaseLabel(message) }}</span>
                        <span class="streaming-elapsed">{{ messageElapsed(message) }}</span>
                        <span class="streaming-dots">
                          <span class="dot"></span>
                          <span class="dot"></span>
                          <span class="dot"></span>
                        </span>
                      </div>
                    </div>
                    <div class="message-actions">
                      <button
                        class="action-btn"
                        @click="handleCopyMessage(message.content)"
                        :title="$t('chat.copy')"
                        :aria-label="$t('chat.copy')"
                      >
                        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                          <rect x="9" y="9" width="13" height="13" rx="2"/>
                          <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/>
                        </svg>
                      </button>
                      <button
                        v-if="index === displayMessages.length - 1 && !store.isLoading && !deletingCurrent"
                        class="action-btn"
                        @click="handleRegenerate"
                        :title="$t('chat.regenerate')"
                        :aria-label="$t('chat.regenerate')"
                      >
                        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                          <path d="M23 4v6h-6M1 20v-6h6"/>
                          <path d="M3.51 9a9 9 0 0 1 14.85-3.36L23 10M1 14l4.64 4.36A9 9 0 0 0 20.49 15"/>
                        </svg>
                      </button>
                      <button
                        v-if="message.metadata?.trace?.length"
                        class="action-btn trace"
                        :class="{ active: isTraceActive(message) }"
                        @click="openTrace(message)"
                        :title="t('desktop.chat.trace.title')"
                        :aria-label="t('desktop.chat.trace.title')"
                      >
                        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
                          <path d="M22 12h-4l-3 9L9 3l-3 9H2"/>
                        </svg>
                      </button>
                    </div>
                  </div>
                </template>
              </div>
            </div>
          </div>
        </div>

        <!-- 输入区域 -->
        <div ref="inputConsoleRef" class="input-console" @keydown.esc="showAttachmentMenu = false; showCommands = false">
          <!-- 执行请求卡（画板 02）：非遮罩，位于编辑器上方；只有「仅允许本次」与「拒绝执行」 -->
          <div v-if="store.pendingConfirmation && store.pendingConfirmation.sessionId !== store.currentSessionId" class="compose-notice" role="status">
            <button type="button" @click="store.currentSessionId = store.pendingConfirmation.sessionId">
              {{ t('desktop.chat.request.returnToRequest', { name: store.pendingConfirmation.engineName }) }}
            </button>
          </div>
          <div v-else-if="store.isLoading && !store.runningHere && store.activeSessionId" class="compose-notice" role="status">
            <button type="button" @click="handleSelectSession(store.activeSessionId)">
              {{ t('desktop.chat.compose.returnToRun') }}
            </button>
          </div>
          <ToolConfirmCard v-else />
          <!-- compose=1 校验未通过时的草稿说明：保留草稿并解释，绝不静默丢弃 -->
          <div v-if="composeNotice" class="compose-notice" role="status" data-testid="chat-compose-notice">
            <v-icon :icon="mdiInformationOutline" size="14" aria-hidden="true" />
            <span>{{ composeNotice }}<br v-if="composeHold?.workspace" />{{ composeHold?.workspace }}</span>
            <span v-if="queuedCount">{{ t('desktop.chat.compose.waiting', { count: queuedCount }) }}</span>
            <button v-if="composeHold" type="button" @click="advanceCompose">{{ t('common.cancel') }}</button>
          </div>
          <div v-if="composeHold?.imagePath" class="attachment-chips">
            <div class="attachment-chip">
              <img :src="convertFileSrc(composeHold.imagePath)" alt="" draggable="false" />
              <button type="button" class="chip-remove" :aria-label="t('desktop.home.ask.removeImage')" @click="composeHold.imagePath = undefined; composeNotice = t('desktop.chat.compose.draftReady')">×</button>
            </div>
          </div>
          <!-- 待发送图片附件（截图 -> 发送到 AI） -->
          <div v-if="store.draftAttachments.length" class="attachment-chips">
            <div v-for="path in store.draftAttachments" :key="path" class="attachment-chip">
              <img :src="convertFileSrc(path)" alt="" draggable="false" />
              <button
                class="chip-remove"
                type="button"
                :title="$t('screenshot.cancel')"
                :aria-label="$t('screenshot.cancel')"
                @click="store.removePendingAttachment(path)"
              >
                ×
              </button>
            </div>
            <button v-for="task in screenshotTasks" :key="task" type="button" class="image-task"
              @click="appendImageTask(t('screenshot.' + task))">{{ t('screenshot.' + task) }}</button>
          </div>

          <!-- 统一胶囊容器 -->
          <div class="input-bar">
            <button class="toolbar-btn" type="button" :title="t('taskInbox.schedule')" :aria-label="t('taskInbox.schedule')" @click="openTaskCenter(inputText.trim())">
              <v-icon :icon="mdiCalendarClockOutline" size="17" />
            </button>
            <!-- 左侧工具栏 -->
            <button class="toolbar-btn" @click="openCommandPalette" :title="t('chatWorkspace.commands')" :aria-label="t('chatWorkspace.commands')">
              <span>/</span>
            </button>
            <button
              class="toolbar-btn"
              @click="showAttachmentMenu = !showAttachmentMenu"
              :title="$t('skills.title')"
              :aria-label="$t('skills.title')"
              :aria-expanded="showAttachmentMenu"
            >
              <span>+</span>
            </button>

            <!-- 输入框（自动撑满） -->
            <textarea
              ref="inputRef"
              v-model="inputText"
              class="chat-input"
              :placeholder="t('chatWorkspace.placeholder')"
              :aria-label="t('chatWorkspace.placeholder')"
              rows="1"
              @keydown="handleKeydown"
              @input="autoResize"
            ></textarea>

            <!-- Model选择器 -->
            <div v-if="isBuiltinEngine" ref="modelSelectorRef" class="model-selector" @keydown="handleModelMenuKeydown">
              <button
                ref="modelDropdownBtnRef"
                type="button"
                class="model-dropdown-btn"
                :title="currentModelName"
                :aria-expanded="showModelDropdown"
                aria-haspopup="listbox"
                @click="selectedProviderModels.length ? showModelDropdown = !showModelDropdown : showModelSettings = true"
              >
                <span class="model-dropdown-name">{{ currentModelName }}</span>
                <svg width="12" height="12" viewBox="0 0 24 24" fill="none">
                  <polyline points="6 9 12 15 18 9" stroke="currentColor" stroke-width="2"/>
                </svg>
              </button>
              <div v-if="showModelDropdown" ref="modelDropdownMenuRef" class="model-dropdown-menu" role="listbox">
                <button
                  v-for="model in selectedProviderModels"
                  :key="model.id"
                  type="button"
                  class="model-dropdown-item"
                  :class="{ selected: model.id === modelsDevStore.selectedModelId }"
                  role="option"
                  :aria-selected="model.id === modelsDevStore.selectedModelId"
                  @click="selectModelFromDropdown(model)"
                >
                  <span class="model-item-name">{{ model.name }}</span>
                  <span class="model-item-context">{{ formatContextShort(model.limit?.context) }}</span>
                </button>
              </div>
            </div>
            <div v-else class="composer-agent-summary">
              <AgentLogo :agent-id="currentAgentId" :size="16" />
              <span>{{ currentAgentName }}</span>
            </div>

            <!-- 发送 / 停止按钮 -->
            <button
              v-if="store.runningHere"
              class="send-btn stop"
              :title="$t('chat.stop')"
              :aria-label="$t('chat.stop')"
              @click="store.stopGeneration()"
            >
              <svg width="12" height="12" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                <rect x="6" y="6" width="12" height="12" rx="2"/>
              </svg>
            </button>
            <button
              v-else
              class="send-btn"
              :class="{ disabled: sendDisabled }"
              :disabled="sendDisabled"
              :title="$t('chat.send')"
              :aria-label="$t('chat.send')"
              @click="handleSend"
            >
              <span class="send-icon" aria-hidden="true">↑</span>
            </button>
          </div>

          <p class="composer-hint">{{ t('chatWorkspace.keyboardHint') }}</p>

          <!-- 浮层（独立于胶囊容器） -->
          <CommandPalette
            :visible="showCommands"
            :commands="filteredCommands"
            :active-index="commandActiveIndex"
            @select="handleCommandSelect"
            @hover="commandActiveIndex = $event"
            @close="showCommands = false"
          />
          <AttachmentMenu
            v-if="showAttachmentMenu"
            @close="showAttachmentMenu = false"
            @manage="openSkillsManager"
          />
        </div>
      </div>

      <!-- 右侧：会话历史 -->
      <div v-if="!isHistoryCollapsed" class="history-panel">
        <div class="panel-header">
          <span class="panel-title">{{ t('chatWorkspace.history') }}</span>
          <button class="toggle-btn" @click="isHistoryCollapsed = !isHistoryCollapsed" :title="t('common.close')" :aria-label="t('common.close')">
            <svg v-if="isHistoryCollapsed" width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <polyline points="15 18 9 12 15 6"></polyline>
            </svg>
            <svg v-else width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
              <polyline points="9 18 15 12 9 6"></polyline>
            </svg>
          </button>
          <button class="new-session-btn" :aria-label="t('chatWorkspace.newChat')" @click="handleNewSession">
            <span class="btn-icon">+</span>
            <span class="btn-text" v-if="!isHistoryCollapsed">{{ t('chatWorkspace.newChat') }}</span>
          </button>
        </div>
        <div class="session-list" v-if="!isHistoryCollapsed">
          <div
            v-for="session in store.sessions"
            :key="session.id"
            class="session-item"
            :class="{ active: session.id === store.currentSessionId }"
            role="button"
            tabindex="0"
            @click="handleSelectSession(session.id)"
            @keydown.enter.prevent="handleSelectSession(session.id)"
            @keydown.space.prevent="handleSelectSession(session.id)"
          >
            <div class="session-dot"></div>
            <div class="session-info">
              <div class="session-title">{{ session.title }}</div>
              <div class="session-time">{{ formatSessionTime(session.updated_at) }}</div>
              <div v-if="deleteErrors.has(session.id)" class="session-delete-error" role="alert">
                {{ deleteErrors.get(session.id) }}
              </div>
            </div>
            <div class="session-menu" @click.stop>
              <button
                class="menu-btn"
                :class="{ armed: armedSessionId === session.id }"
                :disabled="session.id === store.activeSessionId || store.deletingSessions.has(session.id)"
                :title="deleteLabel(session.id)"
                :aria-label="deleteLabel(session.id)"
                @keydown.stop
                @click="handleSessionDelete(session.id)"
              >
                {{ armedSessionId === session.id ? '✓' : '⋮' }}
              </button>
            </div>
          </div>
        </div>
      </div>

      <!-- 右侧：Agent Trace 抽屉 -->
      <Transition name="trace-scrim">
        <div v-if="agentStore.tracePanelOpen" class="trace-scrim" @click="closeTrace"></div>
      </Transition>
      <Transition name="trace-drawer">
        <AgentTrace v-if="agentStore.tracePanelOpen" class="trace-drawer" />
      </Transition>
    </div>

    <!-- Model Settings Dialog -->
    <ModelSettings v-model="showModelSettings" />

    <!-- Agent Pool Panel -->
    <AgentPoolPanel v-model:showPanel="showWorkersPanel" />

    <!-- Third-party MCP servers management -->
    <McpServersDialog v-model="showMcpServers" />

    <!-- Skills management -->
    <SkillsManagerDialog v-model="showSkillsManager" />

    <!-- /agent external-engine working directory prompt (restricted discussion
         tasks must declare an absolute cwd; nothing runs without one) -->
    <Teleport to="body">
      <div v-if="agentCwdPrompt.show" class="cwd-scrim" @click.self="cancelAgentCwdPrompt">
        <div class="cwd-dialog" role="dialog" aria-modal="true" :aria-label="t('agentPool.cwdTitle')">
          <h2 class="cwd-title">{{ t('agentPool.cwdTitle') }}</h2>
          <p class="cwd-engine">{{ t('agentPool.cwdEngine', { engine: agentCwdPrompt.engineName }) }}</p>
          <p class="cwd-hint">{{ t('agentPool.cwdHint') }}</p>
          <input
            ref="agentCwdInputRef"
            v-model="agentCwdPrompt.value"
            class="cwd-input"
            type="text"
            spellcheck="false"
            :placeholder="t('agentPool.cwdPlaceholder')"
            :aria-label="t('agentPool.cwdPlaceholder')"
            @keydown.enter.prevent="confirmAgentCwdPrompt"
            @keydown.esc.prevent="cancelAgentCwdPrompt"
          />
          <p v-if="agentCwdPrompt.error" class="cwd-error">{{ agentCwdPrompt.error }}</p>
          <div class="cwd-actions">
            <button type="button" class="cwd-btn" @click="cancelAgentCwdPrompt">{{ t('common.cancel') }}</button>
            <button
              type="button"
              class="cwd-btn primary"
              :disabled="!agentCwdPrompt.value.trim()"
              @click="confirmAgentCwdPrompt"
            >
              {{ t('agentPool.cwdRun') }}
            </button>
          </div>
        </div>
      </div>
    </Teleport>
  </div>
</template>

<script setup lang="ts">
import {
  mdiAccountGroupOutline,
  mdiArrowTopRight,
  mdiCalendarClockOutline,
  mdiHistory,
  mdiInformationOutline,
  mdiLanConnect,
  mdiPlus,
  mdiTools,
  mdiTuneVariant,
} from '@mdi/js'
import { convertFileSrc } from '@tauri-apps/api/core'
import { storeToRefs } from 'pinia'
import { computed, nextTick, onMounted, onUnmounted, reactive, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute } from 'vue-router'
import { consumeDesktopPrompt, type DesktopPrompt, desktopPromptSeq } from '@/agent/desktopAsk'
import { driverFor } from '@/agent/hub/registry'
import { StartTaskError } from '@/agent/hub/startTask'
import { isAbsoluteTaskCwd } from '@/agent/hub/taskCapabilities'
import type { EngineDescriptor } from '@/agent/hub/types'
import { listSkillCommands, type SlashCommand } from '@/agent/slashCommands'
import { isReportSchedule, openTaskCenter } from '@/agent/taskInbox'
import { setOnWorkerCompleteCallback, useAgentPool } from '@/agent/useAgentPool'
import AttachmentMenu from '@/components/AttachmentMenu.vue'
import AgentPoolPanel from '@/components/agent/AgentPoolPanel.vue'
import CommandPalette from '@/components/CommandPalette.vue'
import ToolActivityDetails from '@/components/chat/ToolActivityDetails.vue'
import { useTwoStepConfirm } from '@/composables/useTwoStepConfirm'
import { useAgentStore } from '@/stores/agent'
import { useAgentHubStore } from '@/stores/agentHub'
import { useAgentPoolStore } from '@/stores/agentPool'
import { useAiChatStore } from '@/stores/aiChat'
import { useMcpClientStore } from '@/stores/mcpClient'
import { useModelsDevStore } from '@/stores/modelsDev'
import { useProviderConfigStore } from '@/stores/providerConfig'
import { useSkillsStore } from '@/stores/skills'
import { useToolStatsStore } from '@/stores/toolStats'
import { renderSafe, sharedMd } from '@/utils/markdown'
import AgentLogo from './AgentLogo.vue'
import AgentTrace from './AgentTrace.vue'
import EngineSelector from './EngineSelector.vue'
import McpServersDialog from './McpServersDialog.vue'
import ModelSettings from './ModelSettings.vue'
import SkillsManagerDialog from './SkillsManagerDialog.vue'
import ToolConfirmCard from './ToolConfirmCard.vue'

const { t, locale } = useI18n()
const route = useRoute()
const store = useAiChatStore()
const mcpClientStore = useMcpClientStore()
const skillsStore = useSkillsStore()
const toolStatsStore = useToolStatsStore()
const agentStore = useAgentStore()
const agentHubStore = useAgentHubStore()
const modelsDevStore = useModelsDevStore()
const providerConfigStore = useProviderConfigStore()
const poolStore = useAgentPoolStore()

// UI State
const screenshotTasks = [
  'explainError',
  'extractCode',
  'translateImage',
  'toMarkdown',
  'extractTable',
]
function appendImageTask(task: string) {
  inputText.value = [inputText.value.trimEnd(), task].filter(Boolean).join('\n')
  nextTick(() => inputRef.value?.focus())
}
// 保留跨页请求的附件、项目目录和新会话约束，不把它降级成已有会话里的普通文本。
const { heldPrompts, composeNotices: notices } = storeToRefs(store)
let disposed = false
const queuedCount = computed(() => store.queuedPrompts.get(store.currentSessionId)?.length ?? 0)
function advanceCompose() {
  store.advancePrompt(store.currentSessionId, t('desktop.chat.compose.draftReady'))
  nextTick(autoResize)
}
const composeHold = computed({
  get: () => heldPrompts.value.get(store.currentSessionId) ?? null,
  set: (prompt: DesktopPrompt | null) => {
    if (prompt) heldPrompts.value.set(store.currentSessionId, prompt)
    else heldPrompts.value.delete(store.currentSessionId)
  },
})
// A handoff draft must never overwrite an unfinished reply in the previous conversation.
const inputText = computed({
  get: () => composeHold.value?.text ?? store.drafts.get(store.currentSessionId) ?? '',
  set: (text: string) => {
    if (composeHold.value) composeHold.value.text = text
    else if (text) store.drafts.set(store.currentSessionId, text)
    else store.drafts.delete(store.currentSessionId)
  },
})
const messagesContainer = ref<HTMLElement | null>(null)
const inputRef = ref<HTMLTextAreaElement | null>(null)
const inputConsoleRef = ref<HTMLElement | null>(null)
const modelSelectorRef = ref<HTMLElement | null>(null)
const modelDropdownBtnRef = ref<HTMLButtonElement | null>(null)
const modelDropdownMenuRef = ref<HTMLDivElement | null>(null)
const showCommands = ref(false)
const commandActiveIndex = ref(0)
const showScrollButton = ref(false)
const { armedId: armedSessionId, arm: armSessionDelete } = useTwoStepConfirm()
const deleteErrors = ref(new Map<string, string>())
const deletingCurrent = computed(
  () => !!store.currentSessionId && store.deletingSessions.has(store.currentSessionId)
)
const sendDisabled = computed(
  () =>
    store.isLoading ||
    deletingCurrent.value ||
    (!inputText.value.trim() && !store.draftAttachments.length)
)

function deleteLabel(id: string) {
  if (id === store.activeSessionId) return t('desktop.chat.compose.stopBeforeDelete')
  if (store.deletingSessions.has(id)) return t('desktop.chat.compose.deleting')
  return t(armedSessionId.value === id ? 'chat.confirmDelete' : 'chat.delete')
}

// Slash-command palette: open when the input is a single leading "/" token,
// filter by what's typed, and reset the keyboard highlight as the list changes.
// Palette entries are the enabled agent skills.
const filteredCommands = computed<SlashCommand[]>(() => {
  // 依赖技能清单/开关状态驱动重算（registry 本身非响应式）
  void skillsStore.allSkills
  const text = inputText.value.trimStart()
  if (!text.startsWith('/')) return []
  const token = text.slice(1).split(/\s/)[0].toLowerCase()
  return listSkillCommands().filter(cmd => cmd.name.slice(1).toLowerCase().startsWith(token))
})

watch(inputText, value => {
  const text = value.trimStart()
  showCommands.value = text.startsWith('/') && !/\s/.test(text) && filteredCommands.value.length > 0
  commandActiveIndex.value = 0
})
const showModelSettings = ref(false)
const showMcpServers = ref(false)
const showSkillsManager = ref(false)
const showAttachmentMenu = ref(false)
const showModelDropdown = ref(false)
const isHistoryCollapsed = ref(true)
const showWorkersPanel = ref(false)

// Agent Pool
const { workers } = useAgentPool()

// Empty-state example prompts (developer-facing)
const examplePrompts = computed(() => [
  t('chatWorkspace.exampleHosts'),
  t('chatWorkspace.exampleCode'),
  t('chatWorkspace.exampleSystem'),
])

function applyExample(text: string) {
  inputText.value = text
  autoResize()
}

// Computed
const selectedProviderModels = computed(() => {
  return modelsDevStore.selectedProviderModels
})

const currentModelName = computed(() => {
  return modelsDevStore.selectedModel?.name || t('chatWorkspace.selectModel')
})

function selectModelFromDropdown(model: any) {
  modelsDevStore.selectModel(model.id)
  showModelDropdown.value = false
  modelDropdownBtnRef.value?.focus()
}

// 下拉打开时把 DOM 焦点移入当前选中项（无选中则第一项），保证菜单可纯键盘操作
watch(showModelDropdown, async open => {
  if (!open) return
  await nextTick()
  const items = modelMenuItems()
  if (!items.length) return
  const selected = items.findIndex(item => item.classList.contains('selected'))
  focusMenuItem(items, selected >= 0 ? selected : 0)
})

function modelMenuItems(): HTMLButtonElement[] {
  return Array.from(
    modelDropdownMenuRef.value?.querySelectorAll<HTMLButtonElement>('.model-dropdown-item') ?? []
  )
}

// 到头即停的 DOM 焦点移动（与引擎菜单一致）
function focusMenuItem(items: HTMLButtonElement[], index: number) {
  const item = items[index]
  if (!item) return
  item.focus()
  item.scrollIntoView({ block: 'nearest' })
}

function handleModelMenuKeydown(event: KeyboardEvent) {
  if (event.key === 'Escape') {
    event.stopPropagation()
    if (!modelDropdownMenuRef.value) return
    showModelDropdown.value = false
    modelDropdownBtnRef.value?.focus()
    return
  }
  const items = modelMenuItems()
  if (!items.length) return
  const current = items.indexOf(document.activeElement as HTMLButtonElement)
  if (event.key === 'ArrowDown') {
    event.preventDefault()
    focusMenuItem(items, Math.min(current + 1, items.length - 1))
  } else if (event.key === 'ArrowUp') {
    event.preventDefault()
    focusMenuItem(items, Math.max(current - 1, 0))
  } else if (event.key === 'Home') {
    event.preventDefault()
    focusMenuItem(items, 0)
  } else if (event.key === 'End') {
    event.preventDefault()
    focusMenuItem(items, items.length - 1)
  }
}

function openSkillsManager() {
  showAttachmentMenu.value = false
  showSkillsManager.value = true
}

function formatContextShort(len?: number): string {
  if (!len) return 'N/A'
  if (len >= 1000000) return `${(len / 1000000).toFixed(0)}M`
  if (len >= 1000) return `${(len / 1000).toFixed(0)}K`
  return len.toString()
}

// Computed
const currentProviderName = computed(() => {
  return modelsDevStore.selectedProvider?.name || t('chat.selectProvider')
})
// C02（引擎/服务商/模型关系）：外部引擎的请求由该引擎自身执行，不依赖内置
// 服务商/模型配置 —— 顶部状态改为引擎感知，服务商入口仅在内置引擎时展示。
const isBuiltinEngine = computed(() => agentHubStore.selectedEngine.tier === 'builtin')
const currentAgentName = computed(() =>
  isBuiltinEngine.value ? t('chatWorkspace.jediBuiltin') : agentHubStore.selectedEngine.name
)
const currentAgentId = computed(() => agentHubStore.selectedEngine.agentId || 'builtin')
const currentAgentContext = computed(() => {
  const engine = agentHubStore.selectedEngine
  if (isBuiltinEngine.value) {
    return `${currentProviderName.value} · ${currentModelName.value}`
  }
  return [engine.location, engine.installation?.version].filter(Boolean).join(' · ')
})
const emptyAgentSubtitle = computed(() =>
  isBuiltinEngine.value
    ? t('chatWorkspace.builtinSubtitle')
    : t('chatWorkspace.externalSubtitle', { agent: currentAgentName.value })
)
const detectedAgentsLabel = computed(() => {
  if (agentHubStore.scanning) return t('chatWorkspace.engineScanning')
  if (agentHubStore.error) return t('chatWorkspace.engineDetectFailed')
  return t('chatWorkspace.detectedAgents', { count: agentHubStore.installedCount })
})
const statusReady = computed(() => (isBuiltinEngine.value ? !!modelsDevStore.selectedModel : true))

const displayMessages = computed(() => {
  return store.currentSession?.messages || []
})

function renderMessage(content: string) {
  // Inject a language label + copy button into each highlighted code block.
  // Runs on the already-sanitized HTML with trusted markup; the only dynamic
  // value is the language id, which the highlighter already restricted to \w-.
  return renderSafe(sharedMd, content).replace(
    /<pre class="hljs"(?: data-lang="([^"]*)")?>/g,
    (_m, lang) => {
      const label = lang ? `<span class="code-lang">${lang}</span>` : ''
      return `<pre class="hljs">${label}<button class="code-copy-btn" type="button">Copy</button>`
    }
  )
}

// Delegated copy handler for the code blocks rendered via v-html.
function handleMessagesClick(e: MouseEvent) {
  const target = (e.target as HTMLElement | null)?.closest('.code-copy-btn') as HTMLElement | null
  if (!target) return
  const pre = target.closest('pre.hljs')
  const code = pre?.querySelector('code')
  if (!code) return
  navigator.clipboard
    .writeText(code.textContent || '')
    .then(() => {
      target.textContent = 'Copied'
      target.classList.add('copied')
      window.setTimeout(() => {
        target.textContent = 'Copy'
        target.classList.remove('copied')
      }, 1500)
    })
    .catch(() => {})
}

// Trace panel: one button per assistant turn opens the right rail focused on
// that message's run, instead of dumping the whole trace inline under the bubble.
type ChatMessage = NonNullable<typeof store.currentSession>['messages'][number]

function messageKey(message: ChatMessage, index: number): string {
  const nativeId = message.metadata?.run?.nativeSessionId
  return `${store.currentSessionId}-${message.role}-${message.timestamp ?? nativeId ?? index}`
}

function messageAgentName(message: ChatMessage): string {
  const engineId = message.metadata?.run?.engine
  if (!engineId || engineId === 'builtin') return t('chatWorkspace.jediBuiltin')
  return (
    agentHubStore.engines.find(engine => engine.id === engineId)?.name ?? engineId.split('@')[0]
  )
}

function messageAgentId(message: ChatMessage): string {
  const engineId = message.metadata?.run?.engine
  if (!engineId || engineId === 'builtin') return 'builtin'
  return (
    agentHubStore.engines.find(engine => engine.id === engineId)?.agentId ?? engineId.split('@')[0]
  )
}

function messageRuntimeLabel(message: ChatMessage): string {
  const run = message.metadata?.run
  if (!run?.engine || run.engine === 'builtin') {
    return run?.model || currentModelName.value
  }
  // Never infer the actual model from the configured default: only the model
  // the agent itself reported for this turn is shown.
  return run.model || t('chatWorkspace.modelUnconfirmed')
}

// Ticks once a second while a run is live so the elapsed counter updates.
const nowTick = ref(Date.now())
let nowTimer: ReturnType<typeof setInterval> | undefined
watch(
  () => store.isLoading,
  loading => {
    clearInterval(nowTimer)
    nowTimer = undefined
    if (loading) {
      nowTick.value = Date.now()
      nowTimer = setInterval(() => (nowTick.value = Date.now()), 1000)
    }
  },
  { immediate: true }
)
onUnmounted(() => clearInterval(nowTimer))

function messagePhaseLabel(message: ChatMessage): string {
  switch (message.metadata?.run?.phase) {
    case 'preparing':
      return t('chatWorkspace.phasePreparing')
    case 'generating':
      return t('chatWorkspace.phaseGenerating')
    default:
      return t('chatWorkspace.phaseSubmitted')
  }
}

function messageElapsed(message: ChatMessage): string {
  const startedAt = message.metadata?.run?.startedAt
  if (!startedAt) return ''
  const n = Math.max(0, Math.floor((nowTick.value - startedAt) / 1000))
  return t('chatWorkspace.elapsedSeconds', { n })
}

function messageRuntimeTitle(message: ChatMessage): string | undefined {
  const run = message.metadata?.run
  if (!run?.engine || run.engine === 'builtin' || run.model) return undefined
  return t('chatWorkspace.modelUnconfirmedReason')
}

/** 助手消息的工具调用（画板 02 收起详情）；无记录时返回空数组。 */
function messageToolItems(message: ChatMessage) {
  return (message.metadata?.toolCalls ?? []).map((entry, index) => ({
    id: entry.toolCallId || `${entry.id}-${index}`,
    name: entry.toolName || entry.title,
    status: entry.status,
    detail: entry.content,
  }))
}

function openTrace(message: ChatMessage) {
  if (isTraceActive(message)) {
    agentStore.tracePanelOpen = false
    agentStore.selectedTrace = null
    return
  }
  agentStore.selectedTrace = message.metadata ?? null
  agentStore.tracePanelOpen = true
}

function isTraceActive(message: ChatMessage): boolean {
  return agentStore.tracePanelOpen && agentStore.selectedTrace === message.metadata
}

function closeTrace() {
  agentStore.tracePanelOpen = false
  agentStore.selectedTrace = null
}

// Formatting
function formatTimestamp(timestamp?: number) {
  if (!timestamp) return '00:00:00'
  const date = new Date(timestamp)
  return date.toLocaleTimeString(locale.value, { hour12: false })
}

function formatSessionTime(dateStr: string) {
  const date = new Date(dateStr)
  const now = new Date()
  const diff = now.getTime() - date.getTime()
  const rtf = new Intl.RelativeTimeFormat(locale.value, { numeric: 'auto' })

  if (diff < 60000) return rtf.format(0, 'minute')
  if (diff < 3600000) return rtf.format(-Math.floor(diff / 60000), 'minute')
  if (diff < 86400000) return rtf.format(-Math.floor(diff / 3600000), 'hour')
  return date.toLocaleDateString(locale.value, { month: 'short', day: 'numeric' })
}

function handleSelectSession(sessionId: string) {
  store.currentSessionId = sessionId
  nextTick(() => {
    scrollToBottom()
  })
}

// 两段式删除：第一次点击进入确认态（3 秒自动复位），再点一次才真正删除
async function handleSessionDelete(sessionId: string) {
  if (!armSessionDelete(sessionId)) return
  deleteErrors.value.delete(sessionId)
  try {
    await store.deleteSession(sessionId)
  } catch (error) {
    deleteErrors.value.set(
      sessionId,
      t('desktop.chat.compose.deleteFailed', { message: String(error) })
    )
  }
}

// Actions
function openCommandPalette() {
  if (!inputText.value.trimStart().startsWith('/')) {
    inputText.value = '/'
  }
  nextTick(() => inputRef.value?.focus())
}

function handleCommandSelect(cmd: SlashCommand) {
  inputText.value = `${cmd.name} `
  showCommands.value = false
  nextTick(() => {
    inputRef.value?.focus()
  })
}

function handleNewSession() {
  store.createSession(
    '新对话',
    modelsDevStore.selectedProviderId || 'openai',
    modelsDevStore.selectedModelId || 'gpt-4o-mini'
  )
  nextTick(() => {
    inputRef.value?.focus()
  })
}

// ---------- /agents/chat?compose=1 的一次性首页请求 ----------
//
// 首页只有用户显式点击发送才暂存 prompt（useDesktopAsk 契约）；聊天页取走
// 一次即清空。确认过的请求开新会话走已有发送链——绝不发进当前打开的旧
// 会话。引擎不匹配、图片不支持或需要授权时不自动发送：保留草稿并解释，
// 后续由用户在页内显式发送（届时仍先开新会话）。

const composeNotice = computed({
  get: () => notices.value.get(store.currentSessionId) ?? null,
  set: (notice: string | null) => {
    if (notice) notices.value.set(store.currentSessionId, notice)
    else notices.value.delete(store.currentSessionId)
  },
})
/** compose 草稿等待显式发送；期间发送必须先开新会话，禁止误投旧会话。 */

/** 引擎检测未完成时先等结果，避免把"尚未检出"当成"引擎不匹配"。 */
async function waitForEngineDetection(): Promise<void> {
  if (agentHubStore.scanning) {
    await new Promise<void>(resolve => {
      const stop = watch(
        () => agentHubStore.scanning,
        scanning => {
          if (!scanning) {
            stop()
            resolve()
          }
        }
      )
    })
    return
  }
  if (!agentHubStore.detectedAt) await agentHubStore.detect()
}

async function maybeConsumeCompose(): Promise<void> {
  if (disposed || route.path !== '/agents/chat' || route.query.compose !== '1') return
  const origin = store.currentSessionId
  const sequence = desktopPromptSeq.value
  // 在等待检测前先分配到原会话。连续提交时保留每份输入，后续内容不自动执行。
  let candidate: DesktopPrompt | undefined
  let count = 0
  for (let item = consumeDesktopPrompt(); item; item = consumeDesktopPrompt()) {
    if (!item.text.trim()) continue
    const owner = item.originSessionId === undefined ? origin : item.originSessionId
    const first = store.holdPrompt(owner, item, t('desktop.chat.compose.draftReady'))
    count++
    if (first && owner === origin) candidate = heldPrompts.value.get(owner)
  }
  if (count !== 1 || !candidate) return
  const prompt = candidate
  const text = prompt.text
  const imagePath = prompt.imagePath
  try {
    await waitForEngineDetection()
  } catch {
    // 检测失败时按当前选择解释，不给用户假成功。
  }
  if (
    disposed ||
    route.path !== '/agents/chat' ||
    origin !== store.currentSessionId ||
    sequence !== desktopPromptSeq.value ||
    composeHold.value !== prompt ||
    prompt.text !== text ||
    prompt.imagePath !== imagePath
  )
    return
  await submitCompose(prompt, text.trim(), true)
}

async function submitCompose(prompt: DesktopPrompt, text: string, automatic: boolean) {
  const selectedId = agentHubStore.selectedEngineId
  const current = agentHubStore.engines.find(item => item.id === selectedId)
  function hold(notice: string) {
    composeHold.value = prompt
    composeNotice.value = notice
    inputText.value = text
    autoResize()
    nextTick(() => inputRef.value?.focus())
  }
  if (store.isLoading) return hold(t('desktop.chat.compose.busy'))
  if (store.draftAttachments.length) return hold(t('desktop.chat.compose.otherImages'))
  if (!current) return hold(t('desktop.chat.compose.engineUnavailable', { engine: selectedId }))
  if (automatic && prompt.engine && prompt.engine !== selectedId) {
    const requested = agentHubStore.engines.find(item => item.id === prompt.engine)
    return hold(
      t('desktop.chat.compose.engineMismatch', {
        engine: requested?.name ?? prompt.engine,
        current: current.name,
      })
    )
  }
  if (prompt.workspace && !['codex', 'claude-code'].includes(current.agentId)) {
    return hold(t('desktop.chat.compose.noWorkspace'))
  }
  if (current.tier !== 'builtin') {
    if (prompt.imagePath && !driverFor(current)?.capabilities.images)
      return hold(t('desktop.chat.compose.imageUnsupported'))
    if (current.installation?.status === 'needs_auth')
      return hold(t('desktop.chat.compose.needsAuth'))
  }
  advanceCompose()
  autoResize()
  let destination = store.currentSessionId
  try {
    await store.sendMessage(text, prompt.workspace, { imagePath: prompt.imagePath }, id => {
      destination = id
    })
    if (destination === store.currentSessionId) scrollToBottom()
  } catch (e) {
    store.holdPrompt(destination, { ...prompt, text }, e instanceof Error ? e.message : String(e))
    if (destination === store.currentSessionId) nextTick(autoResize)
  }
}

watch([() => route.query.compose, desktopPromptSeq], () => {
  void maybeConsumeCompose()
})

function handleKeydown(event: KeyboardEvent) {
  // When the slash-command palette is open, keys drive the list (keyboard-first).
  if (showCommands.value && filteredCommands.value.length > 0) {
    if (event.key === 'ArrowDown') {
      event.preventDefault()
      commandActiveIndex.value = (commandActiveIndex.value + 1) % filteredCommands.value.length
      return
    }
    if (event.key === 'ArrowUp') {
      event.preventDefault()
      commandActiveIndex.value =
        (commandActiveIndex.value - 1 + filteredCommands.value.length) %
        filteredCommands.value.length
      return
    }
    if (event.key === 'Enter' && !event.shiftKey) {
      event.preventDefault()
      const cmd = filteredCommands.value[commandActiveIndex.value]
      if (cmd) handleCommandSelect(cmd)
      return
    }
    if (event.key === 'Escape') {
      event.preventDefault()
      showCommands.value = false
      return
    }
  }

  if (event.key === 'Enter' && !event.shiftKey) {
    event.preventDefault()
    handleSend()
  }
}

async function handleSend() {
  if (deletingCurrent.value || (store.isLoading && !store.runningHere)) return
  if (composeHold.value) {
    const text = inputText.value.trim()
    if (text) await submitCompose(composeHold.value, text, false)
    return
  }
  composeNotice.value = null
  if (
    isReportSchedule(inputText.value.trim()) &&
    !inputText.value.trimStart().startsWith('/agent')
  ) {
    openTaskCenter(inputText.value.trim())
    return
  }
  // 生成中：支持 steering 的引擎把输入作为插话注入，而不是开新一轮
  if (store.isLoading) {
    const steerText = inputText.value.trim()
    if (steerText && store.canSteer) {
      inputText.value = ''
      autoResize()
      await store.steerActiveEngine(steerText)
    }
    return
  }
  // 图片附件允许无文本直接发送
  if (!inputText.value.trim() && !store.draftAttachments.length) return

  const content = inputText.value.trim()

  if (content.startsWith('/agent')) {
    const desc = content.slice(6).trim() || 'Worker task'
    inputText.value = ''
    autoResize()
    // 提交即预检：引擎消失、登录失效、安装无效等在这里大声报告（见
    // submitPoolTask），不静默丢任务，也绝不改用其他安装或内置 Key。
    submitPoolTask(content, desc)
    scrollToBottom()
  } else {
    inputText.value = ''
    autoResize()
    let destination = store.currentSessionId
    const previousLast = store.currentSession?.messages.at(-1)
    try {
      await store.sendMessage(content, undefined, undefined, id => {
        destination = id
      })
      if (destination === store.currentSessionId) scrollToBottom()
    } catch (e) {
      console.error('Failed to send message:', e)
      // 发送前的失败（引擎已失效/未适配/会话创建失败）还没有 assistant 气泡
      // 承载错误，用系统消息大声报告，不静默丢消息；运行中的失败已有失败
      // 气泡，不重复报告。
      const session = store.sessions.find(item => item.id === destination)
      if (destination !== null && !session) return
      const last = session?.messages.at(-1)
      const bubbleReported = last !== previousLast && last?.role === 'assistant' && !!last.error
      const message = e instanceof Error ? e.message : String(e)
      if (!bubbleReported && session) {
        session.messages.push({ role: 'system', content: message })
      } else if (!session && destination === store.currentSessionId) {
        composeNotice.value = message
      }
      if (!store.drafts.has(destination)) {
        store.drafts.set(destination, content)
        if (destination === store.currentSessionId) nextTick(autoResize)
      }
    }
  }
}

function handleCopyMessage(content: string) {
  navigator.clipboard.writeText(content)
}

// ---------- /agent external-engine cwd prompt ----------
//
// The restricted discussion path requires an explicit absolute working
// directory supplied by the user (PA-07 / groupPolicy: 不默认读取系统工作
// 目录). The prompt opens only when the frozen engine is external; builtin
// background tasks never need it. The engine descriptor is frozen when the
// dialog opens and is what gets scheduled on confirm — a detector refresh
// that swaps the installation under the same "<agentId>@<host>" id while the
// dialog is up must not re-resolve the run onto another installation (A2
// 冻结执行者), and nothing here ever falls back to the builtin key.

const agentCwdInputRef = ref<HTMLInputElement | null>(null)
const agentCwdPrompt = reactive({
  show: false,
  engineId: '',
  engineName: '',
  /** Engine descriptor frozen at dialog open; the run target on confirm. */
  engine: null as EngineDescriptor | null,
  prompt: '',
  description: '',
  value: '',
  error: '',
})

function beginAgentCwdPrompt(prompt: string, description: string) {
  const engine = agentHubStore.selectedEngine
  if (engine.tier === 'builtin') return
  agentCwdPrompt.show = true
  agentCwdPrompt.engineId = engine.id
  agentCwdPrompt.engineName = engine.name
  agentCwdPrompt.engine = engine
  agentCwdPrompt.prompt = prompt
  agentCwdPrompt.description = description
  agentCwdPrompt.value = ''
  agentCwdPrompt.error = ''
  nextTick(() => agentCwdInputRef.value?.focus())
}

function cancelAgentCwdPrompt() {
  agentCwdPrompt.show = false
}

function confirmAgentCwdPrompt() {
  const cwd = agentCwdPrompt.value.trim()
  if (!isAbsoluteTaskCwd(cwd)) {
    agentCwdPrompt.error = t('agentPool.cwdInvalid')
    return
  }
  const engine = agentCwdPrompt.engine
  agentCwdPrompt.show = false
  agentCwdPrompt.error = ''
  if (!engine) return
  // Schedule the descriptor the dialog displayed — no re-resolution of the
  // live selection, so an install swap during the dialog cannot rewire the
  // run and the cwd stays bound to the engine it was confirmed for.
  submitPoolTask(agentCwdPrompt.prompt, agentCwdPrompt.description, cwd, engine)
}

/**
 * Freeze a background task through the agent store and surface the outcome.
 * Submit-time preflight failures (vanished engine, needs_auth, invalid
 * installation…) become a localized system message via the existing
 * agentPool.errors keys — loud, with no engine substitution and no doomed
 * queue entry.
 */
function submitPoolTask(
  prompt: string,
  description: string,
  cwd?: string,
  engine?: EngineDescriptor
) {
  try {
    const workerId = agentStore.runWithPool(prompt, description, cwd, engine)
    if (workerId === null) {
      // External engine: collect the absolute working directory before the
      // restricted discussion run may start — no silent fallback, no run.
      beginAgentCwdPrompt(prompt, description)
      return
    }
    // Surface the queued task and its executor immediately; the pool keeps
    // running when the user switches to another page.
    showWorkersPanel.value = true
    scrollToBottom()
  } catch (e) {
    console.error('Failed to run with pool:', e)
    const code = e instanceof StartTaskError ? e.code : 'run-failed'
    store.addMessage({ role: 'system', content: t(`agentPool.errors.${code}`) })
  }
}

function handleRegenerate() {
  if (store.isLoading || deletingCurrent.value) return
  if (!store.currentSession || store.currentSession.messages.length < 2) return

  const lastUserMessage = [...store.currentSession.messages].reverse().find(m => m.role === 'user')

  if (lastUserMessage) {
    // 保留原回答与持久化历史一致。预检失败时只在原会话提示。
    const session = store.currentSession
    const before = session.messages.length
    store.sendMessage(lastUserMessage.content).catch((e: unknown) => {
      console.error('Failed to resend message:', e)
      if (session.messages.length === before) {
        notices.value.set(session.id, e instanceof Error ? e.message : String(e))
      }
    })
  }
}

// Scroll handling
function handleScroll() {
  if (!messagesContainer.value) return
  const { scrollTop, scrollHeight, clientHeight } = messagesContainer.value
  showScrollButton.value = scrollHeight - scrollTop - clientHeight > 200
}

function scrollToBottom() {
  nextTick(() => {
    if (messagesContainer.value) {
      messagesContainer.value.scrollTop = store.currentSession?.messages.length
        ? messagesContainer.value.scrollHeight
        : 0
    }
  })
}

function autoResize() {
  nextTick(() => {
    if (inputRef.value) {
      inputRef.value.style.height = 'auto'
      inputRef.value.style.height = `${Math.min(inputRef.value.scrollHeight, 200)}px`
    }
  })
}

// Watchers
watch(
  () => store.currentSession?.messages.length,
  () => {
    scrollToBottom()
  }
)

watch(
  () => store.streamingContent,
  () => {
    scrollToBottom()
  }
)

// 关闭弹出层：点击目标不在对应容器内时收起模型下拉/技能快捷菜单；Esc 同理
function onDocPointerDown(e: PointerEvent) {
  const target = e.target as Node
  if (showModelDropdown.value && !modelSelectorRef.value?.contains(target)) {
    showModelDropdown.value = false
  }
  if (showAttachmentMenu.value && !inputConsoleRef.value?.contains(target)) {
    showAttachmentMenu.value = false
  }
}

function onDocKeydown(e: KeyboardEvent) {
  if (e.key !== 'Escape') return
  if (showModelDropdown.value) showModelDropdown.value = false
  if (showAttachmentMenu.value) showAttachmentMenu.value = false
}

onUnmounted(() => {
  disposed = true
  document.removeEventListener('pointerdown', onDocPointerDown, true)
  document.removeEventListener('keydown', onDocKeydown, true)
})

onMounted(async () => {
  document.addEventListener('pointerdown', onDocPointerDown, true)
  document.addEventListener('keydown', onDocKeydown, true)
  skillsStore.loadConfig()
  toolStatsStore.loadStats()
  mcpClientStore.loadFromStorage()
  await Promise.all([
    modelsDevStore.fetchProviders(),
    providerConfigStore.loadConfiguredProviders(),
    store.loadSessions(),
    // Reload recovery: persisted task history merges back and previously
    // active tasks are marked interrupted (P1-03 恢复语义).
    poolStore.loadPersisted(),
  ])
  scrollToBottom()
  // compose=1：等基础数据加载完再消费一次性首页请求，保证校验与发送链完整。
  void maybeConsumeCompose()

  // Set up worker completion callback
  setOnWorkerCompleteCallback(worker => {
    const stateKey =
      worker.status === 'completed'
        ? 'agentPool.doneCompleted'
        : worker.status === 'stopped'
          ? 'agentPool.doneStopped'
          : 'agentPool.doneFailed'
    const reason =
      worker.errorCode && worker.errorCode !== 'run-failed' && worker.errorCode !== 'aborted'
        ? t(`agentPool.errors.${worker.errorCode}`)
        : worker.error || ''
    // A stopped run keeps whatever usable text it already produced (A06 部分
    // 结果); surface it with the stop notice so it is not lost in the panel.
    const partialText =
      worker.status === 'stopped' && worker.result?.trim() ? `\n\n${worker.result}` : ''
    store.addMessage({
      role: 'system',
      content:
        t('agentPool.doneMessage', {
          description: worker.description,
          state: t(stateKey),
          reason,
        }) + partialText,
    })
  })
})
</script>

<style src="./chat.css" scoped></style>

<!-- /agent working-directory prompt (scoped): overlay card matching the
     existing dialog language (dark scrim, elevated card, accent primary). -->
<style scoped>
.cwd-scrim {
  position: fixed;
  inset: 0;
  z-index: 10000;
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgba(0, 0, 0, 0.45);
  backdrop-filter: blur(2px);
}

.cwd-dialog {
  width: min(440px, calc(100vw - 48px));
  padding: 20px;
  background: var(--bg-elevated, var(--bg-terminal));
  border: 1px solid rgb(var(--accent-rgb) / 0.18);
  border-radius: 14px;
  box-shadow: 0 16px 48px rgba(0, 0, 0, 0.45);
}

.cwd-title {
  margin: 0 0 6px;
  font-size: 15px;
  font-weight: 650;
  color: var(--text);
}

.cwd-engine {
  margin: 0 0 10px;
  font-size: 12px;
  color: var(--accent);
}

.cwd-hint {
  margin: 0 0 12px;
  font-size: 12.5px;
  line-height: 1.5;
  color: var(--text-muted);
}

.cwd-input {
  width: 100%;
  box-sizing: border-box;
  padding: 9px 12px;
  font-family: 'JetBrains Mono', ui-monospace, monospace;
  font-size: 13px;
  color: var(--text);
  background: rgb(var(--ink-rgb) / 0.05);
  border: 1px solid rgb(var(--text-rgb) / 0.14);
  border-radius: 8px;
  outline: none;
}

.cwd-input:focus {
  border-color: rgb(var(--accent-rgb) / 0.55);
}

.cwd-error {
  margin: 8px 0 0;
  font-size: 12px;
  color: var(--danger);
}

.cwd-actions {
  display: flex;
  justify-content: flex-end;
  gap: 10px;
  margin-top: 16px;
}

.cwd-btn {
  padding: 7px 14px;
  font-size: 13px;
  color: var(--text);
  background: rgb(var(--ink-rgb) / 0.05);
  border: 1px solid rgb(var(--text-rgb) / 0.14);
  border-radius: 8px;
  cursor: pointer;
}

.cwd-btn:hover {
  border-color: rgb(var(--text-rgb) / 0.3);
}

.cwd-btn.primary {
  color: #fff;
  background: rgb(var(--accent-rgb) / 0.9);
  border-color: transparent;
}

.cwd-btn.primary:disabled {
  opacity: 0.45;
  cursor: not-allowed;
}
</style>

<!--
  Non-scoped: assistant answers are rendered via v-html, so their DOM does NOT
  receive the scoped data-v attribute. Markdown/code styling must therefore live
  in a global block (contained under .markdown-body, which only appears in chat).
-->
<style>
.markdown-body {
  font-family: var(--jedi-font-ui);
  font-size: 14.5px;
  line-height: 1.72;
  color: var(--text-muted);
  word-break: break-word;
}

.markdown-body > *:first-child {
  margin-top: 0;
}
.markdown-body > *:last-child {
  margin-bottom: 0;
}

.markdown-body p {
  margin: 0 0 12px;
}

.markdown-body h1,
.markdown-body h2,
.markdown-body h3,
.markdown-body h4 {
  margin: 22px 0 10px;
  line-height: 1.35;
  font-weight: 650;
  color: var(--text);
  letter-spacing: 0.2px;
}
.markdown-body h1 {
  font-size: 20px;
  padding-bottom: 7px;
  border-bottom: 1px solid rgb(var(--text-rgb) / 0.08);
}
.markdown-body h2 {
  font-size: 17px;
}
.markdown-body h3 {
  font-size: 15px;
}
.markdown-body h4 {
  font-size: 14px;
  color: var(--text-muted);
}

.markdown-body strong {
  font-weight: 700;
  color: var(--text);
}
.markdown-body em {
  font-style: italic;
}

.markdown-body a {
  color: var(--accent);
  text-decoration: none;
  border-bottom: 1px solid rgb(var(--accent-rgb) / 0.35);
}
.markdown-body a:hover {
  border-bottom-color: var(--accent);
}

/* Lists */
.markdown-body ul,
.markdown-body ol {
  margin: 10px 0 14px;
  padding-left: 22px;
}
.markdown-body li {
  margin: 5px 0;
  line-height: 1.65;
}
.markdown-body li::marker {
  color: var(--accent);
}
.markdown-body ul ul,
.markdown-body ol ol,
.markdown-body ul ol,
.markdown-body ol ul {
  margin: 5px 0;
}

/* Inline code */
.markdown-body :not(pre) > code {
  font-family: 'JetBrains Mono', ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 0.86em;
  padding: 2px 6px;
  border-radius: 6px;
  background: rgb(var(--accent-rgb) / 0.12);
  border: 1px solid rgb(var(--accent-rgb) / 0.18);
  color: var(--accent-hover);
  white-space: break-spaces;
}

/* Code blocks: a real card with contained horizontal scroll */
.markdown-body pre.hljs {
  position: relative;
  margin: 12px 0;
  padding: 34px 14px 14px;
  background: var(--bg-terminal);
  border: 1px solid rgb(var(--text-rgb) / 0.08);
  border-radius: 10px;
  overflow-x: auto;
  max-width: 100%;
}
.markdown-body pre.hljs code {
  display: block;
  font-family: 'JetBrains Mono', ui-monospace, SFMono-Regular, Menlo, monospace;
  font-size: 12.5px;
  line-height: 1.6;
  color: var(--text);
  background: transparent;
  border: 0;
  padding: 0;
  white-space: pre;
}

/* Code block top bar: language label (left) + copy button (right) */
.markdown-body pre.hljs > .code-lang {
  position: absolute;
  top: 9px;
  left: 13px;
  font-family: 'JetBrains Mono', monospace;
  font-size: 10px;
  letter-spacing: 0.6px;
  text-transform: uppercase;
  color: var(--text-subtle);
  pointer-events: none;
}
.markdown-body pre.hljs > .code-copy-btn {
  position: absolute;
  top: 6px;
  right: 8px;
  padding: 3px 10px;
  background:rgb(var(--ink-rgb) / 0.06);
  border: 1px solid rgb(var(--text-rgb) / 0.12);
  border-radius: 6px;
  color: var(--text-subtle);
  font-family: -apple-system, sans-serif;
  font-size: 11px;
  cursor: pointer;
  transition: all 0.15s ease;
}
.markdown-body pre.hljs > .code-copy-btn:hover {
  background: rgb(var(--accent-rgb) / 0.14);
  border-color: rgb(var(--accent-rgb) / 0.5);
  color: var(--accent);
}
.markdown-body pre.hljs > .code-copy-btn.copied {
  color: var(--success);
  border-color: rgb(var(--success-rgb) / 0.4);
}

.markdown-body blockquote {
  margin: 12px 0;
  padding: 6px 14px;
  border-left: 3px solid rgb(var(--accent-rgb) / 0.45);
  background: rgb(var(--accent-rgb) / 0.05);
  color: var(--text-subtle);
  border-radius: 0 8px 8px 0;
}

.markdown-body hr {
  margin: 18px 0;
  border: 0;
  border-top: 1px solid rgb(var(--text-rgb) / 0.08);
}

.markdown-body table {
  width: 100%;
  margin: 14px 0;
  border-collapse: collapse;
  font-size: 13px;
}
.markdown-body th,
.markdown-body td {
  padding: 8px 11px;
  border: 1px solid rgb(var(--text-rgb) / 0.1);
  text-align: left;
}
.markdown-body th {
  background:rgb(var(--ink-rgb) / 0.04);
  font-weight: 600;
  color: var(--bg-elevated);
}

/* highlight.js token palette (GitHub-dark-ish), scoped to chat code */
.markdown-body .hljs-comment,
.markdown-body .hljs-quote {
  color: var(--text-subtle);
  font-style: italic;
}
.markdown-body .hljs-keyword,
.markdown-body .hljs-selector-tag,
.markdown-body .hljs-built_in,
.markdown-body .hljs-name,
.markdown-body .hljs-tag {
  color: var(--danger);
}
.markdown-body .hljs-string,
.markdown-body .hljs-title,
.markdown-body .hljs-section,
.markdown-body .hljs-attribute,
.markdown-body .hljs-literal,
.markdown-body .hljs-template-tag,
.markdown-body .hljs-template-variable,
.markdown-body .hljs-type,
.markdown-body .hljs-addition {
  color: var(--accent);
}
.markdown-body .hljs-number,
.markdown-body .hljs-symbol,
.markdown-body .hljs-bullet,
.markdown-body .hljs-link {
  color: var(--accent);
}
.markdown-body .hljs-title.function_,
.markdown-body .hljs-function .hljs-title {
  color: var(--accent-2);
}
.markdown-body .hljs-attr,
.markdown-body .hljs-variable,
.markdown-body .hljs-meta {
  color: var(--warning);
}
.markdown-body .hljs-emphasis {
  font-style: italic;
}
.markdown-body .hljs-strong {
  font-weight: 700;
}
</style>
