import assert from 'node:assert/strict'
import { conversationRows } from '../src/agent/taskInbox.ts'
import type { Run } from '../src/api/personalTasks.ts'
import type { AgentGroup, AgentGroupMember } from '../src/types/agents.ts'
import {
  agentDraftFor,
  draftHasQuotedLine,
  forgetAgentDraft,
  planReportQuoteFollowup,
  releaseReportQuote,
  resolveReportQuoteAuthor,
} from '../src/views/Agents/use-agent-drafts.ts'

// 报告引用追问收件人判定的离线回放（PA-06 / B2 独立权限回归）。
// 场景：hosted 研发群在册 m1、m2，历史日报由已不存在的 former 生成。
// 判定与 UI 共用同一份实现：resolveReportQuoteAuthor（引用后持续复核）、
// planReportQuoteFollowup（引用时显式绑定）。不调用真实 CLI，不自动发送。

function member(
  id: string,
  name = id,
  extra: Partial<AgentGroupMember> = {}
): AgentGroupMember {
  return { id, engineId: `codex@host-${id}`, name, role: 'Engineer', enabled: true, lastDeliveredSeq: 0, ...extra }
}

function hostedGroup(members: AgentGroupMember[]): AgentGroup {
  return {
    id: 'g-dev',
    name: '研发群',
    projectPath: '',
    executionMode: 'discussion',
    members,
    messages: [],
    runs: [],
    createdAt: '2026-12-26T00:00:00Z',
    updatedAt: '2026-12-26T00:00:00Z',
    revision: 0,
    hosted: true,
  }
}

const m1 = member('m1', '雏鸟')
const m2 = member('m2', '候鸟')
const former = member('former', '前鸟', { removed: true })
const paused = member('paused', '眠鸟', { enabled: false })
const sameName = member('m3', '前鸟')

// 全员可用的判定注入（UI 侧对应 engineSupportsMode over group.executionMode）。
const allAvailable = () => true
// 只有 m1 可用：验证引擎不可用的作者被拒绝。
const onlyM1 = (m: AgentGroupMember) => m.id === 'm1'

// ---------------------------------------------------------------------------
// resolveReportQuoteAuthor：作者缺失 / 软删除 / 停用 / 引擎不可用 / 正常绑定
// ---------------------------------------------------------------------------

// 彻底缺失：former 的记录已从群组消失。
assert.deepEqual(resolveReportQuoteAuthor({ authorId: 'ghost', members: [m1, m2], memberAvailable: allAvailable }), {
  status: 'missing',
})
assert.deepEqual(resolveReportQuoteAuthor({ authorId: undefined, members: [m1, m2], memberAvailable: allAvailable }), {
  status: 'missing',
})

// 软删除：记录保留署名，但不再接收派发。
assert.deepEqual(resolveReportQuoteAuthor({ authorId: 'former', members: [m1, m2, former], memberAvailable: allAvailable }), {
  status: 'removed',
  member: former,
})

// 停用与引擎不可用。
assert.deepEqual(resolveReportQuoteAuthor({ authorId: 'paused', members: [m1, paused], memberAvailable: allAvailable }), {
  status: 'paused',
  member: paused,
})
assert.deepEqual(resolveReportQuoteAuthor({ authorId: 'm2', members: [m1, m2], memberAvailable: onlyM1 }), {
  status: 'unavailable',
  member: m2,
})

// 在册且可用：绑定。
assert.deepEqual(resolveReportQuoteAuthor({ authorId: 'm1', members: [m1, m2], memberAvailable: allAvailable }), {
  status: 'bound',
  member: m1,
})

// 引用之后成员或引擎变化，发送时复核：绑定状态随之失效，禁止回退。
assert.equal(resolveReportQuoteAuthor({ authorId: 'm1', members: [{ ...m1, removed: true }], memberAvailable: allAvailable }).status, 'removed')
assert.equal(resolveReportQuoteAuthor({ authorId: 'm1', members: [m1], memberAvailable: () => false }).status, 'unavailable')

// ---------------------------------------------------------------------------
// planReportQuoteFollowup：显式按 ID 绑定原作者，冲突显式上报，不自动改投
// ---------------------------------------------------------------------------

// 空草稿（hosted 默认收件人是 host）：绑定唯一在册可用作者 m1，host 不参与。
{
  const plan = planReportQuoteFollowup({
    message: { authorId: 'm1', authorName: '雏鸟' },
    draft: { recipientId: 'host', mentions: [] },
    members: [m1, m2],
    memberAvailable: allAvailable,
  })
  assert.deepEqual(plan, { status: 'bound', authorName: '雏鸟', recipientId: 'm1', mentions: [], delegateId: '', replaced: [] })
}

// 引用前草稿已含正文且收件人是 m2：作者仍被选中，被替换的收件人显式上报。
{
  const plan = planReportQuoteFollowup({
    message: { authorId: 'm1', authorName: '雏鸟' },
    draft: { recipientId: 'm2', mentions: [] },
    members: [m1, m2],
    memberAvailable: allAvailable,
  })
  assert.equal(plan.status, 'bound')
  assert.equal(plan.recipientId, 'm1')
  assert.deepEqual(plan.replaced, ['候鸟'])
}

// 已有其他 @ 标签：不得扩散——标签被替换且只上报，不与作者并列。
{
  const plan = planReportQuoteFollowup({
    message: { authorId: 'm1', authorName: '雏鸟' },
    draft: { recipientId: 'host', mentions: ['m2'] },
    members: [m1, m2],
    memberAvailable: allAvailable,
  })
  assert.equal(plan.recipientId, 'm1')
  assert.deepEqual(plan.mentions, [])
  assert.deepEqual(plan.replaced, ['候鸟'])
}

// 选择器与标签指向同一人：去重后只上报一次。
{
  const plan = planReportQuoteFollowup({
    message: { authorId: 'm1', authorName: '雏鸟' },
    draft: { recipientId: 'm2', mentions: ['m2'] },
    members: [m1, m2],
    memberAvailable: allAvailable,
  })
  assert.deepEqual(plan.replaced, ['候鸟'])
}

// 作者软删除：拒绝绑定，不改收件人（计划里没有 recipientId），绝不落到 host。
{
  const plan = planReportQuoteFollowup({
    message: { authorId: 'former', authorName: '前鸟' },
    draft: { recipientId: 'host', mentions: [] },
    members: [m1, m2, former],
    memberAvailable: allAvailable,
  })
  assert.equal(plan.status, 'removed')
  assert.equal(plan.recipientId, undefined)
  assert.deepEqual(plan.replaced, [])
}

// 作者彻底缺失 + 群里出现同名新成员：仍按 ID 判定缺失，不得凭同名改投。
{
  const plan = planReportQuoteFollowup({
    message: { authorId: 'ghost', authorName: '前鸟' },
    draft: { recipientId: 'host', mentions: [] },
    members: [m1, m2, sameName],
    memberAvailable: allAvailable,
  })
  assert.equal(plan.status, 'missing')
  assert.equal(plan.recipientId, undefined)
}

// 作者停用 / 引擎不可用：同样拒绝绑定。
assert.equal(
  planReportQuoteFollowup({
    message: { authorId: 'paused', authorName: '眠鸟' },
    draft: { recipientId: 'host', mentions: [] },
    members: [m1, paused],
    memberAvailable: allAvailable,
  }).status,
  'paused'
)
assert.equal(
  planReportQuoteFollowup({
    message: { authorId: 'm2', authorName: '候鸟' },
    draft: { recipientId: 'host', mentions: [] },
    members: [m1, m2],
    memberAvailable: onlyM1,
  }).status,
  'unavailable'
)

// 任何场景都不允许计划把报告改投到 host 或群发。
for (const authorId of ['m1', 'm2', 'former', 'ghost', 'paused']) {
  const plan = planReportQuoteFollowup({
    message: { authorId, authorName: authorId },
    draft: { recipientId: 'host', mentions: [] },
    members: [m1, m2, former, paused],
    memberAvailable: allAvailable,
  })
  assert.notEqual(plan.recipientId, 'host')
  assert.notEqual(plan.recipientId, 'all')
}

// ---------------------------------------------------------------------------
// 草稿门控状态：初始化、显式释放、引用行识别
// ---------------------------------------------------------------------------

forgetAgentDraft('g-replay')
const draft = agentDraftFor('g-replay', { recipientId: 'host' })
assert.equal(draft.quoteAuthorId, null)
assert.deepEqual(draft.quoteReplaced, [])

draft.quoteAuthorId = 'former'
draft.quoteReplaced = ['候鸟']
releaseReportQuote(draft)
assert.equal(draft.quoteAuthorId, null)
assert.deepEqual(draft.quoteReplaced, [])

assert.ok(draftHasQuotedLine('> 日报内容\n今天做了什么？'))
assert.ok(draftHasQuotedLine('  > 缩进的引用也算'))
assert.equal(draftHasQuotedLine('今天做了什么？'), false)

// ---------------------------------------------------------------------------
// conversationRows：报告消息保留原作者署名，缺失记录回退为稳定 ID，不虚构
// ---------------------------------------------------------------------------

function deliveryRun(id: string, memberId: string): Run {
  return {
    id,
    planId: 'plan-1',
    groupId: 'g-dev',
    memberId,
    name: '每日工作日报',
    due: 1767000000000,
    finishedAt: 1767000600000,
    status: 'completed',
    trigger: 'scheduled',
    output: '昨日提交 2 条。',
    error: '',
    delivered: true,
  }
}

{
  const group = hostedGroup([m1, m2, former])
  const rows = conversationRows(group, [deliveryRun('run-former', 'former'), deliveryRun('run-m1', 'm1')])
  const byId = new Map(rows.map(row => [row.id, row]))
  // 软删除成员：署名保留原名，authorId 仍是稳定 ID，追问据此绑定。
  assert.equal(byId.get('delivery-run-former')?.authorId, 'former')
  assert.equal(byId.get('delivery-run-former')?.authorName, '前鸟')
  assert.equal(byId.get('delivery-run-former')?.delivery, '每日工作日报')
  // 记录彻底缺失：回退为成员 ID，不冒充任何在册成员。
  const ghostRows = conversationRows(hostedGroup([m1, m2]), [deliveryRun('run-ghost', 'ghost')])
  assert.equal(ghostRows[0]?.authorId, 'ghost')
  assert.equal(ghostRows[0]?.authorName, 'ghost')
}

console.log('report-recipients-replay: all assertions passed')
