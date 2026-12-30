// src/components/personal/activity.ts
//
// Home / Search / Space 共用的真实自动化数据读取：计划与任务运行
// 均来自 personal_tasks 后端；会话摘要来自 aiChat store（list_sessions）。
// 后端不可用（如非 Tauri 环境）时返回空集与原因，不伪造数据。

import MarkdownIt from 'markdown-it'
import { type PlanView, personalTasks, type Run, type TaskList } from '@/api/personalTasks'
import type { Session } from '@/stores/aiChat'

export interface TaskActivity {
  plans: PlanView[]
  runs: Run[]
}

export interface ActivityResult {
  data: TaskActivity | null
  error: string | null
}

/** 原生任务队列以秒为单位，页面与会话统一按毫秒排序。 */
export function runTime(run: Run): number {
  return (run.finishedAt ?? run.due) * 1000
}

export function planTime(plan: PlanView): number {
  return (plan.nextDue ?? 0) * 1000
}

/** 读取计划与运行记录；失败时返回 null 与原因，由页面呈现空态。 */
export async function loadTaskActivity(): Promise<ActivityResult> {
  try {
    const list = await personalTasks<TaskList>({ op: 'list' })
    const runs = [...(list.runs ?? [])].sort((a, b) => runTime(b) - runTime(a))
    return { data: { plans: list.plans ?? [], runs }, error: null }
  } catch (e: unknown) {
    const message = e instanceof Error ? e.message : String(e)
    return { data: null, error: message }
  }
}

/** 会话用于展示的时间（ISO 字符串），无效时回退为 0。 */
export function sessionTime(session: Session): number {
  const parsed = Date.parse(session.updated_at)
  return Number.isNaN(parsed) ? 0 : parsed
}

/** 按最近更新排序的会话列表（原 store 顺序不保证按时间）。 */
export function recentSessions(sessions: Session[], limit: number): Session[] {
  return [...sessions].sort((a, b) => sessionTime(b) - sessionTime(a)).slice(0, limit)
}

const markdown = new MarkdownIt({ html: false })

// 只解析预览开头。搜索仍使用完整消息，包括链接目标和表格中的值。
function previewText(source: string): string {
  const blocks: string[] = []
  for (const token of markdown.parse(source.slice(0, 2048), {})) {
    if (token.type === 'table_open' && blocks.length) break
    if (token.type === 'fence' || token.type === 'code_block') blocks.push(token.content)
    if (token.type !== 'inline') continue
    const text = (token.children ?? [])
      .map(part => {
        if (part.type === 'softbreak' || part.type === 'hardbreak') return ' '
        if (part.type === 'text' || part.type === 'code_inline' || part.type === 'image') {
          return part.content
        }
        return ''
      })
      .join('')
    if (text.trim()) blocks.push(text)
  }
  return blocks.join(' ').replace(/\s+/g, ' ').trim()
}

export function sessionSnippet(session: Session): { detail: string; searchable: string } {
  const messages = session.messages ?? []
  for (let i = messages.length - 1; i >= 0; i -= 1) {
    const message = messages[i]
    if (!message || (message.role !== 'assistant' && message.role !== 'user')) continue
    const content: unknown = message.content
    let source = typeof content === 'string' ? content : ''
    if (Array.isArray(content)) {
      source = content
        .map(part =>
          part && typeof part === 'object' && 'text' in part && typeof part.text === 'string'
            ? part.text
            : ''
        )
        .join(' ')
    }
    const searchable = source.replace(/\s+/g, ' ').trim()
    if (!searchable) continue
    const detail = message.role === 'assistant' ? previewText(source.trim()) : searchable
    return { detail: Array.from(detail.slice(0, 320)).slice(0, 160).join(''), searchable }
  }
  return { detail: '', searchable: '' }
}

/** 运行时间/计划时间的统一短格式：今天 HH:mm，昨天标记，更早 MM-DD。 */
export function formatItemTime(
  timestamp: number,
  now = Date.now()
): {
  kind: 'time' | 'yesterday' | 'date'
  text: string
} {
  if (!Number.isFinite(timestamp) || timestamp <= 0) {
    return { kind: 'date', text: '' }
  }
  const date = new Date(timestamp)
  const pad = (value: number) => String(value).padStart(2, '0')
  const clock = `${pad(date.getHours())}:${pad(date.getMinutes())}`
  const startOfDay = (value: number) => {
    const d = new Date(value)
    d.setHours(0, 0, 0, 0)
    return d.getTime()
  }
  const dayOffset = Math.round((startOfDay(now) - startOfDay(timestamp)) / 86_400_000)
  if (dayOffset === 0) return { kind: 'time', text: clock }
  if (dayOffset === 1) return { kind: 'yesterday', text: clock }
  return { kind: 'date', text: `${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${clock}` }
}

/** 一条自动化规则的展示要素；文案由视图用现有 automation.* 命名空间翻译。 */
export interface RuleSummary {
  /** automation.kind.* 的键尾（once/daily/weekdays/weekly）。 */
  kindKey: string
  time: string
  /** weekly 规则的星期（1..7，Mon..Sun），其余规则为空。 */
  weekday: number | null
  /** once 规则的日期（YYYY-MM-DD），其余规则为空。 */
  date: string | null
}

/** 把自动化规则拆成展示要素；不在这里硬编码任何语言。 */
export function ruleSummary(rule: {
  kind: PlanView['rule']['kind']
  time: string
  date: string | null
  weekdays: number[]
}): RuleSummary {
  return {
    kindKey: rule.kind,
    time: rule.time,
    weekday: rule.kind === 'weekly' ? (rule.weekdays[0] ?? null) : null,
    date: rule.kind === 'once' ? rule.date : null,
  }
}
