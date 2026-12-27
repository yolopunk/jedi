import { ref, shallowRef } from 'vue'
import type { Run } from '@/api/personalTasks'
import type { AgentGroup, AgentGroupMessage } from '@/types/agents'

// 意图识别统一在 taskDraft 实现（剥离引用行 + /schedule 或频率词与日报词），
// 这里仅保留原有导出名，聊天发送与自动化页共用同一份判定（P3-02）。
// 相对导入带 .ts 扩展名：离线回放由 node 直跑，缺扩展名会 ERR_MODULE_NOT_FOUND。
export { isReportSchedule } from './taskDraft.ts'

// Entries open the task center through in-memory state only: no route, URL or
// browser history. Notification payloads carry the stable run id — never a
// group name, report content or project path (A12/A13).
export const taskCenter = shallowRef<{ text: string; groupId?: string; runId?: string }>()
// 每次入口进入都递增：runId 不变时（反复点击同一通知）面板也要重新聚焦一次。
export const taskCenterSeq = ref(0)
export const taskRevision = ref(0)

export function openTaskCenter(text = '', groupId?: string, runId?: string) {
  taskCenter.value = { text, groupId, runId }
  taskCenterSeq.value++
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
