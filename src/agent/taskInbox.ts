import { ref, shallowRef } from 'vue'
import type { Plan, Run } from '@/api/personalTasks'
import type { AgentGroup, AgentGroupMessage } from '@/types/agents'

// 意图识别统一在 taskDraft 实现（剥离引用行 + /schedule 或频率词与日报词），
// 这里仅保留原有导出名，聊天发送与自动化页共用同一份判定（P3-02）。
// 相对导入带 .ts 扩展名：离线回放由 node 直跑，缺扩展名会 ERR_MODULE_NOT_FOUND。
export { isReportSchedule } from './taskDraft.ts'

// Entries route to the /automation page through in-memory state only: no
// route params, URL or browser history. Notification payloads carry the stable
// run id — never a group name, report content or project path (A12/A13).
export interface TaskCenterEntry {
  text: string
  groupId?: string
  runId?: string
  planId?: string
}
export const taskCenter = shallowRef<TaskCenterEntry>()
// 每次入口进入都递增：runId 不变时（反复点击同一通知）页面也要重新聚焦一次。
export const taskCenterSeq = ref(0)
// 页面已消费的入口序号：/automation 与 /automation/new 互跳会重挂载页面，
// 已消费的入口不得在重挂载时再次生效（旧的指令草稿、聚焦目标都只生效一次）。
export const taskEntryConsumed = ref(0)
export const taskRevision = ref(0)

export function openTaskCenter(text = '', groupId?: string, runId?: string) {
  taskCenter.value = { text, groupId, runId }
  taskCenterSeq.value++
}

export function openTaskPlan(plan: Pick<Plan, 'id' | 'groupId'>) {
  taskCenter.value = { text: '', groupId: plan.groupId, planId: plan.id }
  taskCenterSeq.value++
}

// 自动化页读取一次入口并登记消费；消费即清空 taskCenter（App.vue 的入口桥
// 随之卸载）。序号未前进时返回 undefined，重挂载不会拿到过期入口。
export function consumeTaskCenter(): TaskCenterEntry | undefined {
  if (taskCenterSeq.value <= taskEntryConsumed.value) return undefined
  taskEntryConsumed.value = taskCenterSeq.value
  const entry = taskCenter.value
  taskCenter.value = undefined
  return entry
}

// 列表 → 编辑器载入既有计划的交接快照：编辑走 /automation/new 路由，页面
// 重挂载后凭这份内存快照恢复草稿，计划内容不进 URL（同 A12 约束）。
export const taskEditorPlan = shallowRef<Plan>()
export function openPlanEditor(plan: Plan) {
  taskEditorPlan.value = { ...plan, rule: { ...plan.rule, weekdays: [...plan.rule.weekdays] } }
}
export function takeTaskEditorPlan(): Plan | undefined {
  const plan = taskEditorPlan.value
  taskEditorPlan.value = undefined
  return plan
}

export type TimelineMessage = AgentGroupMessage & { delivery?: string }

// Reports are persisted by Rust independently of the editable chat snapshot.
// They enter a model context only when the user deliberately quotes one.
export function conversationRows(group: AgentGroup, runs: Run[]): TimelineMessage[] {
  const rows: TimelineMessage[] = [...group.messages].sort((a, b) => a.seq - b.seq)
  const seen = new Set<string>()
  for (const run of runs) {
    if (
      run.groupId !== group.id ||
      !run.delivered ||
      run.status !== 'completed' ||
      run.trigger === 'trial' ||
      !run.output ||
      seen.has(run.id)
    )
      continue
    seen.add(run.id)
    const author = group.members.find(member => member.id === run.memberId)
    rows.push({
      id: 'delivery-' + run.id,
      role: 'assistant',
      seq: rows.length + 1,
      authorId: run.memberId,
      // 已删除或禁用的成员仍保留原署名（成员为软删除）；记录彻底缺失时兜底
      // 用稳定成员 ID，不虚构执行者。追问据此保留原收件人，不自动换人。
      authorName: author?.name ?? run.memberId,
      recipients: [],
      content: run.output,
      createdAt: new Date((run.finishedAt ?? run.due) * 1000).toISOString(),
      delivery: run.name,
      runId: run.id,
    })
  }
  if (seen.size)
    rows.sort((a, b) => Date.parse(a.createdAt) - Date.parse(b.createdAt) || a.seq - b.seq)
  return rows
}
