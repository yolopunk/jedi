// Desktop handoff state shared across routes in the main window.
//
// Home 工作单（Home / Search / Space / 桌面问答）共享的模块级状态。
// 模块单例：同一窗口内所有消费者看到同一份数据；跨窗口（独立截图窗口）
// 不共享，openAsk 仅应在主窗口调用。
//
// 三块职责：
//  1) 桌面问答（Quick 卡片）：openAsk 在当前页面上方呈现待确认上下文；
//     用户显式发送才进入对话，任何页面加载都不会自动发送。
//  2) 一次性 compose prompt：只有显式发送才会暂存；聊天页在
//     /agents/chat?compose=1 上通过 consumeDesktopPrompt 取走一次。
//  3) 项目工作区：绑定一个真实目录（Space 页维护与校验），Home 的
//     个人/项目上下文与 Space 空间页共用；未绑定目录即没有项目，不伪造。

import { computed, ref } from 'vue'
import { useStorage } from '@/composables/useStorage'

/** 待确认的问答上下文（截图 / 摘录等），由各功能通过 openAsk 带入。 */
export interface DesktopAskContext {
  /** 上下文的来源标题，例如截图文件名或面板名。 */
  title: string
  /** 随上下文带入的文本说明（OCR 结果、日志摘录等）。 */
  text: string
  /** 本地截图路径；问答卡片据此渲染预览。 */
  imagePath?: string
}

/**
 * 显式发送后、由聊天页消费一次的 compose 内容。
 * text/imagePath/engine 为对齐聊天组的契约字段；workspace 是项目上下文
 * 绑定的目录，聊天页可选用它作为外部引擎的 cwd（未接入时忽略即可）。
 */
export interface DesktopPrompt {
  originSessionId?: string | null
  text: string
  imagePath?: string
  engine?: string
  workspace?: string
}

/** 路由跳转统一走懒加载的 router 实例，避免与视图模块形成初始化环。 */
async function navigate(path: string): Promise<void> {
  try {
    const { default: router } = await import('@/router')
    if (router.currentRoute.value.path !== path) {
      await router.push(path)
    }
  } catch {
    // 路由不可用（如非主窗口环境）时保留状态，等待用户手动进入 /home。
  }
}

/** compose=1 的聊天页地址；聊天组在该页消费一次性 prompt。 */
const CHAT_COMPOSE_PATH = '/agents/chat?compose=1'

// ---------------------------------------------------------------------------
// 桌面问答：待确认上下文（绝不自动发送）
// ---------------------------------------------------------------------------

/** 当前待确认的问答上下文；null 表示没有。问答卡片据此呈现。 */
export const pendingAsk = ref<DesktopAskContext | null>(null)

/**
 * 带入一条待确认的问答上下文，不改变当前页面。上下文只在问答卡片中
 * 呈现，需要用户显式点击发送；重复调用以最后一次为准。
 */
export function openAsk(context: DesktopAskContext): void {
  pendingAsk.value = {
    title: context.title,
    text: context.text,
    ...(context.imagePath ? { imagePath: context.imagePath } : {}),
  }
}

/** 取消待确认上下文（不发送、不暂存任何内容）。 */
export function dismissAsk(): void {
  pendingAsk.value = null
}

/**
 * 用户显式发送问答：把「问题 + 上下文」暂存为一次性 prompt 并跳转聊天页。
 * 只发送卡片明确选中的内容，绝不隐式带入项目目录。问题为空或没有待确认上下文时返回 false 且不做任何事。
 */
export function sendAsk(
  question: string,
  include: { image: boolean; excerpt: boolean },
  originSessionId?: string | null
): boolean {
  const ask = pendingAsk.value
  const text = question.trim()
  if (!ask || !text) return false
  const image = include.image ? ask.imagePath : undefined
  const excerpt = include.excerpt ? ask.text.trim() : ''
  stageDesktopPrompt({
    ...(originSessionId !== undefined ? { originSessionId } : {}),
    text: excerpt ? `${text}\n\n${excerpt}` : text,
    ...(image ? { imagePath: image } : {}),
  })
  pendingAsk.value = null
  void navigate(CHAT_COMPOSE_PATH)
  return true
}

// ---------------------------------------------------------------------------
// 一次性 compose prompt：明确发送才存在，消费一次即清空
// ---------------------------------------------------------------------------

const pendingPrompts: DesktopPrompt[] = []
export const desktopPromptSeq = ref(0)

/** 暂存一次性 prompt；仅应由「用户显式发送」的路径调用。 */
export function stageDesktopPrompt(prompt: DesktopPrompt): void {
  pendingPrompts.push({ ...prompt })
  desktopPromptSeq.value++
}

/**
 * 按显式提交顺序逐条取走，队列为空时返回 undefined。
 */
export function consumeDesktopPrompt(): DesktopPrompt | undefined {
  return pendingPrompts.shift()
}

// ---------------------------------------------------------------------------
// 项目工作区：真实目录绑定（Space 页维护；未绑定即没有项目）
// ---------------------------------------------------------------------------

const WORKSPACE_KEY = 'desktop.project-dir'
export const projectDir = ref<string | null>(null)
let workspaceRestore: Promise<void> | undefined
let workspaceChosen = false

/** 启动时恢复已绑定的项目目录；存储不可用时保持未绑定。 */
export function initProjectWorkspace(): Promise<void> {
  if (workspaceChosen) return Promise.resolve()
  workspaceRestore ??= restoreProjectWorkspace()
  return workspaceRestore
}

async function restoreProjectWorkspace(): Promise<void> {
  try {
    const saved = await useStorage().getItem<string>(WORKSPACE_KEY)
    // A slow startup read must never undo a later binding or explicit removal.
    if (!workspaceChosen && typeof saved === 'string' && saved.trim()) {
      projectDir.value = saved.trim()
    }
  } catch {
    // 读不到持久化值时按未绑定处理，不猜测默认目录。
  }
}

/** 绑定或解除项目目录；null 即解除绑定。 */
export function setProjectDir(dir: string | null): void {
  workspaceChosen = true
  const clean = dir && dir.trim() ? dir.trim() : null
  projectDir.value = clean
  useStorage()
    .setItem(WORKSPACE_KEY, clean)
    .catch(() => {
      // 持久化失败时保留内存态，用户重试绑定即可。
    })
}

/** 项目名 = 目录末段（个人项目习惯上以目录名命名，不另行伪造）。 */
export const projectName = computed(() => {
  const dir = projectDir.value
  if (!dir) return ''
  const segments = dir.split(/[\\/]/).filter(Boolean)
  return segments.length ? segments[segments.length - 1] || '' : ''
})

// ---------------------------------------------------------------------------
// Home 跨页面状态：草稿与上下文选择（刷新即清，不入盘）
// ---------------------------------------------------------------------------

/** 首页编辑器草稿；切换页面不丢，应用刷新即清。 */
export const homeDraft = ref('')

/** Space「新对话」请求 Home 预选的上下文；Home 挂载时取走一次。 */
const pendingHomeContext = ref<'personal' | 'project' | null>(null)

export function requestHomeContext(context: 'personal' | 'project'): void {
  pendingHomeContext.value = context
}

export function takePendingHomeContext(): 'personal' | 'project' | null {
  const value = pendingHomeContext.value
  pendingHomeContext.value = null
  return value
}
