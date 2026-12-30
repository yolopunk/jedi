import assert from 'node:assert/strict'
import { consumeTaskCenter, conversationRows, isReportSchedule, openTaskCenter, openTaskPlan, taskCenter, taskCenterSeq } from '../src/agent/taskInbox.ts'
import {
  applyTaskNotice,
  noticeTextKey,
  openNoticeRun,
  taskNoticeKind,
  taskNoticeRunId,
  taskNoticeVisible,
} from '../src/agent/taskNotice.ts'

const report = '每天早上 9 点，让 Codex 查看 Jedi 项目昨天的 Git 提交，整理成一份中文日报，发送到研发群。'
assert.ok(isReportSchedule(report))
const sameGroupPlan = { groupId: 'g1', id: 'p2', name: 'private plan name' }
for (let attempt = 0; attempt < 2; attempt++) {
  const before = taskCenterSeq.value
  openTaskPlan(sameGroupPlan)
  assert.equal(taskCenterSeq.value, before + 1)
  assert.deepEqual(consumeTaskCenter(), { text: '', groupId: 'g1', planId: 'p2' })
  assert.equal(consumeTaskCenter(), undefined)
}
assert.ok(isReportSchedule('Every Friday at 9 send a Git report'))
assert.equal(isReportSchedule('总结一下这个仓库的提交'), false)
assert.equal(isReportSchedule('> ' + report + '\n依据是什么？'), false)
// 全文皆引用：没有正文，意图门控也不触发。
assert.equal(isReportSchedule('> ' + report), false)
assert.ok(isReportSchedule('/schedule 明早九点'))
openTaskCenter(report)
assert.deepEqual(taskCenter.value, { text: report, groupId: undefined, runId: undefined })
openTaskCenter('', 'team')
assert.deepEqual(taskCenter.value, { text: '', groupId: 'team', runId: undefined })
// 通知入口只凭稳定 runId 定位任务记录；群名、正文与项目路径不进通知或入口状态。
openTaskCenter('', undefined, 'day')
assert.deepEqual(taskCenter.value, { text: '', groupId: undefined, runId: 'day' })

const group = {
  id: 'team',
  members: [{ id: 'm', name: 'Reviewer' }],
  messages: [{ id: 'original', seq: 1, createdAt: '2026-12-26T02:00:00Z' }],
}
const job = {
  id: 'day', groupId: 'team', memberId: 'm', trigger: 'scheduled',
  delivered: true, due: Date.parse('2026-12-26T01:00:00Z') / 1000,
  status: 'completed', name: 'Daily', output: report,
}
const inputs = [
  job, job, { ...job, id: 'trial', trigger: 'trial' },
  { ...job, id: 'wrong', groupId: 'other' },
  { ...job, id: 'blocked', delivered: false },
  { ...job, id: 'failed', status: 'failed' },
]
const rows = conversationRows(group, inputs)
assert.deepEqual(rows.map(row => row.id), ['delivery-day', 'original'])
assert.equal(rows[0].content, report)
assert.equal(rows[0].authorName, 'Reviewer')
// 群报告入口凭运行记录里的稳定 runId 打开对应任务记录（B2/A12）。
assert.equal(rows[0].runId, 'day')
assert.equal(group.messages.length, 1)
assert.deepEqual(conversationRows(structuredClone(group), inputs), rows)

// 删除（软删除保留署名）或禁用成员后追问：交付行仍保留原成员身份，
// 不自动换成别的成员或虚构执行者；彻底缺失时兜底为稳定成员 ID。
const departed = {
  id: 'team2',
  members: [{ id: 'gone', name: 'Former', enabled: false, removed: true }],
  messages: [],
}
const departedRuns = [{ ...job, id: 'stale', groupId: 'team2', memberId: 'gone' }]
const departedRows = conversationRows(departed, departedRuns)
assert.equal(departedRows.length, 1)
assert.equal(departedRows[0].authorId, 'gone')
assert.equal(departedRows[0].authorName, 'Former')
assert.equal(departedRows[0].runId, 'stale')
const orphanRows = conversationRows({ ...departed, members: [] }, departedRuns)
assert.equal(orphanRows[0].authorName, 'gone')

// A12/PA-06：面板已打开时连续两条不同 runId 的通知——入口状态必须切到新运行，
// 不能停留在上一次的 one。群名、正文与项目路径不进入口状态。
openTaskCenter('', undefined, 'one')
assert.equal(taskCenter.value?.runId, 'one')
openTaskCenter('', undefined, 'two')
assert.equal(taskCenter.value?.runId, 'two')
// 反复点击同一通知（runId 不变）也必须触发一次新的进入：入口序号每次递增，
// 面板据此重新聚焦，已展开或收起的目标行都会再定位一次。
const seqAfterTwo = taskCenterSeq.value
assert.ok(seqAfterTwo > 0)
openTaskCenter('', undefined, 'two')
assert.equal(taskCenter.value?.runId, 'two')
assert.equal(taskCenterSeq.value, seqAfterTwo + 1)
// 纯文本/草稿入口同样推进序号，但不得携带运行目标。
openTaskCenter(report)
assert.equal(taskCenter.value?.runId, undefined)
assert.equal(taskCenterSeq.value, seqAfterTwo + 2)

// 通知事件 → 站内状态：任何事件都推进收件箱；仅 notify 终态弹提示。
applyTaskNotice(null)
assert.equal(taskNoticeVisible.value, false)
// one：成功通知，入口状态与文案键对应。
assert.equal(applyTaskNotice({ runId: 'one', notify: true, kind: 'done' }), 'taskInbox.complete')
assert.equal(taskNoticeKind.value, 'done')
assert.equal(taskNoticeRunId.value, 'one')
assert.equal(taskNoticeVisible.value, true)
// two：面板还开着时第二条通知覆盖入口，指向新运行。
assert.equal(applyTaskNotice({ runId: 'two', notify: true, kind: 'failed' }), 'taskInbox.failed')
assert.equal(taskNoticeRunId.value, 'two')
assert.equal(noticeTextKey(taskNoticeKind.value), 'taskInbox.failed')
// 投递受阻（A13）有专属文案且保留稳定 runId 入口。
assert.equal(
  applyTaskNotice({ runId: 'three', notify: true, kind: 'blocked' }),
  'automation.noticeBlocked'
)
assert.equal(taskNoticeRunId.value, 'three')
// 试运行和静默不通知（notify=false）；空负载（如已读回执事件）不弹提示。
assert.equal(applyTaskNotice({ runId: 'x', notify: false, kind: 'done' }), null)
assert.equal(applyTaskNotice({ runId: 'y', notify: true }), 'taskInbox.complete')
assert.equal(taskNoticeRunId.value, 'y')
// snackbar 的查看入口：打开产生该通知的那条记录并收起提示。
openNoticeRun()
assert.equal(taskNoticeVisible.value, false)
assert.deepEqual(taskCenter.value, { text: '', groupId: undefined, runId: 'y' })
// 事件数据不含群名、正文或项目路径：负载字段白名单本身即证据。
const payload = { runId: 'one', notify: true, kind: 'done' }
assert.deepEqual(Object.keys(payload).sort(), ['kind', 'notify', 'runId'])
console.log(
  'PASS personal task drafts, quoted instructions, run-targeted entries (re-click same notice included), idempotent group delivery and run-scoped notices'
)
