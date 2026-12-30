import { invoke } from '@tauri-apps/api/core'
import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import type { DesktopPrompt } from '@/agent/desktopAsk'
import type { AgentErrorKind } from '@/agent/hub/agentError'
import { AgentRunError, agentError } from '@/agent/hub/agentError'
import { driverFor } from '@/agent/hub/registry'
import type { DriverHandle } from '@/agent/hub/types'
import {
  type ChatContentPart,
  type ChatTurn,
  DEFAULT_STEP_LIMIT,
  distillTitle,
  summarizeUsage,
  summarizeValue,
} from '@/agent/runAgent'
import { withStatsHooks } from '@/agent/statsHooks'
import { toolRegistry } from '@/agent/tools/registry'
import { readImageDataUrl } from '@/api/screenshot'
import { loadSkill } from '@/skills/loader'
import { skillRegistry } from '@/skills/registry'
import { useAgentStore } from './agent'
import { useAgentHubStore } from './agentHub'
import { useAssistantPrefsStore } from './assistantPrefs'
import { useModelsDevStore } from './modelsDev'
import { useProviderConfigStore } from './providerConfig'
import { useToolsStore } from './tools'

// MCP Server 接口
export interface McpServer {
  id: string
  name: string
  description?: string
  enabled: boolean
  icon?: string
}

// 消息格式
export interface ChatMessage {
  role: 'system' | 'user' | 'assistant'
  content: string
  timestamp?: number
  isStreaming?: boolean
  error?: string
  metadata?: MessageMetadata
}

// 兼容旧组件的类型导出
export interface Message extends ChatMessage {}

// 会话格式
export interface Session {
  id: string
  title: string
  messages: ChatMessage[]
  provider: string
  model: string
  created_at: string
  updated_at: string
}

export interface AgentTraceDetail {
  id: string
  type: 'session' | 'step' | 'think' | 'reasoning' | 'tool' | 'answer' | 'finish' | 'error'
  status: 'running' | 'done' | 'error'
  title: string
  content?: string
  input?: unknown
  output?: unknown
  timestamp: number
  durationMs?: number
  stepIndex?: number
  toolName?: string
  toolCallId?: string
}

/** Lifecycle of one turn; every run ends in done / failed / stopped. */
export type AgentRunPhase = 'preparing' | 'submitted' | 'generating' | 'done' | 'failed' | 'stopped'

/** An external agent with no hook activity for this long is presumed stuck. */
const AGENT_IDLE_TIMEOUT_MS = 5 * 60 * 1000

export interface AgentRunMetadata {
  phase?: AgentRunPhase
  /** Classified failure (external agents); reason lives in message.error. */
  errorKind?: AgentErrorKind
  errorHint?: string
  /** Raw stderr tail / exit code for the expandable technical area. */
  errorDetail?: string
  provider: string
  model: string
  /** 本轮使用的 agent 引擎（agent hub，"builtin" 或 "<agent>@<host>"） */
  engine?: string
  /** 外部引擎的原生会话 id，跨重启恢复续接用 */
  nativeSessionId?: string
  startedAt: number
  completedAt?: number
  totalDurationMs?: number
  stepLimit: number
  enabledTools: string[]
  toolCount: number
  /** 本轮通过 / 技能名 强制加载的技能 */
  skillsUsed?: string[]
  finishReason?: string
  usage?: unknown
}

export interface MessageMetadata {
  reasoning?: string
  trace?: AgentTraceDetail[]
  toolCalls?: AgentTraceDetail[]
  finishReason?: string
  usage?: unknown
  run?: AgentRunMetadata
  /** 用户消息携带的图片附件（截图落盘路径），重启后从 metadata 恢复 */
  workspace?: string
  attachments?: string[]
}

// 预定义的MCP服务器
export const DEFAULT_MCP_SERVERS: McpServer[] = [
  {
    id: 'hosts',
    name: 'Hosts Manager',
    description: '管理系统Hosts文件',
    enabled: false,
    icon: 'mdi-dns',
  },
  {
    id: 'filesystem',
    name: 'Filesystem',
    description: '文件系统操作',
    enabled: false,
    icon: 'mdi-folder',
  },
  {
    id: 'browser',
    name: 'Browser',
    description: '网页浏览和搜索',
    enabled: false,
    icon: 'mdi-web',
  },
]

// ========== Trace id helper ==========

let traceCounter = 0

function nextTraceId(prefix: string): string {
  traceCounter += 1
  return `${prefix}-${Date.now()}-${traceCounter}`
}

// ========== /skill 斜杠调用 ==========

const SLASH_SKILL_RE = /^\/([a-z0-9][a-z0-9-]*)(?:\s|$)/

/**
 * 解析消息开头的 /技能名：命中已启用技能时，把 SKILL.md 正文包装为 system
 * 消息注入本轮对话（对齐 Claude Code 的 /skill 强制加载语义）。未命中返回
 * null，消息按普通文本处理。
 */
async function resolveSlashSkill(
  content: string
): Promise<{ name: string; turn: ChatTurn } | null> {
  const match = SLASH_SKILL_RE.exec(content.trim())
  if (!match) return null
  const name = match[1]
  const manifest = skillRegistry.get(name)
  if (!manifest || !manifest.enabled) return null
  try {
    const loaded = await loadSkill(name)
    return {
      name,
      turn: {
        role: 'system',
        content: `用户通过 /${name} 调用了技能。请阅读并遵循以下技能指令完成本轮任务：\n\n<skill name="${name}">\n${loaded.body}\n</skill>`,
      },
    }
  } catch (e) {
    console.error(`Failed to load skill ${name}:`, e)
    return null
  }
}

// ========== Store ==========

export const useAiChatStore = defineStore('aiChat', () => {
  // State
  const sessions = ref<Session[]>([])
  const currentSessionId = ref<string | null>(null)
  const drafts = ref(new Map<string | null, string>())
  const heldPrompts = ref(new Map<string | null, DesktopPrompt>())
  const queuedPrompts = ref(new Map<string | null, DesktopPrompt[]>())
  const composeNotices = ref(new Map<string | null, string>())

  function holdPrompt(owner: string | null, prompt: DesktopPrompt, notice: string): boolean {
    if (heldPrompts.value.has(owner)) {
      const waiting = queuedPrompts.value.get(owner) ?? []
      queuedPrompts.value.set(owner, [...waiting, prompt])
      return false
    }
    heldPrompts.value.set(owner, prompt)
    composeNotices.value.set(owner, notice)
    return true
  }

  function advancePrompt(owner: string | null, notice: string) {
    const queue = queuedPrompts.value.get(owner)
    const next = queue?.shift()
    if (!queue?.length) queuedPrompts.value.delete(owner)
    if (next) {
      heldPrompts.value.set(owner, next)
      composeNotices.value.set(owner, notice)
    } else {
      heldPrompts.value.delete(owner)
      composeNotices.value.delete(owner)
    }
  }
  const isLoading = ref(false)
  const activeSessionId = ref<string | null>(null)
  const deletingSessions = ref(new Set<string>())
  const runningHere = computed(
    () => isLoading.value && activeSessionId.value === currentSessionId.value
  )
  const error = ref<string | null>(null)
  const streamingContent = ref<string>('')

  // Abort controller of the in-flight run, if any; stopGeneration() aborts it.
  const activeRunAbort = ref<AbortController | null>(null)

  // In-flight run's driver handle: enables mid-run steering for engines that
  // support it (pi steer command / claude-code user message on stdin).
  const activeDriverHandle = ref<DriverHandle | null>(null)
  const canSteer = computed(
    () =>
      runningHere.value &&
      !activeRunAbort.value?.signal.aborted &&
      !!activeDriverHandle.value?.capabilities.steering &&
      !!activeDriverHandle.value.steer
  )

  /** 插话：注入一条 steering 消息到正在运行的引擎（不产生新气泡）。 */
  async function steerActiveEngine(text: string): Promise<void> {
    const clean = text.trim()
    if (!clean || !canSteer.value || !activeDriverHandle.value?.steer) return
    try {
      await activeDriverHandle.value.steer(clean)
    } catch (e) {
      console.warn('Steering failed:', e)
    }
  }

  // MCP State
  const enabledMcpServers = ref<string[]>([])
  const mcpServers = ref<McpServer[]>([...DEFAULT_MCP_SERVERS])

  // Tool-confirmation State: a FIFO queue of pending write/system tool
  // approvals. AI SDK executes the tool calls of one step in parallel, so
  // several confirmations can be requested at once — a single slot would let
  // the second request overwrite the first resolver and hang the whole run.
  // The chat view renders a card bound to the queue head and calls
  // resolveConfirmation() when the user clicks approve/deny.
  type ToolRequest = {
    toolId: string
    toolName: string
    risk: 'read' | 'write' | 'system'
    args: unknown
  }
  type SessionRequest = ToolRequest & { sessionId: string; engineName: string; requestId: number }
  let nextRequestId = 0
  const pendingConfirmation = ref<SessionRequest | null>(null)
  const confirmationQueue: {
    req: SessionRequest
    resolve: (approved: boolean) => void
  }[] = []

  function requestConfirmation(
    input: Omit<SessionRequest, 'requestId'>,
    signal: AbortSignal
  ): Promise<boolean> {
    if (signal.aborted || activeRunAbort.value?.signal !== signal) return Promise.resolve(false)
    // "始终允许"白名单命中的工具直接放行，不再弹卡。
    if (useToolsStore().isAlwaysAllowed(input.toolId)) return Promise.resolve(true)
    const req = { ...input, requestId: ++nextRequestId }
    return new Promise<boolean>(resolve => {
      confirmationQueue.push({ req, resolve })
      if (!pendingConfirmation.value) pendingConfirmation.value = req
    })
  }

  function resolveConfirmation(approved: boolean, requestId: number): void {
    const head = confirmationQueue[0]
    if (!head || head.req.requestId !== requestId || head.req.sessionId !== currentSessionId.value)
      return
    confirmationQueue.shift()
    head.resolve(approved)
    pendingConfirmation.value = confirmationQueue[0]?.req ?? null
  }

  function denyPendingConfirmations(): void {
    const pending = confirmationQueue.splice(0)
    pendingConfirmation.value = null
    for (const item of pending) item.resolve(false)
  }

  // Stores
  const providerConfigStore = useProviderConfigStore()
  const modelsDevStore = useModelsDevStore()
  const agentStore = useAgentStore()

  // 输入区待发送的图片附件（截图落盘路径），发送时并入用户消息
  const attachmentsBySession = ref(new Map<string | null, string[]>())
  // 汇总仅用于检查未发送附件，展示和提交必须使用当前会话的列表。
  const pendingAttachments = computed(() => [...attachmentsBySession.value.values()].flat())
  const draftAttachments = computed(
    () => attachmentsBySession.value.get(currentSessionId.value) ?? []
  )

  function addPendingAttachment(path: string): void {
    if (!draftAttachments.value.includes(path)) {
      attachmentsBySession.value.set(currentSessionId.value, [...draftAttachments.value, path])
    }
  }

  function removeAttachments(owner: string | null, paths: string[]): void {
    const remaining = attachmentsBySession.value.get(owner)?.filter(path => !paths.includes(path))
    if (remaining?.length) attachmentsBySession.value.set(owner, remaining)
    else attachmentsBySession.value.delete(owner)
  }

  function removePendingAttachment(path: string): void {
    removeAttachments(currentSessionId.value, [path])
  }

  /** 把带附件的用户消息还原为多模态分段；附件读取失败时跳过并告警。 */
  async function buildUserTurn(content: string, attachments?: string[]): Promise<ChatTurn> {
    if (!attachments?.length) return { role: 'user', content }
    const parts: ChatContentPart[] = []
    if (content.trim()) parts.push({ type: 'text', text: content })
    for (const path of attachments) {
      try {
        parts.push({ type: 'image', image: await readImageDataUrl(path) })
      } catch (e) {
        console.warn('Failed to load image attachment:', path, e)
      }
    }
    return parts.length ? { role: 'user', content: parts } : { role: 'user', content }
  }

  // Computed
  const currentSession = computed(
    () => sessions.value.find(s => s.id === currentSessionId.value) || null
  )

  // Normalize a session coming back from the SQLite store into the UI shape:
  // restore message timestamps and parse the persisted agent metadata JSON.
  function normalizeSession(raw: any): Session {
    const messages: ChatMessage[] = (raw.messages || []).map((m: any) => {
      let metadata: MessageMetadata | undefined
      if (m.metadata) {
        try {
          metadata = typeof m.metadata === 'string' ? JSON.parse(m.metadata) : m.metadata
        } catch {
          metadata = undefined
        }
      }
      return {
        role: m.role,
        content: m.content,
        timestamp: m.created_at ? Date.parse(m.created_at) : undefined,
        metadata,
      }
    })
    return {
      id: raw.id,
      title: raw.title,
      provider: raw.provider,
      model: raw.model,
      created_at: raw.created_at,
      updated_at: raw.updated_at,
      messages,
    }
  }

  // Actions
  let sessionsRevision = 0
  async function loadSessions() {
    if (isLoading.value) return
    const revision = ++sessionsRevision
    try {
      const raw = await invoke<any[]>('list_sessions')
      if (revision !== sessionsRevision) return
      sessions.value = raw.map(normalizeSession)
      error.value = null
    } catch (e) {
      if (revision !== sessionsRevision) return
      error.value = `加载会话失败: ${e}`
      console.error('Failed to load sessions:', e)
    }
  }

  async function createSession(
    title: string = '新对话',
    provider: string = 'openai',
    model: string = 'gpt-4o-mini',
    selectedAtStart = currentSessionId.value
  ) {
    try {
      const session = await invoke('create_session', {
        request: { title, provider, model },
      })
      sessionsRevision++
      sessions.value.unshift(session as Session)
      // 首次建会话后，空白输入区中等待确认的请求也需要一个可返回的入口。
      if (selectedAtStart === null && heldPrompts.value.has(null)) {
        const id = (session as Session).id
        const held = heldPrompts.value.get(null)
        const queued = queuedPrompts.value.get(null)
        const notice = composeNotices.value.get(null)
        if (held) heldPrompts.value.set(id, held)
        if (queued) queuedPrompts.value.set(id, queued)
        if (notice) composeNotices.value.set(id, notice)
        heldPrompts.value.delete(null)
        queuedPrompts.value.delete(null)
        composeNotices.value.delete(null)
      }
      if (currentSessionId.value === selectedAtStart)
        currentSessionId.value = (session as Session).id
      error.value = null
      return session as Session
    } catch (e) {
      error.value = `创建会话失败: ${e}`
      console.error('Failed to create session:', e)
      throw e
    }
  }

  // Titles we treat as "unnamed" and are free to overwrite with a distilled one.
  const DEFAULT_TITLES = new Set(['新对话', '新会话', 'New Chat', ''])

  /** Quick provisional title from the first user message (instant, no LLM). */
  function heuristicTitle(text: string): string {
    const oneLine = text.replace(/\s+/g, ' ').trim()
    return oneLine.slice(0, 18) || '新对话'
  }

  /** Rename a session locally and persist it (best-effort). */
  async function updateSessionTitle(sessionId: string, title: string) {
    const clean = title.trim()
    if (!clean) return
    const session = sessions.value.find(s => s.id === sessionId)
    if (session) session.title = clean
    try {
      await invoke('update_session_title', {
        request: { session_id: sessionId, title: clean },
      })
    } catch (e) {
      console.error('Failed to update session title:', e)
    }
  }

  async function deleteSession(sessionId: string) {
    if (sessionId === activeSessionId.value || deletingSessions.value.has(sessionId)) return
    deletingSessions.value.add(sessionId)
    try {
      await invoke('delete_session', { sessionId })
      drafts.value.delete(sessionId)
      attachmentsBySession.value.delete(sessionId)
      heldPrompts.value.delete(sessionId)
      queuedPrompts.value.delete(sessionId)
      composeNotices.value.delete(sessionId)
      sessionsRevision++
      sessions.value = sessions.value.filter(s => s.id !== sessionId)
      if (currentSessionId.value === sessionId) {
        currentSessionId.value = sessions.value[0]?.id || null
      }
      error.value = null
    } catch (e) {
      error.value = `删除会话失败: ${e}`
      console.error('Failed to delete session:', e)
      throw e
    } finally {
      deletingSessions.value.delete(sessionId)
    }
  }

  async function sendMessage(
    content: string,
    workspace?: string,
    fresh?: { imagePath?: string },
    onDestination?: (sessionId: string) => void
  ): Promise<void> {
    if (isLoading.value) throw new Error('A conversation is already running')
    const selectedAtStart = currentSessionId.value
    const original = fresh ? null : currentSession.value
    if (original && deletingSessions.value.has(original.id))
      throw new Error('Session deletion in progress')
    const attachments = fresh
      ? fresh.imagePath
        ? [fresh.imagePath]
        : []
      : [...draftAttachments.value]
    const provider = modelsDevStore.selectedProviderId || 'openai'
    const model = modelsDevStore.selectedModelId || 'gpt-4o-mini'
    const runStartedAt = Date.now()
    const stepLimit = DEFAULT_STEP_LIMIT

    // A01/A14 —— 首个 await 之前冻结本轮执行者：引擎与驱动只在这里决策一次，
    // 密钥门控、原生会话恢复和 run 记录共用同一执行者；输入期间改选只影响
    // 下一轮。绕开 selectedEngine（选择失效时会回落 builtin），按 id 在可选
    // 列表中核实。
    const agentHub = useAgentHubStore()
    const engine = agentHub.engines.find(e => e.id === agentHub.selectedEngineId)
    if (!engine) {
      throw new Error(
        `所选 Agent ${agentHub.selectedEngineId} 已不可用（安装消失或宿主下线），本轮未发送。请重新选择 Agent；改选只影响下一轮。`
      )
    }
    const engineName = engine.tier === 'builtin' ? 'Jedi' : engine.name
    const engineDriver = engine.tier === 'builtin' ? null : driverFor(engine)
    if (engine.tier !== 'builtin' && !engineDriver) {
      throw new Error(`${engine.name} 暂未适配，无法在 Jedi 中调用。请选择其他 Agent。`)
    }
    // Key gate on the SAME frozen executor: external engines with their own
    // auth must not be blocked by — or even query — an unconfigured Jedi keyring.
    const needsJediKey = engineDriver ? engineDriver.capabilities.usesJediKey !== false : true
    // A14 —— 绑定值在首 await 前取不可变快照。`engine.installation` 是共享的
    // 可变引用，检测刷新或注入改动会在原对象上换 exe / 换 spawn / 撤销登录；
    // 启动前只能对照这组原始值（host / agentId / exe / status + spawn 的
    // kind / exe / distro），逐字段比较，而不是序列化或引用同一性。
    const installation = engine.installation
    const frozen = {
      status: installation?.status,
      host: installation?.host,
      agentId: installation?.agentId,
      exe: installation?.exe,
      spawnKind: installation?.spawn?.kind,
      spawnExe: installation?.spawn?.exe,
      spawnDistro: installation?.spawn?.distro,
    }

    // 占住运行槽再进入首个 await：发送中的重复回车走 steering 分支，不再与
    // store 抢建会话；此后的失败统一由 try/finally 复位。
    sessionsRevision++
    activeSessionId.value = original?.id ?? null
    isLoading.value = true
    streamingContent.value = ''
    error.value = null
    const abortController = new AbortController()
    activeRunAbort.value = abortController

    // /技能名 强制加载：命中已启用技能时正文注入本轮上下文
    const slashSkill = await resolveSlashSkill(content)

    // Resolve the destination once. Switching tabs during skill lookup must never redirect a turn.
    let session = original
    if (!session) {
      try {
        const created = await createSession('新对话', provider, model, selectedAtStart)
        session = sessions.value.find(item => item.id === created.id) ?? null
        if (!session) throw new Error('Conversation no longer available')
        activeSessionId.value = session.id
        onDestination?.(session.id)
      } catch (e) {
        isLoading.value = false
        activeSessionId.value = null
        activeRunAbort.value = null
        throw e
      }
    }
    const cwd =
      session.messages.find(message => message.metadata?.workspace)?.metadata?.workspace ??
      workspace
    const prefs = useAssistantPrefsStore()
    const replyStyle = prefs.enabled ? prefs.memo.trim() : ''
    // Only auto-name a session whose title is still the placeholder.
    const shouldAutoTitle = DEFAULT_TITLES.has(session.title)
    const userMessage: ChatMessage = {
      role: 'user',
      content,
      timestamp: Date.now(),
      metadata:
        attachments.length || workspace
          ? { ...(workspace ? { workspace } : {}), ...(attachments.length ? { attachments } : {}) }
          : undefined,
    }
    // Desktop handoffs own only the explicitly selected image. Preserve any other draft.
    if (!fresh) removeAttachments(selectedAtStart, attachments)
    const assistantDraft: ChatMessage = {
      role: 'assistant',
      content: '',
      timestamp: Date.now(),
      isStreaming: true,
      metadata: {
        reasoning: '',
        trace: [],
        toolCalls: [],
        run: {
          provider,
          model,
          startedAt: runStartedAt,
          phase: 'preparing',
          stepLimit,
          enabledTools: [],
          toolCount: 0,
        },
      },
    }

    session.messages.push(userMessage)
    session.messages.push(assistantDraft)
    // Vue wraps a pushed plain object in a reactive *proxy*; the local
    // `assistantDraft` still points at the raw target. Mutating the raw target's
    // `content` / `metadata` during streaming bypasses the proxy's set trap, so no
    // re-render is triggered and the bubble only updates once at the very end.
    // Re-bind to the stored proxy so every streaming mutation is reactive.
    const assistantMessage = session.messages[session.messages.length - 1]

    agentStore.reset()
    agentStore.setStatus('planning')
    let planTrace: AgentTraceDetail | null = null
    let reasoningTrace: AgentTraceDetail | null = null
    let answerTrace: AgentTraceDetail | null = null
    let stepCounter = 0
    let currentStreamStepIndex = 1
    let lastReasoningTraceUpdateAt = 0
    const toolDecisionTraces = new Map<string, AgentTraceDetail>()
    const toolExecutionTraces = new Map<string, AgentTraceDetail[]>()

    const pushTrace = (entry: AgentTraceDetail) => {
      if (
        entry.stepIndex === undefined &&
        entry.type !== 'session' &&
        entry.type !== 'finish' &&
        entry.type !== 'error'
      ) {
        entry.stepIndex = currentStreamStepIndex
      }
      assistantMessage.metadata?.trace?.push(entry)
      if (entry.type === 'tool') {
        assistantMessage.metadata?.toolCalls?.push(entry)
      }
      return entry
    }

    const updateTrace = (entry: AgentTraceDetail, patch: Partial<AgentTraceDetail>) => {
      Object.assign(entry, patch)
    }

    const completeTrace = (entry: AgentTraceDetail, output?: unknown) => {
      entry.status = 'done'
      entry.output = output
      entry.durationMs = Date.now() - entry.timestamp
    }

    const failTrace = (entry: AgentTraceDetail, errorMessage: string) => {
      entry.status = 'error'
      entry.output = errorMessage
      entry.durationMs = Date.now() - entry.timestamp
    }

    try {
      await invoke('append_message', {
        request: {
          session_id: session.id,
          role: 'user',
          content,
          metadata: userMessage.metadata ? JSON.stringify(userMessage.metadata) : undefined,
        },
      })

      // Instant provisional title from the first message so the sidebar stops
      // showing "新会话"; refined into a distilled title once the answer lands.
      if (shouldAutoTitle) {
        void updateSessionTitle(session.id, heuristicTitle(content))
      }

      // Key lookup on the frozen executor only: the builtin engine queries the
      // Jedi keyring exactly once per turn; external engines never touch it.
      let apiKeyInfo: { key: string; endpoint?: string } | null = null
      if (needsJediKey) {
        apiKeyInfo = await providerConfigStore.getApiKey(provider)
        if (!apiKeyInfo) {
          throw new Error(`API key not configured for provider: ${provider}`)
        }
      }

      const enabledToolNames = toolRegistry.listEnabled().map(t => t.name)
      if (assistantMessage.metadata?.run) {
        assistantMessage.metadata.run.enabledTools = enabledToolNames
        if (slashSkill) assistantMessage.metadata.run.skillsUsed = [slashSkill.name]
      }

      pushTrace({
        id: nextTraceId('session'),
        type: 'session',
        status: 'done',
        title: 'Run initialized',
        content: `Provider ${provider} / Model ${model} / Step budget ${stepLimit}`,
        output: {
          provider,
          model,
          enabledTools: enabledToolNames,
          stepLimit,
        },
        timestamp: Date.now(),
        durationMs: 0,
      })

      // 斜杠技能加载在 trace 中留痕
      if (slashSkill) {
        pushTrace({
          id: nextTraceId('skill'),
          type: 'tool',
          status: 'done',
          title: `Skill loaded: /${slashSkill.name}`,
          content: `/${slashSkill.name} 的技能指令已注入本轮对话上下文。`,
          output: { skill: slashSkill.name },
          timestamp: Date.now(),
          durationMs: 0,
          toolName: slashSkill.name,
        })
      }

      // Correlate per-tool execution between runAgent's onToolStart / onToolEnd hooks.
      const toolStepMap = new Map<
        string,
        { traceEntry: AgentTraceDetail; step: ReturnType<typeof agentStore.startStep> }
      >()

      planTrace = pushTrace({
        id: nextTraceId('think'),
        type: 'think',
        status: 'running',
        title: 'Planning',
        content: '理解问题、选择是否需要工具，并准备验证路径。',
        timestamp: Date.now(),
      })
      reasoningTrace = pushTrace({
        id: nextTraceId('reasoning'),
        type: 'reasoning',
        status: 'running',
        title: 'Reasoning summary stream',
        content: 'Waiting for model reasoning...',
        timestamp: Date.now(),
      })
      answerTrace = pushTrace({
        id: nextTraceId('answer'),
        type: 'answer',
        status: 'running',
        title: 'Drafting response',
        content: 'Streaming assistant response...',
        timestamp: Date.now(),
      })
      const planStep = agentStore.startStep('think', 'Planning response', content)

      // Convert messages to the shared executor format; 带图片附件的用户
      // 消息需要异步读取 data URL，多模态分段进入本轮上下文
      const aiMessages: ChatTurn[] = []
      for (const m of session.messages) {
        if (m.isStreaming) continue
        if (m.role === 'user' && m.metadata?.attachments?.length) {
          aiMessages.push(await buildUserTurn(m.content, m.metadata.attachments))
        } else {
          aiMessages.push({ role: m.role as ChatTurn['role'], content: m.content })
        }
      }
      // 斜杠技能正文注入本轮上下文头部
      if (replyStyle && !engineDriver)
        aiMessages.unshift({ role: 'system', content: 'Reply style preference: ' + replyStyle })
      if (slashSkill) aiMessages.unshift(slashSkill.turn)

      let planCompleted = false
      let streamingHasText = false
      const ensurePlanCompleted = (summary: string) => {
        if (!planCompleted) {
          agentStore.completeStep(planStep, summary)
          completeTrace(planTrace!, summary)
          planCompleted = true
        }
      }

      // Drive the run through the shared executor; routing was frozen before
      // the first await (A01/A14) and reused by the key gate, session restore
      // and records below.
      if (assistantMessage.metadata?.run) {
        assistantMessage.metadata.run.engine = engine.id
        // The actual model is only known once the agent reports it (onModel).
        if (engineDriver) assistantMessage.metadata.run.model = ''
      }
      // Recover the external engine's native session id from the persisted
      // run metadata so resume survives app restarts (docs §10 遗留收口).
      const lastNativeSessionId = session.messages
        .slice()
        .reverse()
        .filter(m => m.metadata?.run?.engine === engine.id)
        .map(m => m.metadata?.run?.nativeSessionId)
        .find(id => !!id)
      const runSpec = {
        provider,
        model,
        apiKey: apiKeyInfo?.key ?? '',
        endpoint: apiKeyInfo?.endpoint,
        messages: aiMessages,
        sessionId: session.id,
        stepLimit,
        confirmTool: (req: ToolRequest) =>
          requestConfirmation(
            { ...req, engineName, sessionId: session.id },
            abortController.signal
          ),
        signal: abortController.signal,
        // External drivers resolve their spawn target from the engine.
        engine,
        ...(engineDriver && cwd ? { cwd } : {}),
        nativeSessionId: lastNativeSessionId,
      }
      // Route through the driver registry (agent hub): the builtin driver
      // wraps the same runAgent executor, external engines translate their
      // native protocol into the identical hooks.
      const activeDriver = engineDriver ?? driverFor(agentHub.builtinEngine)!
      const setPhase = (phase: AgentRunPhase) => {
        if (assistantMessage.metadata?.run) assistantMessage.metadata.run.phase = phase
      }
      // Idle watchdog for external agents: any hook event counts as activity.
      let lastActivityAt = Date.now()
      const touch = () => {
        lastActivityAt = Date.now()
      }
      const driverHooks = withStatsHooks({
        onModel: model => {
          if (assistantMessage.metadata?.run) assistantMessage.metadata.run.model = model
        },
        onToolStart: ({ toolId, toolName, toolDescription, args, startedAt }) => {
          const relatedDecisionTrace = [...toolDecisionTraces.values()]
            .reverse()
            .find(trace => trace.toolName === toolName && trace.status === 'running')
          const traceEntry = pushTrace({
            id: `${toolId}-${startedAt}`,
            type: 'tool',
            status: 'running',
            title: `Executing ${toolName}`,
            content: `Executing ${toolName}. ${toolDescription}`,
            input: args,
            timestamp: startedAt,
            toolName,
            toolCallId: relatedDecisionTrace?.toolCallId,
          })
          if (relatedDecisionTrace?.toolCallId) {
            const traces = toolExecutionTraces.get(relatedDecisionTrace.toolCallId) || []
            traces.push(traceEntry)
            toolExecutionTraces.set(relatedDecisionTrace.toolCallId, traces)
          }
          const step = agentStore.startStep(
            'tool',
            `Calling ${toolName}`,
            summarizeValue(args, 600)
          )
          toolStepMap.set(`${toolId}-${startedAt}`, { traceEntry, step })
          agentStore.setStatus('executing')
          if (assistantMessage.metadata?.run) {
            assistantMessage.metadata.run.toolCount += 1
          }
        },
        onToolEnd: ({ toolId, startedAt, output, error: toolError }) => {
          const rec = toolStepMap.get(`${toolId}-${startedAt}`)
          if (!rec) return
          if (toolError) {
            failTrace(rec.traceEntry, toolError)
            agentStore.failStep(rec.step, toolError)
          } else {
            completeTrace(rec.traceEntry, output)
            agentStore.completeStep(rec.step, summarizeValue(output, 1000))
          }
        },
        onStepFinish: ({
          stepNumber,
          finishReason,
          usage,
          stepKind,
          stepText,
          toolCalls,
          toolResults,
          text,
        }) => {
          stepCounter += 1
          assistantMessage.metadata!.finishReason = finishReason
          assistantMessage.metadata!.usage = usage
          if (assistantMessage.metadata?.run) {
            assistantMessage.metadata.run.finishReason = finishReason
            assistantMessage.metadata.run.usage = usage
          }
          if (stepText) {
            assistantMessage.content = stepText
            if (!streamingHasText) {
              streamingContent.value = stepText
            }
          }
          pushTrace({
            id: nextTraceId('step'),
            type: 'step',
            status: 'done',
            title: `LLM step ${stepCounter}`,
            content: `Step ${stepCounter} finished as ${stepKind} with ${finishReason}.`,
            output: {
              type: stepKind,
              finishReason,
              usage,
              usageSummary: summarizeUsage(usage),
              toolCalls,
              toolResults,
              text,
            },
            timestamp: Date.now(),
            stepIndex: currentStreamStepIndex,
          })
          currentStreamStepIndex = stepNumber + 2
        },
        onTextDelta: ({ fullContent }) => {
          setPhase('generating')
          streamingHasText = true
          streamingContent.value = fullContent
          assistantMessage.content = fullContent
          updateTrace(answerTrace!, {
            content: fullContent
              ? `Streaming ${fullContent.length} chars of assistant output.`
              : 'Streaming assistant response...',
          })
        },
        onReasoningDelta: ({ fullReasoning }) => {
          assistantMessage.metadata!.reasoning = fullReasoning
          const now = Date.now()
          if (
            now - lastReasoningTraceUpdateAt > 250 ||
            fullReasoning.length < 240 ||
            fullReasoning.length % 320 < 40
          ) {
            updateTrace(reasoningTrace!, {
              content: summarizeValue(fullReasoning, 1400),
            })
            lastReasoningTraceUpdateAt = now
          }
          if (fullReasoning.trim()) {
            ensurePlanCompleted(summarizeValue(fullReasoning, 800))
          }
        },
        onToolCall: ({ toolName, toolCallId, input }) => {
          const decisionTrace = pushTrace({
            id: nextTraceId('tool-call'),
            type: 'tool',
            status: 'running',
            title: `Tool requested: ${toolName}`,
            content: `Model selected ${toolName} for verification.`,
            input,
            timestamp: Date.now(),
            toolName,
            toolCallId,
          })
          if (toolCallId) {
            toolDecisionTraces.set(toolCallId, decisionTrace)
          }
          ensurePlanCompleted('Selected a tool for verification.')
        },
        onToolResult: ({ toolName, toolCallId, output }) => {
          const decisionTrace = toolCallId ? toolDecisionTraces.get(toolCallId) : undefined
          if (decisionTrace?.status === 'running') {
            completeTrace(decisionTrace, output)
          }
          const executionTrace = toolCallId
            ? (toolExecutionTraces.get(toolCallId) || []).find(trace => trace.status === 'running')
            : undefined
          if (executionTrace?.status === 'running') {
            completeTrace(executionTrace, output)
          }
          pushTrace({
            id: nextTraceId('tool-result'),
            type: 'tool',
            status: 'done',
            title: `Tool result received: ${toolName}`,
            content: `Model received ${toolName} output and can continue reasoning.`,
            output,
            timestamp: Date.now(),
            toolName,
            toolCallId,
          })
        },
        onFinish: ({ finishReason }) => {
          assistantMessage.metadata!.finishReason = finishReason
          if (assistantMessage.metadata?.run) {
            assistantMessage.metadata.run.finishReason = finishReason
          }
        },
      })
      for (const key of Object.keys(driverHooks) as Array<keyof typeof driverHooks>) {
        const hook = driverHooks[key] as ((...args: any[]) => unknown) | undefined
        if (typeof hook === 'function') {
          ;(driverHooks as any)[key] = (...args: any[]) => {
            touch()
            return hook(...args)
          }
        }
      }
      // 启动前核实（A14）：取可选列表里当前的同 id 引擎，先按可用状态放行/
      // 拦截，再逐字段对照发送时冻结的绑定快照（host / agentId / exe /
      // status + spawn 的 kind / exe / distro）。检测刷新换装、登录失效或
      // 移除安装、乃至对原对象的就地改动，本轮都大声失败，绝不改换引擎或改
      // 用内置 Key；字段等值的新对象（刷新、键序不同）不受影响。
      const live = agentHub.engines.find(e => e.id === engine.id)
      if (!live) {
        throw agentError('not_found', engine.name, `engine ${engine.id} no longer selectable`)
      }
      if (engine.tier !== 'builtin') {
        const current = live.installation
        if (current?.status === 'needs_auth') {
          throw agentError('auth', engine.name, current.statusReason ?? undefined)
        }
        if (current?.status === 'invalid_path') {
          throw agentError('not_found', engine.name, current.statusReason ?? undefined)
        }
        const sameBinding =
          !!current &&
          current.status === frozen.status &&
          current.host === frozen.host &&
          current.agentId === frozen.agentId &&
          current.exe === frozen.exe &&
          current.spawn?.kind === frozen.spawnKind &&
          current.spawn?.exe === frozen.spawnExe &&
          current.spawn?.distro === frozen.spawnDistro
        if (!sameBinding) {
          throw agentError(
            'not_found',
            engine.name,
            `engine ${engine.id} installation changed mid-turn`
          )
        }
      }
      // 停止拦截（A01）：用户消息落盘期间点过停止时，abort 已经触发；在进入
      // 驱动前明确拦截，不再执行 driver.start，交由统一的停止终态收尾。
      if (abortController.signal.aborted) throw new Error('aborted')
      const driverHandle = await activeDriver.start(runSpec, driverHooks)
      setPhase('submitted')
      activeDriverHandle.value = driverHandle
      let watchdog: ReturnType<typeof setInterval> | undefined
      const stalled = engineDriver
        ? new Promise<never>((_, reject) => {
            watchdog = setInterval(() => {
              // Waiting on a tool confirmation is the user's time, not the agent's.
              if (confirmationQueue.length) touch()
              if (Date.now() - lastActivityAt < AGENT_IDLE_TIMEOUT_MS) return
              clearInterval(watchdog)
              driverHandle.abort?.()
              driverHandle.dispose?.()
              reject(
                agentError('timeout', engine.name, `no events for ${AGENT_IDLE_TIMEOUT_MS / 1000}s`)
              )
            }, 5000)
          })
        : null
      const runResult = await (stalled
        ? Promise.race([driverHandle.done, stalled]).finally(() => clearInterval(watchdog))
        : driverHandle.done)
      // Persist the native session id inside the run metadata (SQLite) so the
      // next turn — even after an app restart — resumes the same conversation.
      if (runResult.nativeSessionId && assistantMessage.metadata?.run) {
        assistantMessage.metadata.run.nativeSessionId = runResult.nativeSessionId
      }

      // Drivers may resolve with partial output after an abort.
      if (abortController.signal.aborted) throw new Error('aborted')
      setPhase('done')

      ensurePlanCompleted('Answered directly.')
      completeTrace(
        reasoningTrace!,
        summarizeValue(runResult.reasoning || 'No reasoning summary emitted.', 1400)
      )
      let fullContent = runResult.text
      if (!fullContent.trim()) {
        fullContent =
          '模型本轮没有返回可展示的文本内容。请在 Trace 中查看 finish reason、usage 和原始事件。'
      }
      completeTrace(
        answerTrace!,
        summarizeValue(fullContent || 'No final answer text emitted.', 1800)
      )

      assistantMessage.content = fullContent
      assistantMessage.isStreaming = false
      const runCompletedAt = Date.now()
      if (assistantMessage.metadata?.run) {
        assistantMessage.metadata.run.completedAt = runCompletedAt
        assistantMessage.metadata.run.totalDurationMs = runCompletedAt - runStartedAt
      }
      pushTrace({
        id: nextTraceId('finish'),
        type: 'finish',
        status: 'done',
        title: 'Completed',
        content: '已生成回答并完成本轮对话。',
        output: {
          finishReason: assistantMessage.metadata?.finishReason || 'unknown',
          usage: assistantMessage.metadata?.usage,
          totalDurationMs: assistantMessage.metadata?.run?.totalDurationMs,
          toolCount: assistantMessage.metadata?.run?.toolCount || 0,
        },
        timestamp: Date.now(),
        durationMs: runCompletedAt - runStartedAt,
      })
      agentStore.setStatus('done')

      // Persist to backend, including the agent run metadata (trace / usage /
      // reasoning) so it survives a restart.
      let metadataJson: string | undefined
      try {
        metadataJson = assistantMessage.metadata
          ? JSON.stringify(assistantMessage.metadata)
          : undefined
      } catch {
        metadataJson = undefined
      }
      await invoke('append_message', {
        request: {
          session_id: session.id,
          role: 'assistant',
          content: fullContent,
          metadata: metadataJson,
        },
      })

      // Distill a concise title from the first exchange. Best-effort and
      // non-blocking: the provisional heuristic title stays if this fails
      // (external engines without a Jedi key skip distillation).
      if (shouldAutoTitle && fullContent.trim() && apiKeyInfo) {
        void distillTitle({
          provider,
          model,
          apiKey: apiKeyInfo.key,
          endpoint: apiKeyInfo.endpoint,
          userMessage: content,
          assistantMessage: fullContent,
        })
          .then(title => {
            if (title) return updateSessionTitle(session.id, title)
          })
          .catch(e => console.warn('Session title distillation failed:', e))
      }
    } catch (e: any) {
      // User-initiated stop: keep whatever streamed so far instead of surfacing
      // the abort as an error, and record it in the trace.
      if (abortController.signal.aborted) {
        assistantMessage.isStreaming = false
        if (!assistantMessage.content.trim()) assistantMessage.content = '（已停止生成）'
        if (assistantMessage.metadata?.run) {
          assistantMessage.metadata.run.phase = 'stopped'
          assistantMessage.metadata.run.completedAt = Date.now()
          assistantMessage.metadata.run.totalDurationMs =
            assistantMessage.metadata.run.completedAt - runStartedAt
        }
        pushTrace({
          id: nextTraceId('finish'),
          type: 'finish',
          status: 'done',
          title: 'Stopped by user',
          content: 'Generation stopped before completion; partial output kept.',
          timestamp: Date.now(),
          durationMs: Date.now() - runStartedAt,
        })
        agentStore.setStatus('done')
        try {
          const metadataJson = assistantMessage.metadata
            ? JSON.stringify(assistantMessage.metadata)
            : undefined
          await invoke('append_message', {
            request: {
              session_id: session.id,
              role: 'assistant',
              content: assistantMessage.content,
              metadata: metadataJson,
            },
          })
        } catch {}
        return
      }
      error.value = `发送消息失败: ${e}`
      console.error('Failed to send message:', e)
      assistantMessage.isStreaming = false
      assistantMessage.error = e instanceof Error ? e.message : String(e)
      const failureText = `发送消息失败：${assistantMessage.error}`
      assistantMessage.content = assistantMessage.content.trim()
        ? `${assistantMessage.content}\n\n${failureText}`
        : failureText
      if (assistantMessage.metadata?.run) {
        assistantMessage.metadata.run.phase = 'failed'
        if (e instanceof AgentRunError) {
          assistantMessage.metadata.run.errorKind = e.kind
          assistantMessage.metadata.run.errorHint = e.hint
          assistantMessage.metadata.run.errorDetail = e.detail
        }
      }
      if (planTrace?.status === 'running') {
        failTrace(planTrace, assistantMessage.error)
      }
      if (reasoningTrace?.status === 'running') {
        failTrace(reasoningTrace, assistantMessage.error)
      }
      if (answerTrace?.status === 'running') {
        failTrace(answerTrace, assistantMessage.error)
      }
      if (assistantMessage.metadata?.run) {
        assistantMessage.metadata.run.completedAt = Date.now()
        assistantMessage.metadata.run.totalDurationMs =
          assistantMessage.metadata.run.completedAt - runStartedAt
      }
      pushTrace({
        id: nextTraceId('error'),
        type: 'error',
        status: 'error',
        title: 'Error',
        content: assistantMessage.error,
        timestamp: Date.now(),
        durationMs: Date.now() - runStartedAt,
      })
      agentStore.setStatus('error')
      // Persist the failed turn so the real error is visible in history (and the DB).
      try {
        await invoke('append_message', {
          request: {
            session_id: session.id,
            role: 'assistant',
            content: assistantMessage.content,
            metadata: assistantMessage.metadata
              ? JSON.stringify(assistantMessage.metadata)
              : undefined,
          },
        })
      } catch {}
      throw e
    } finally {
      isLoading.value = false
      activeSessionId.value = null
      streamingContent.value = ''
      activeRunAbort.value = null
      activeDriverHandle.value = null
      // If the run ended (error/abort) while confirmations were still pending,
      // resolve every queued one as denied so no promise is left dangling.
      denyPendingConfirmations()
    }
  }

  /** Abort the in-flight generation run, keeping partial output. */
  function stopGeneration() {
    activeRunAbort.value?.abort()
    // 驱动可能正等待确认结果，不能等到驱动退出才释放队列。
    denyPendingConfirmations()
  }

  // Toggle MCP server
  function toggleMcpServer(serverId: string) {
    const server = mcpServers.value.find(s => s.id === serverId)
    if (server) {
      server.enabled = !server.enabled
      if (server.enabled) {
        if (!enabledMcpServers.value.includes(serverId)) {
          enabledMcpServers.value.push(serverId)
        }
      } else {
        enabledMcpServers.value = enabledMcpServers.value.filter(id => id !== serverId)
      }
    }
  }

  // Load settings from localStorage
  function loadSettings() {
    try {
      const saved = localStorage.getItem('chat-settings')
      if (saved) {
        const settings = JSON.parse(saved)
        if (settings.enabledMcpServers) enabledMcpServers.value = settings.enabledMcpServers

        // Sync MCP server enabled states
        mcpServers.value.forEach(server => {
          server.enabled = enabledMcpServers.value.includes(server.id)
        })
      }
    } catch (e) {
      console.error('Failed to load AI chat settings:', e)
    }
  }

  // Add a message to the current session
  function addMessage(message: ChatMessage) {
    if (currentSession.value) {
      currentSession.value.messages.push(message)
    }
  }

  // Save settings to localStorage
  function saveSettings() {
    try {
      const settings = {
        enabledMcpServers: enabledMcpServers.value,
      }
      localStorage.setItem('chat-settings', JSON.stringify(settings))
    } catch (e) {
      console.error('Failed to save AI chat settings:', e)
    }
  }

  return {
    // State
    drafts,
    heldPrompts,
    queuedPrompts,
    holdPrompt,
    advancePrompt,
    composeNotices,
    draftAttachments,
    sessions,
    currentSessionId,
    activeSessionId,
    runningHere,
    deletingSessions,
    isLoading,
    error,
    streamingContent,
    enabledMcpServers,
    mcpServers,
    pendingConfirmation,

    // Computed
    currentSession,

    // Image attachments (screenshot -> chat)
    pendingAttachments,
    addPendingAttachment,
    removePendingAttachment,

    // Actions
    resolveConfirmation,
    loadSessions,
    createSession,
    deleteSession,
    updateSessionTitle,
    sendMessage,
    stopGeneration,
    steerActiveEngine,
    canSteer,
    activeDriverHandle,
    toggleMcpServer,
    loadSettings,
    saveSettings,
    addMessage,
  }
})
