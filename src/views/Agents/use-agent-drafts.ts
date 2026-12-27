import { reactive } from 'vue'
import type { AgentGroupMember, AgentGroupMessage } from '@/types/agents'

export interface AgentDraft {
  content: string
  recipientId: string
  sending: boolean
  /** Member ids picked via @ mentions, in selection order. Rendered as removable tags. */
  mentions: string[]
  /**
   * Hosted groups only: member id chosen through reassignment instead of the
   * automatic Jedi delegation pick. '' keeps the automatic pick.
   */
  delegateId: string
  /**
   * Report quote gate (PA-06): author id of the last quoted task report, ''
   * when the report has no resolvable author record. null means the draft
   * carries no report quote. While set, dispatch keeps re-checking the author
   * against the current members and engines and never falls back to another
   * recipient.
   */
  quoteAuthorId: string | null
  /** Recipient names the quote binding displaced, so the composer can say so. */
  quoteReplaced: string[]
}

export interface AgentDraftDefaults {
  /** Initial recipient choice; only applied when the draft is first created. */
  recipientId?: string
}

// Keep unfinished messages when changing groups or visiting the legacy chat.
// Drafts are UI state only; persisted conversation data belongs to the Agents store.
const drafts = reactive<Record<string, AgentDraft>>({})

export function agentDraftFor(groupId: string, defaults?: AgentDraftDefaults): AgentDraft {
  if (!drafts[groupId]) {
    drafts[groupId] = {
      content: '',
      recipientId: defaults?.recipientId ?? 'all',
      sending: false,
      mentions: [],
      delegateId: '',
      quoteAuthorId: null,
      quoteReplaced: [],
    }
  }
  return drafts[groupId]
}

export function forgetAgentDraft(groupId: string): void {
  delete drafts[groupId]
}

// ---------------------------------------------------------------------------
// 报告引用追问的共享判定（引用时绑定、发送前复核共用同一份口径，PA-06）
// ---------------------------------------------------------------------------

export type ReportQuoteAuthorStatus = 'bound' | 'missing' | 'removed' | 'paused' | 'unavailable'

export interface ReportQuoteAuthor {
  status: ReportQuoteAuthorStatus
  member?: AgentGroupMember
}

/**
 * Whether a report author may receive the follow-up right now. Binding is by
 * stable member id only — same-named members never substitute. Engine
 * availability is injected so the UI (engineSupportsMode over the group mode)
 * and offline replays share one decision.
 */
export function resolveReportQuoteAuthor(input: {
  authorId: string | undefined
  members: AgentGroupMember[]
  memberAvailable: (member: AgentGroupMember) => boolean
}): ReportQuoteAuthor {
  const author = input.authorId
    ? input.members.find(member => member.id === input.authorId)
    : undefined
  if (!author) return { status: 'missing' }
  if (author.removed) return { status: 'removed', member: author }
  if (!author.enabled) return { status: 'paused', member: author }
  if (!input.memberAvailable(author)) return { status: 'unavailable', member: author }
  return { status: 'bound', member: author }
}

export interface ReportQuotePlan {
  status: ReportQuoteAuthorStatus
  authorName: string
  /** Present only when the author is bound; the quote applies these values. */
  recipientId?: string
  mentions?: string[]
  delegateId?: string
  /** Live recipient names the binding displaced, for the explicit notice. */
  replaced: string[]
}

/**
 * Quote-time decision for a task report (delivered messages with a run id).
 * The original author is the only automatic destination: leftover @ tags, a
 * different select choice or the hosted default never re-route the report,
 * and displaced recipients are reported back instead of being overwritten
 * silently. When the author cannot receive messages the plan changes no
 * recipient at all — the gate stays armed with the draft and blocks dispatch.
 */
export function planReportQuoteFollowup(input: {
  message: Pick<AgentGroupMessage, 'authorId' | 'authorName'>
  draft: Pick<AgentDraft, 'recipientId' | 'mentions'>
  members: AgentGroupMember[]
  memberAvailable: (member: AgentGroupMember) => boolean
}): ReportQuotePlan {
  const resolved = resolveReportQuoteAuthor({
    authorId: input.message.authorId,
    members: input.members,
    memberAvailable: input.memberAvailable,
  })
  if (resolved.status !== 'bound' || !resolved.member) {
    return { status: resolved.status, authorName: input.message.authorName, replaced: [] }
  }
  const author = resolved.member
  const selectorValues = new Set(['all', 'host'])
  const replaced = new Set<string>()
  if (
    input.draft.recipientId &&
    !selectorValues.has(input.draft.recipientId) &&
    input.draft.recipientId !== author.id
  ) {
    const member = input.members.find(item => item.id === input.draft.recipientId)
    if (member && !member.removed) replaced.add(member.name)
  }
  for (const id of input.draft.mentions) {
    if (id === author.id) continue
    const member = input.members.find(item => item.id === id)
    if (member && !member.removed) replaced.add(member.name)
  }
  return {
    status: 'bound',
    authorName: author.name,
    recipientId: author.id,
    mentions: [],
    delegateId: '',
    replaced: [...replaced],
  }
}

/** Explicit recipient edits end the quote context and disarm the gate. */
export function releaseReportQuote(draft: AgentDraft): void {
  draft.quoteAuthorId = null
  draft.quoteReplaced = []
}

/** Same '>' line convention as taskDraft's stripQuotedLines. */
export function draftHasQuotedLine(text: string): boolean {
  return text.split('\n').some(line => line.trimStart().startsWith('>'))
}
