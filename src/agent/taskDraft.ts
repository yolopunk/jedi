import type { Plan, Rule } from '@/api/personalTasks'
import type { AgentGroup } from '@/types/agents'

// 自然语言日报草稿解析（M3-parse，PA-04 / P3-02）。
//
// `parseTaskDraft` 把中英文日报请求解析成 Partial<Plan> 草稿，交给确认卡人工
// 确认。约定与边界：
// - 只在文本明确且无歧义时给出字段：重名群、多个项目路径、多个原生 Codex 成员、
//   多个不同时刻、冲突的频率（A07）一律留空，绝不擅自选择。`id` 永不生成，
//   `notify` 没有文档化默认值，都由确认卡决定。
// - `rule` 只有频率与明确的 "HH:mm" 时刻都有效时才给出；`once` 还必须有可解析
//   的具体日期（含年份）。相对日期（明天/tomorrow、下周X）与缺年份的日期识别为
//   单次意图但不解析：本函数没有时钟，猜日期属于错误默认，由确认卡用真实时钟
//   补全（PA-04 过去时间与模糊频率需澄清）。
// - 时区取创建时的系统时区（PA-04）；时区不可用时整体不给 rule。
// - `weekly` 的目标星期写在 `weekdays`（1=周一…7=周日）；工作日固定
//   kind='weekdays' 且周一至周五；`date` 仅 `once` 使用。与 Rust `ScheduleRule`
//   （serde camelCase）的换算在保存边界完成。
// - 执行者候选仅限原生 Codex 成员（engineId 形如 "codex@<host>" 且 host 非
//   WSL）、已启用且未移除——Git 日报只读自动化只对这类成员开放（PA-07，见
//   taskCapabilities 的 native-binary-required 门）。能力与版本校验在执行
//   预检完成，这里只做候选匹配。
// - 纯函数、离线：不调用任何服务、不生成计划 ID；引用行（"> "开头）整体忽略，
//   引用的指令不会生成草稿，全文皆引用时不预设当前群（PA-03）。所有正则均为
//   字面量，不用文本拼正则。
// - `isReportSchedule` 是统一的意图门控（聊天发送、自动化页共用）：剥离引用后
//   命中 `/schedule` 或同时含频率词与日报词才进入草稿确认（P3-02）。
// - “发送到研发群 / send to the dev group”是明确投递目标：目标与群名整体相等
//   （仅去掉群后缀），“核心研发群”不是“研发群”的别名；写了对不上的群名、
//   并列多个目标或重名对出多个目标时一律留空，绝不落到当前群（A07）。

const REPORT_INTENT = /日报|报告|简报|汇报|提交记录|\breport|\bdigest|\bstandup|\bbriefing/i
// 意图门控的频率词：是解析用频率词的超集，只放宽“是否进入确认”，不参与字段解析。
const FREQUENCY_HINT =
  /每天|每日|天天|工作日|周末|每周|定时|定期|明天|后天|\bdaily\b|\bevery\b|\beveryday\b|\beach\s+day\b|\bweekdays?\b|\bweekend|\btomorrow/i

/** 该文本是否应进入任务草稿确认；引用行整体忽略，被引用的指令不触发。 */
export function isReportSchedule(text: string): boolean {
  const body = stripQuotedLines(text)
  if (/^\/schedule(?:\s|$)/i.test(body)) return true
  return FREQUENCY_HINT.test(body) && REPORT_INTENT.test(body)
}

const WEEKDAY_ZH: Record<string, number> = {
  一: 1,
  二: 2,
  三: 3,
  四: 4,
  五: 5,
  六: 6,
  日: 7,
  天: 7,
}
const WEEKDAY_EN: Record<string, number> = {
  monday: 1,
  tuesday: 2,
  wednesday: 3,
  thursday: 4,
  friday: 5,
  saturday: 6,
  sunday: 7,
}
const ZH_DIGITS: Record<string, number> = {
  零: 0,
  〇: 0,
  一: 1,
  二: 2,
  两: 2,
  三: 3,
  四: 4,
  五: 5,
  六: 6,
  七: 7,
  八: 8,
  九: 9,
}
const EN_WORD_HOURS: Record<string, number> = {
  one: 1,
  two: 2,
  three: 3,
  four: 4,
  five: 5,
  six: 6,
  seven: 7,
  eight: 8,
  nine: 9,
  ten: 10,
  eleven: 11,
  twelve: 12,
}
const EN_MONTHS = [
  'jan',
  'feb',
  'mar',
  'apr',
  'may',
  'jun',
  'jul',
  'aug',
  'sep',
  'oct',
  'nov',
  'dec',
]
const WEEKDAY_WORKDAYS = [1, 2, 3, 4, 5]

export function parseTaskDraft(
  text: string,
  groups: AgentGroup[],
  initialGroupId?: string
): Partial<Plan> {
  const body = stripQuotedLines(text)
  const draft: Partial<Plan> = { missed: 'latest' }
  // 去掉引用后没有正文：整条消息都是被引用的指令，不生成任何字段，更不预设当前群。
  if (!body) return draft
  if (REPORT_INTENT.test(body)) {
    draft.name = hasCJK(body) ? '每日工作日报' : 'Daily work report'
  }
  const groupId = resolveGroupId(body, groups, initialGroupId)
  if (groupId !== undefined) {
    draft.groupId = groupId
    const memberId = resolveMemberId(
      body,
      groups.find(item => item.id === groupId)
    )
    if (memberId !== undefined) draft.memberId = memberId
  }
  const rule = resolveRule(body)
  if (rule !== undefined) draft.rule = rule
  return draft
}

// ---------------------------------------------------------------------------
// 时间与频率
// ---------------------------------------------------------------------------

type Schedule =
  | { status: 'ok'; kind: 'daily' | 'weekdays' | 'weekly'; days: number[] }
  | { status: 'ok'; kind: 'once'; date: string }
  | { status: 'conflict' }
  | null

function resolveRule(body: string): Rule | undefined {
  const times = extractTimes(body)
  const schedule = resolveSchedule(body)
  const timezone = systemTimezone()
  if (times.length !== 1 || schedule === null || schedule.status === 'conflict' || !timezone) {
    return undefined
  }
  const minutes = times[0]
  const hour = String(Math.trunc(minutes / 60)).padStart(2, '0')
  const minute = String(minutes % 60).padStart(2, '0')
  let weekdays: number[] = []
  if (schedule.kind === 'weekdays') weekdays = WEEKDAY_WORKDAYS
  if (schedule.kind === 'weekly') weekdays = schedule.days
  return {
    kind: schedule.kind,
    time: `${hour}:${minute}`,
    timezone,
    weekdays,
    date: schedule.kind === 'once' ? schedule.date : null,
  }
}

function resolveSchedule(body: string): Schedule {
  const recurring = extractRecurring(body)
  const { dates, unresolvable } = extractDates(body)
  if (dates.length > 1) return { status: 'conflict' }
  if (recurring.kinds.length > 0 && (dates.length > 0 || unresolvable))
    return { status: 'conflict' }
  const kinds = recurring.kinds
  if (kinds.length > 1) {
    // “工作日每天”按工作日理解；其余频率组合互相冲突，需要澄清。
    const tolerated = kinds.length === 2 && kinds.includes('daily') && kinds.includes('weekdays')
    if (!tolerated) return { status: 'conflict' }
  }
  if (kinds.includes('weekdays')) return { status: 'ok', kind: 'weekdays', days: [] }
  if (kinds.includes('daily')) return { status: 'ok', kind: 'daily', days: [] }
  if (kinds.includes('weekend')) return { status: 'ok', kind: 'weekly', days: [6, 7] }
  if (kinds.includes('weekly')) {
    // “每周”没说星期几无法成立，交给确认卡。
    if (recurring.weeklyDays.length === 0) return null
    return { status: 'ok', kind: 'weekly', days: recurring.weeklyDays }
  }
  if (dates.length === 1) return { status: 'ok', kind: 'once', date: dates[0] }
  return null
}

// 时刻模式。正则字面量不可折行，超宽也保持单行（与格式化输出一致）。
const ZH_TIME =
  /(早上|上午|凌晨|中午|下午|晚上|夜里|傍晚)?\s*([0-9一二两三四五六七八九十]{1,3})\s*[点时]\s*(半|整|([0-9一二三四五六七八九十]{1,3})\s*分|([0-9]{1,2})(?!\d))?/g
const COLON_TIME = /([01]?\d|2[0-3])[:：]([0-5]\d)/g
const AMPM_TIME = /\b(\d{1,2})(?::(\d{2}))?\s*([ap])\.?\s?m\.?(?![a-z])/gi
const EN_AT_TIME =
  /\b(?:daily|weekdays?|weekends?|weekly|every\s+\w+|each\s+\w+|mondays?|tuesdays?|wednesdays?|thursdays?|fridays?|saturdays?|sundays?|tomorrow|tonight)[^.;!?\n]{0,30}?\bat\s+(\d{1,2})(?::(\d{2}))?\b/gi
const OCLOCK_TIME =
  /\b(?:(\d{1,2})|(one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve))\s+o'?clock\b/gi
const HALF_PAST_TIME =
  /\bhalf\s+past\s+(one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve)\b/gi
const WORD_THIRTY_TIME =
  /\b(one|two|three|four|five|six|seven|eight|nine|ten|eleven|twelve)\s+thirty\b/gi

/** 文本中全部明确的时刻（当天分钟数，去重保序）。多于一个不同值即视为歧义。 */
function extractTimes(body: string): number[] {
  const times: number[] = []
  const push = (value: number | null) => {
    if (value !== null && value >= 0 && value < 24 * 60 && !times.includes(value)) times.push(value)
  }
  for (const match of body.matchAll(ZH_TIME)) {
    // “这一点”“第三点”不是时刻。
    if (match.index > 0 && '这那第'.includes(body[match.index - 1])) continue
    const hour = zhNumber(match[2])
    if (hour === null) continue
    const minute =
      match[3] === '半'
        ? 30
        : match[3] === '整'
          ? 0
          : match[4] !== undefined
            ? (zhNumber(match[4]) ?? -1)
            : match[5] !== undefined
              ? Number(match[5])
              : 0
    push(daypartMinutes(match[1], hour, minute))
  }
  for (const match of body.matchAll(COLON_TIME)) {
    const before = match.index > 0 ? body[match.index - 1] : ''
    if (/[\d:：]/.test(before)) continue
    const after = body.slice(match.index + match[0].length, match.index + match[0].length + 8)
    // “9:30 pm”交给 am/pm 分支，避免同一时刻被当成两个值。
    if (/^\s*[ap]\.?\s?m\.?(?![a-z])/i.test(after)) continue
    push(Number(match[1]) * 60 + Number(match[2]))
  }
  for (const match of body.matchAll(AMPM_TIME)) {
    let hour = Number(match[1])
    if (hour === 12) hour = 0
    if (match[3].toLowerCase() === 'p') hour += 12
    const minute = match[2] !== undefined ? Number(match[2]) : 0
    push(hour < 24 ? hour * 60 + minute : null)
  }
  for (const match of body.matchAll(EN_AT_TIME)) {
    const hour = Number(match[1])
    const minute = match[2] !== undefined ? Number(match[2]) : 0
    push(hour <= 23 ? hour * 60 + minute : null)
  }
  for (const match of body.matchAll(OCLOCK_TIME)) {
    const hour = match[1] !== undefined ? Number(match[1]) : EN_WORD_HOURS[match[2].toLowerCase()]
    push(hour !== undefined && hour <= 23 ? hour * 60 : null)
  }
  for (const match of body.matchAll(HALF_PAST_TIME)) {
    push(wordHourMinutes(match[1], 30))
  }
  for (const match of body.matchAll(WORD_THIRTY_TIME)) {
    push(wordHourMinutes(match[1], 30))
  }
  return times
}

function wordHourMinutes(word: string, minute: number): number | null {
  const hour = EN_WORD_HOURS[word.toLowerCase()]
  return hour !== undefined && hour <= 23 ? hour * 60 + minute : null
}

function zhNumber(text: string): number | null {
  if (/^\d{1,3}$/.test(text)) {
    const value = Number(text)
    return value < 100 ? value : null
  }
  if (text === '十') return 10
  const parts = text.match(/^([一二两三四五六七八九])?十([一二两三四五六七八九])?$/)
  if (!parts) return null
  return (parts[1] ? ZH_DIGITS[parts[1]] : 1) * 10 + (parts[2] ? ZH_DIGITS[parts[2]] : 0)
}

/** “早上 9 点”“下午3点半”等；无法唯一确定的口语（晚上一点、中午十一点）不猜。 */
function daypartMinutes(daypart: string | undefined, hour: number, minute: number): number | null {
  if (minute < 0 || minute > 59 || hour > 23) return null
  if (daypart === undefined || daypart === '早上' || daypart === '上午' || daypart === '凌晨') {
    return hour * 60 + minute
  }
  if (daypart === '下午') {
    return hour === 0 ? null : (hour <= 11 ? hour + 12 : hour) * 60 + minute
  }
  if (daypart === '中午') {
    if (hour === 12) return 12 * 60 + minute
    return hour >= 1 && hour <= 2 ? (hour + 12) * 60 + minute : null
  }
  // 晚上/夜里/傍晚：六点到十一点加十二，十二点按午夜零点；一点到五点与凌晨混用，不猜。
  if (hour >= 6 && hour <= 11) return (hour + 12) * 60 + minute
  if (hour === 12) return minute
  return null
}

interface Recurring {
  kinds: Array<'daily' | 'weekdays' | 'weekend' | 'weekly'>
  weeklyDays: number[]
}

const DAILY_WORDS = /每天|每日|天天|每一天|\bevery\s+day\b|\beach\s+day\b|\bdaily\b|\beveryday\b/i
const WORKDAY_WORDS = /工作日|\bweekdays?\b/i
const WEEKEND_WORDS = /周末|\bweekends?\b/i
const ZH_WEEKLY_DAY = /每\s*(?:个\s*)?(?:周|星期|礼拜)\s*([一二三四五六日天])/g
const EN_WEEKLY_EVERY =
  /\b(?:every|each)\s+(?:week\s+(?:on\s+)?|on\s+)?(monday|tuesday|wednesday|thursday|friday|saturday|sunday)s?\b/gi
const EN_WEEKLY_PLURAL =
  /\b(?:on\s+)?(monday|tuesday|wednesday|thursday|friday|saturday|sunday)s\b/gi

function extractRecurring(body: string): Recurring {
  const kinds: Recurring['kinds'] = []
  const add = (kind: Recurring['kinds'][number]) => {
    if (!kinds.includes(kind)) kinds.push(kind)
  }
  if (DAILY_WORDS.test(body)) add('daily')
  if (WORKDAY_WORDS.test(body)) add('weekdays')
  if (WEEKEND_WORDS.test(body)) add('weekend')
  const weeklyDays = new Set<number>()
  for (const match of body.matchAll(ZH_WEEKLY_DAY)) weeklyDays.add(WEEKDAY_ZH[match[1]] ?? 0)
  for (const match of body.matchAll(EN_WEEKLY_EVERY))
    weeklyDays.add(WEEKDAY_EN[match[1].toLowerCase()] ?? 0)
  for (const match of body.matchAll(EN_WEEKLY_PLURAL))
    weeklyDays.add(WEEKDAY_EN[match[1].toLowerCase()] ?? 0)
  weeklyDays.delete(0)
  if (weeklyDays.size > 0) add('weekly')
  return { kinds, weeklyDays: [...weeklyDays].sort((a, b) => a - b) }
}

interface DateHit {
  date: string
  start: number
  end: number
}

// 月份词先全称后三字母缩写，捕获组固定落在前三字母上，monthNumber 直接查表。
const MONTH_DAY_YEAR =
  /\b(january|february|march|april|september|october|november|december|jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*\.?\s+(\d{1,2})(?:st|nd|rd|th)?\s*,?\s*(\d{4})\b/gi
const DAY_MONTH_YEAR =
  /\b(\d{1,2})(?:st|nd|rd|th)?\s+(january|february|march|april|september|october|november|december|jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*\.?,?\s*(\d{4})\b/gi
const MONTH_DAY =
  /\b(january|february|march|april|september|october|november|december|jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*\.?\s+\d{1,2}(?:st|nd|rd|th)?\b/gi
const DAY_MONTH =
  /\b\d{1,2}(?:st|nd|rd|th)?\s+(january|february|march|april|september|october|november|december|jan|feb|mar|apr|may|jun|jul|aug|sep|oct|nov|dec)[a-z]*\b/gi
const ZH_YEARLESS_DATE = /(\d{1,2})\s*月\s*(\d{1,2})\s*[日号]/g
const RELATIVE_DATE =
  /(明天|明早|明晚|后天|今晚|下周[一二三四五六日天]|下星期[一二三四五六日天])|\b(tomorrow|tonight|next\s+(?:monday|tuesday|wednesday|thursday|friday|saturday|sunday))\b/i

/** 完整日期（含年份）与“缺年份/相对日期”的单次意图；后者不解析成具体日期。 */
function extractDates(body: string): { dates: string[]; unresolvable: boolean } {
  const exact: DateHit[] = []
  const add = (match: RegExpExecArray, year: number, month: number, day: number) => {
    if (month < 1 || month > 12 || day < 1 || day > daysInMonth(year, month)) return
    const date = `${String(year).padStart(4, '0')}-${String(month).padStart(2, '0')}-${String(day).padStart(2, '0')}`
    if (exact.some(hit => hit.date === date)) return
    exact.push({ date, start: match.index, end: match.index + match[0].length })
  }
  for (const match of body.matchAll(/(\d{4})-(\d{1,2})-(\d{1,2})/g)) {
    add(match, Number(match[1]), Number(match[2]), Number(match[3]))
  }
  for (const match of body.matchAll(/(\d{4})\s*年\s*(\d{1,2})\s*月\s*(\d{1,2})\s*[日号]/g)) {
    add(match, Number(match[1]), Number(match[2]), Number(match[3]))
  }
  for (const match of body.matchAll(MONTH_DAY_YEAR)) {
    add(match, Number(match[3]), monthNumber(match[1]), Number(match[2]))
  }
  for (const match of body.matchAll(DAY_MONTH_YEAR)) {
    add(match, Number(match[3]), monthNumber(match[2]), Number(match[1]))
  }
  // 无年份写法若只是完整日期的一部分（“2026年12月30日”里的“12月30日”），不算独立意图。
  const covered = (start: number) => exact.some(hit => start >= hit.start && start < hit.end)
  let yearless = false
  for (const match of body.matchAll(ZH_YEARLESS_DATE)) {
    if (!covered(match.index)) yearless = true
  }
  for (const match of body.matchAll(MONTH_DAY)) {
    if (!covered(match.index)) yearless = true
  }
  for (const match of body.matchAll(DAY_MONTH)) {
    if (!covered(match.index)) yearless = true
  }
  return { dates: exact.map(hit => hit.date), unresolvable: yearless || RELATIVE_DATE.test(body) }
}

function monthNumber(word: string): number {
  return EN_MONTHS.indexOf(word.toLowerCase().slice(0, 3)) + 1
}

function daysInMonth(year: number, month: number): number {
  if (month === 2) {
    const leap = year % 4 === 0 && (year % 100 !== 0 || year % 400 === 0)
    return leap ? 29 : 28
  }
  return [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][month - 1] ?? 30
}

function systemTimezone(): string {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone
  } catch {
    return ''
  }
}

// ---------------------------------------------------------------------------
// 群、项目与成员
// ---------------------------------------------------------------------------

function resolveGroupId(
  body: string,
  groups: AgentGroup[],
  initialGroupId?: string
): string | undefined {
  const byName = mentionedGroups(body, groups)
  const byProject = projectGroups(body, groups)
  const delivery = deliveryGroups(body, groups)
  // 重名群 / 多个项目路径 / 明确写了却对不上的群名：列候选项，不擅自选择，
  // 也绝不落到当前群（A07）。
  if (byName.size > 1 || byProject.size > 1 || delivery.unknown) return undefined
  const named = new Set([...byName, ...delivery.matched])
  if (named.size > 1) return undefined
  if (named.size === 1) {
    const target = [...named][0]
    // 文本同时点名了另一个项目且对不上唯一目标群：冲突，交给用户澄清。
    if (byProject.size === 1 && [...byProject][0] !== target) return undefined
    return target
  }
  if (byProject.size === 1) return [...byProject][0]
  // 未提及任何群、项目或投递目标：默认交付到原会话（PA-06）。
  if (initialGroupId !== undefined && groups.some(item => item.id === initialGroupId))
    return initialGroupId
  return undefined
}

function mentionedGroups(body: string, groups: AgentGroup[]): Set<string> {
  const matched = groups.filter(item => mentions(body, item.name))
  // “核心研发群”命中时，不再把它包含的“研发群”也算作独立提及，避免同名包含造成假歧义。
  const specific = matched.filter(item => !hasLongerNameMatch(matched, item))
  return new Set(specific.map(item => item.id))
}

function hasLongerNameMatch(matched: AgentGroup[], item: AgentGroup): boolean {
  return matched.some(
    other => other.name.length > item.name.length && other.name.includes(item.name)
  )
}

// 明确投递目标：“发送到研发群”“发给客户群”“send to the dev group”。一条正则
// 只负责圈出动词短语（发/送/投/转/推 + 到/给，或 send/post/… to）之后的投递
// 子句；并列连词拆分、群后缀剥离与匹配都走同一条管线，不用正则逐例修补（A07）。
// 目标与群名一律整体相等（双方仅去掉群后缀），不做包含推断——“核心研发群”
// 不是“研发群”的别名；“A群”这类单字目标也不忽略，对不上就按未知群处理。
const DELIVERY_CLAUSE =
  /(?:[发投送转推].{0,2}(?:到|给)|\b(?:send|post|deliver|mail|share)\s+(?:it\s+|them\s+)?to)\s*[：:]?\s*([^，。,.;；！!？?!\n]+)/gi
// 并列投递目标：“研发群和客户群”“「研发群」和「客户群」”“dev group and ops group”。
const DELIVERY_CONNECTOR = /(?:以及|和|与|及|、|\s+and\s+)+/i
const GROUP_SUFFIX = /(?:群里|群组里|群聊里|群组|群聊|群|\s+groups?)$/i
// “这个/本/该群”等指示词是泛指当前会话，剥离后为空不算未知群名。
const GENERIC_TARGET_WORDS = /^(?:这个|那个|这些|那些|该|本|当前|指定|同一个)/

interface DeliveryTarget {
  name: string
  quoted: boolean
}

/** 显式写出的投递目标；`unknown` 表示写了对不上任何群的名字（A07）。 */
function deliveryGroups(
  body: string,
  groups: AgentGroup[]
): { matched: Set<string>; unknown: boolean } {
  const targets: DeliveryTarget[] = []
  for (const match of body.matchAll(DELIVERY_CLAUSE)) {
    for (const part of match[1].split(DELIVERY_CONNECTOR)) {
      const target = parseDeliveryTarget(part)
      if (target) targets.push(target)
    }
  }
  const matched = new Set<string>()
  let unknown = false
  for (const target of targets) {
    const hits = groups.filter(group => deliveryCandidateMatches(target, group))
    if (hits.length === 0) unknown = true
    else for (const hit of hits) matched.add(hit.id)
  }
  return { matched, unknown }
}

/** 拆出单个投递目标：「引号」目标取原文全名；其余称呼必须以群后缀结尾；
 *  指示词剥离后为空是泛指当前会话；不像目标的散词（“发给我看看”）不参与匹配；
 *  拆散的引号残片按未知群处理，绝不落回当前群。 */
function parseDeliveryTarget(raw: string): DeliveryTarget | undefined {
  const part = raw.trim()
  if (!part) return undefined
  const quoted = part.match(/^「([^「」]+)」$/)
  if (quoted) return { name: quoted[1].trim(), quoted: true }
  if (part.includes('「') || part.includes('」')) return { name: part, quoted: false }
  if (!GROUP_SUFFIX.test(part)) return undefined
  const name = part
    .replace(GROUP_SUFFIX, '')
    .replace(/^the\s+/i, '')
    .replace(GENERIC_TARGET_WORDS, '')
    .trim()
  return name ? { name, quoted: false } : undefined
}

/** 目标与群名精确相等：双方都去掉群后缀（“研发群”⇄“研发”），ASCII 大小写
 *  不敏感；引号目标与全名直接相等。互不包含（A07）。 */
function deliveryCandidateMatches(target: DeliveryTarget, group: AgentGroup): boolean {
  const name = group.name.trim()
  const expected = target.quoted ? name : stripGroupSuffix(name)
  return expected.length > 0 && sameText(target.name, expected)
}

function stripGroupSuffix(name: string): string {
  return name.replace(GROUP_SUFFIX, '').trim()
}

function sameText(a: string, b: string): boolean {
  return a.toLowerCase() === b.toLowerCase()
}

const ZH_PROJECT = /([A-Za-z0-9][\w.-]{0,63}|[\u4e00-\u9fa5]{1,16})\s*项目/g
const EN_PROJECT = /\b([A-Za-z0-9][\w.-]{0,63})\s+projects?\b/gi

function projectGroups(body: string, groups: AgentGroup[]): Set<string> {
  const tokens = new Set<string>()
  for (const match of body.matchAll(ZH_PROJECT)) tokens.add(match[1].toLowerCase())
  for (const match of body.matchAll(EN_PROJECT)) tokens.add(match[1].toLowerCase())
  const ids = new Set<string>()
  if (tokens.size === 0) return ids
  for (const group of groups) {
    const base = projectBase(group.projectPath)
    if (base !== '' && tokens.has(base)) ids.add(group.id)
  }
  return ids
}

function projectBase(path: string): string {
  const parts = path.split(/[\\/]/).filter(part => part !== '')
  return (parts[parts.length - 1] ?? '').toLowerCase()
}

/** Git 日报执行者候选：启用且未移除、引擎为 Codex 且宿主非 WSL 的原生安装。
 *  确认卡的成员下拉与解析共用这一个判定，避免两处口径漂移。 */
export function nativeCodexMembers(group: AgentGroup): AgentGroup['members'] {
  return group.members.filter(member => {
    if (!member.enabled || member.removed) return false
    const at = member.engineId.indexOf('@')
    if (at <= 0 || member.engineId.slice(0, at) !== 'codex') return false
    const host = member.engineId.slice(at + 1)
    return host.length > 0 && !host.startsWith('wsl')
  })
}

function resolveMemberId(body: string, group: AgentGroup | undefined): string | undefined {
  if (!group) return undefined
  const members = nativeCodexMembers(group)
  const named = members.filter(item => mentions(body, item.name) || mentions(body, item.role))
  const candidates = named.length > 0 ? named : members
  return candidates.length === 1 ? candidates[0].id : undefined
}

// ---------------------------------------------------------------------------
// 文本工具
// ---------------------------------------------------------------------------

/** 群名/成员名提及判断：ASCII 名走词边界（大小写不敏感），其余用包含判断；单字不算。 */
function mentions(body: string, name: string): boolean {
  const trimmed = name.trim()
  if (trimmed.length < 2) return false
  if (/^[\w.+-]+$/.test(trimmed)) return mentionsAsciiWord(body, trimmed.toLowerCase())
  return body.includes(trimmed)
}

/** 在词边界内查找 ASCII 名（不用文本拼接正则）。 */
function mentionsAsciiWord(body: string, target: string): boolean {
  const lower = body.toLowerCase()
  const isBoundary = (ch: string | undefined) => ch === undefined || !/[A-Za-z0-9_]/.test(ch)
  let from = 0
  while (from <= lower.length) {
    const index = lower.indexOf(target, from)
    if (index < 0) return false
    const before = index > 0 ? lower[index - 1] : undefined
    const after = index + target.length < lower.length ? lower[index + target.length] : undefined
    if (isBoundary(before) && isBoundary(after)) return true
    from = index + 1
  }
  return false
}

function stripQuotedLines(text: string): string {
  return text
    .split('\n')
    .filter(line => !line.trimStart().startsWith('>'))
    .join('\n')
    .trim()
}

function hasCJK(text: string): boolean {
  return /[\u4e00-\u9fff]/.test(text)
}
