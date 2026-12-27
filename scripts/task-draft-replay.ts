import assert from 'node:assert/strict'
import { parseTaskDraft } from '../src/agent/taskDraft.ts'
import type { AgentGroup, AgentGroupMember } from '../src/types/agents.ts'

// M3-parse 离线回放：parseTaskDraft 的解析与歧义约定（node 直接运行）。

function member(id: string, engineId: string, name = id, role = 'Engineer'): AgentGroupMember {
  return { id, engineId, name, role, enabled: true, lastDeliveredSeq: 0 }
}

function group(id: string, name: string, members: AgentGroupMember[], projectPath = ''): AgentGroup {
  return {
    id,
    name,
    projectPath,
    executionMode: 'discussion',
    members,
    messages: [],
    runs: [],
    createdAt: '2026-12-26T00:00:00Z',
    updatedAt: '2026-12-26T00:00:00Z',
    revision: 0,
  }
}

const tz = new Intl.DateTimeFormat().resolvedOptions().timeZone
const codex = member('codex-win', 'codex@windows', 'Codex', 'Coder')
const codexAlt = member('codex-alt', 'codex@windows', 'Reviewer', 'Reviewer')
const wslCodex = member('codex-wsl', 'codex@wsl:Ubuntu', 'Codex WSL', 'Coder')
const claude = member('claude', 'claude-code@windows', 'Claude', 'Writer')

const dev = group('g-dev', '研发群', [codex], 'E:\\workspace\\jedi')
const coreDev = group('g-core', '核心研发群', [codex], 'E:\\workspace\\jedi')
const customer = group('g-customer', '客户群', [codex], 'E:\\workspace\\client')
const devTwin = group('g-dev-2', '研发群', [codex], 'E:\\workspace\\jedi')
const backup = group('g-backup', '备份群', [codex], 'E:\\workspace\\jedi')
const ops = group('g-ops', '运营群', [codex], 'E:\\workspace\\ops')
const solo = group('g-solo', '单人群', [member('native', 'codex@linux', 'Codex')])
const mixed = group('g-mixed', '混合群', [wslCodex, claude])
const twoDev = group('g-two', '研发群', [codex, codexAlt], 'E:\\workspace\\jedi')
const enDev = group('g-en', 'dev', [codex], 'E:\\workspace\\jedi')

const daily = { kind: 'daily', time: '09:00', timezone: tz, weekdays: [], date: null }
const zhSample = '每天早上 9 点，让 Codex 查看 Jedi 项目昨天的 Git 提交，整理成一份中文日报，发送到研发群。'

// 旗舰样例：时间、目标群、项目、成员全部唯一命中。
assert.deepEqual(parseTaskDraft(zhSample, [dev], 'elsewhere'), {
  name: '每日工作日报',
  groupId: 'g-dev',
  memberId: 'codex-win',
  rule: daily,
  missed: 'latest',
})

// 英文等价表述。
assert.deepEqual(
  parseTaskDraft(
    'Every day at 9, have Codex summarize the Jedi project commits into a report and send it to the dev group.',
    [enDev]
  ),
  {
    name: 'Daily work report',
    groupId: 'g-en',
    memberId: 'codex-win',
    rule: daily,
    missed: 'latest',
  }
)

// 两个重名群：目标与成员都不擅自选择，规则仍可给出（A07）。
assert.deepEqual(parseTaskDraft(zhSample, [dev, devTwin], 'g-dev'), {
  name: '每日工作日报',
  rule: daily,
  missed: 'latest',
})

// 同群两个原生 Codex 成员：执行者留空；显式点名可唯一确定。
assert.deepEqual(parseTaskDraft('每天 9 点整理日报发到研发群', [twoDev]), {
  name: '每日工作日报',
  groupId: 'g-two',
  rule: daily,
  missed: 'latest',
})
assert.equal(parseTaskDraft('每天 9 点让 Reviewer 整理日报发到研发群', [twoDev]).memberId, 'codex-alt')

// 仅 WSL Codex / 非 Codex 成员不作为 Git 日报执行者候选；原生 Codex 可以。
// 资格输入显式指向各自真实测试群，避免样例里写死的研发群抢先触发未知群拒绝（A07），
// 使断言名存实亡。
assert.equal(
  parseTaskDraft('每天 9 点让 Codex 整理日报发送到混合群', [mixed], 'g-mixed').memberId,
  undefined
)
assert.equal(
  parseTaskDraft('每天 9 点让 Codex 整理日报发送到单人群', [solo], 'g-solo').memberId,
  'native'
)
// zhSample 明确指向研发群，对不匹配的单人群是跨群冲突：必须拒绝，不落到当前群。
const zhMismatch = parseTaskDraft(zhSample, [solo], 'g-solo')
assert.equal(zhMismatch.groupId, undefined)
assert.equal(zhMismatch.memberId, undefined)
// 英文等价表述同理：明确目标对不上时拒绝，不偷换到原会话（A07 / PA-06）。
assert.equal(
  parseTaskDraft(
    'Every day at 9, have Codex summarize the Jedi project commits into a report and send it to the dev group.',
    [solo],
    'g-solo'
  ).groupId,
  undefined
)

// 时间或频率缺失、多个时刻、冲突频率：一律不给 rule，不猜默认值。
assert.deepEqual(parseTaskDraft('每天让 Codex 发日报到研发群', [dev]), {
  name: '每日工作日报',
  groupId: 'g-dev',
  memberId: 'codex-win',
  missed: 'latest',
})
assert.deepEqual(parseTaskDraft('早上 9 点发日报', [dev]), { name: '每日工作日报', missed: 'latest' })
assert.deepEqual(parseTaskDraft('每天 9 点或 10 点发日报', [dev]), { name: '每日工作日报', missed: 'latest' })
assert.deepEqual(parseTaskDraft('每天 9 点，每周五发送日报', [dev]), { name: '每日工作日报', missed: 'latest' })

// 工作日固定周一至周五；“工作日每天”按工作日理解。
assert.deepEqual(parseTaskDraft('工作日早上 9 点发送日报到研发群', [dev]).rule, {
  kind: 'weekdays',
  time: '09:00',
  timezone: tz,
  weekdays: [1, 2, 3, 4, 5],
  date: null,
})
assert.equal(parseTaskDraft('工作日每天 9 点发日报', [dev]).rule?.kind, 'weekdays')

// weekly 用 weekdays 表达目标星期；周末是周六周日。
assert.deepEqual(parseTaskDraft('每周五 9 点发日报', [dev]).rule, {
  kind: 'weekly',
  time: '09:00',
  timezone: tz,
  weekdays: [5],
  date: null,
})
assert.deepEqual(parseTaskDraft('每个周末 9 点发日报', [dev]).rule?.weekdays, [6, 7])

// once 需要含年份的具体日期；缺年份或相对日期识别为单次意图但不猜日期。
assert.deepEqual(parseTaskDraft('2026-12-30 09:00 发送日报到研发群', [dev]).rule, {
  kind: 'once',
  time: '09:00',
  timezone: tz,
  weekdays: [],
  date: '2026-12-30',
})
assert.deepEqual(parseTaskDraft('12月30日 9 点发日报', [dev]), { name: '每日工作日报', missed: 'latest' })
assert.deepEqual(parseTaskDraft('明天 9 点发日报', [dev]), { name: '每日工作日报', missed: 'latest' })

// “周末找时间”：周末意图成立但没有明确时刻，只有草稿（A07）。
assert.equal(parseTaskDraft('周末找时间整理一份日报', [dev]).rule, undefined)
assert.equal(parseTaskDraft('周末找时间整理一份日报', [dev]).groupId, undefined)

// 引用行整体忽略：被引用的指令不生成草稿（PA-03）；全文皆引用时不预设当前群。
assert.deepEqual(parseTaskDraft('这只是引用\n> 每天 9 点发日报', [dev]), { missed: 'latest' })
assert.deepEqual(parseTaskDraft('> 每天 9 点发日报', [dev], 'g-dev'), { missed: 'latest' })

// 明确写了不存在的群名：不落到当前群，也不给 groupId（A07）。
assert.deepEqual(parseTaskDraft('每天 9 点整理日报发送到客户群', [dev], 'g-dev'), {
  name: '每日工作日报',
  rule: daily,
  missed: 'latest',
})
// 拆分动词“发日报到客户群”同样是明确投递目标，未知群名不落当前群。
assert.equal(parseTaskDraft('每天 9 点发日报到客户群', [dev], 'g-dev').groupId, undefined)
// “这个群/本群”是泛指当前会话，仍默认原会话（PA-06）。
assert.equal(parseTaskDraft('每天 9 点发日报到这个群', [dev], 'g-dev').groupId, 'g-dev')
// 「」括起的目标按全名精确解析。
assert.equal(parseTaskDraft('每天 9 点发日报到「研发群」', [dev]).groupId, 'g-dev')
// 投递目标不做包含别名（双向断言）：仅有研发群时“核心研发群”留空，不落到当前
// 群；研发群与核心研发群并存时精确匹配核心研发群（A07）。
assert.deepEqual(parseTaskDraft('每天 9 点发日报到核心研发群', [dev], 'g-dev'), {
  name: '每日工作日报',
  rule: daily,
  missed: 'latest',
})
assert.equal(parseTaskDraft('每天 9 点发日报到核心研发群', [dev, coreDev]).groupId, 'g-core')
// 架构复核样例：仅存在研发群且在该群发起时，写了对不上或并列冲突的显式目标
// 一律不得预选研发群，也不得选成员（A07）。
for (const text of [
  '每天9点生成日报发到A群',
  '每天9点生成日报发给客户群',
  '每天9点生成日报发到核心研发群',
  '每天9点生成日报发到研发群和客户群',
]) {
  const mismatch = parseTaskDraft(text, [dev], 'g-dev')
  assert.equal(mismatch.groupId, undefined, text)
  assert.equal(mismatch.memberId, undefined, text)
}
// 并列目标都真实存在时同样冲突：不擅自选择。
assert.equal(
  parseTaskDraft('每天9点生成日报发到研发群和客户群', [dev, customer], 'g-dev').groupId,
  undefined
)
// 两个明确投递目标互相冲突：不擅自选择。
assert.equal(parseTaskDraft('9 点发到研发群，10 点发到备份群', [dev, backup]).groupId, undefined)

// 文本点名另一个项目且与目标群绑定对不上：冲突留空；多个项目路径同名也留空。
assert.equal(parseTaskDraft('每天 9 点查看 Ops 项目提交，整理日报发到研发群', [dev, ops]).groupId, undefined)
assert.deepEqual(parseTaskDraft(zhSample, [dev, backup]), {
  name: '每日工作日报',
  rule: daily,
  missed: 'latest',
})

// 永不生成计划 ID，也从不预设 notify。
const flagship = parseTaskDraft(zhSample, [dev])
assert.ok(!('id' in flagship))
assert.ok(!('notify' in flagship))

console.log('PASS natural-language task draft parsing keeps ambiguity manual')
