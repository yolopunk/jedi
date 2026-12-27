import { ref } from 'vue'
import { openTaskCenter, taskRevision } from './taskInbox.ts'

// personal-task-changed 事件负载：只含稳定 runId 与通知元数据，
// 绝不携带群名、报告正文或项目路径（A12/A13）。failed 是旧事件的布尔字段，
// 仅作无 kind 时的兜底。
export interface TaskNoticePayload {
  runId?: string
  notify?: boolean
  kind?: TaskNoticeKind
  failed?: boolean
}

export type TaskNoticeKind = 'done' | 'failed' | 'blocked' | ''

// 通知侧状态：App.vue 是 personal-task-changed 的唯一监听点，其余入口
// （snackbar、系统通知、任务中心）都经由本模块与 taskInbox 的稳定 runId 定位。
export const taskNoticeKind = ref<TaskNoticeKind>('')
// 最近一次弹出通知对应的运行：入口只凭稳定 runId 定位任务记录。
export const taskNoticeRunId = ref('')
export const taskNoticeVisible = ref(false)

export function noticeTextKey(kind: TaskNoticeKind): string {
  if (kind === 'failed') return 'taskInbox.failed'
  if (kind === 'blocked') return 'automation.noticeBlocked'
  return 'taskInbox.complete'
}

// 处理一条事件：任何事件都推进收件箱版本（消息线程据此刷新投递行）；
// 仅 notify 且带稳定 runId 的终态弹出提示，返回系统通知文案键（无则 null）。
export function applyTaskNotice(payload: TaskNoticePayload | null): string | null {
  taskRevision.value++
  const kind = normalizeKind(payload)
  if (!payload?.notify || !kind || !payload.runId) return null
  taskNoticeKind.value = kind
  taskNoticeRunId.value = payload.runId
  taskNoticeVisible.value = true
  return noticeTextKey(kind)
}

function normalizeKind(payload: TaskNoticePayload | null): TaskNoticeKind {
  if (payload?.kind === 'done' || payload?.kind === 'failed' || payload?.kind === 'blocked')
    return payload.kind
  if (!payload?.notify) return ''
  return payload.failed ? 'failed' : 'done'
}

// snackbar 的查看入口：打开产生该通知的那条运行记录并收起提示。
// 面板已打开时由 AutomationPanel 监听入口状态切换到目标运行（A12/PA-06）。
export function openNoticeRun() {
  openTaskCenter('', undefined, taskNoticeRunId.value)
  taskNoticeVisible.value = false
}
