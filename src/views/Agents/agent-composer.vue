<template>
  <form class="composer" @submit.prevent="send">
    <div class="recipient-row">
      <label for="agents-recipient">{{ t('agents.composer.recipientLabel') }}</label>
      <div class="recipient-select-wrap">
        <select
          id="agents-recipient"
          v-model="draft.recipientId"
          @change="onRecipientChange"
          class="recipient-select"
          :disabled="draft.sending"
          aria-describedby="agents-recipient-hint"
          data-testid="agents-recipient"
        >
          <option v-if="hosted" value="host">{{ t('dispatch.composer.hostRecipient') }}</option>
          <option value="all">{{ t('agents.composer.all', { count: enabledMembers.length }) }}</option>
          <option
            v-for="member in liveMembers"
            :key="member.id"
            :value="member.id"
            :disabled="!member.enabled || !memberAvailable(member.engineId)"
          >{{ t(!member.enabled ? 'agents.composer.pausedRecipient' : !memberAvailable(member.engineId) ? 'agents.composer.unavailableRecipient' : 'agents.composer.recipient', { name: member.name }) }}</option>
        </select>
        <v-icon :icon="mdiChevronDown" size="16" aria-hidden="true" />
      </div>
      <div v-if="tagMembers.length" class="recipient-tags" data-testid="agents-recipient-tags">
        <span
          v-for="member in tagMembers"
          :key="member.id"
          class="recipient-tag"
          :data-testid="`agents-recipient-tag-${member.id}`"
        >
          <span class="tag-name">@{{ member.name }}</span>
          <span v-if="member.removed" class="tag-state">{{ t('agents.composer.removedSuffix') }}</span>
          <button
            type="button"
            class="tag-remove"
            :disabled="draft.sending"
            :aria-label="t('dispatch.composer.removeTag', { name: member.name })"
            data-testid="agents-recipient-tag-remove"
            @click="removeTag(member.id)"
          >
            <v-icon :icon="mdiClose" size="12" aria-hidden="true" />
          </button>
        </span>
      </div>
      <p id="agents-recipient-hint">{{ recipientHint }}</p>
    </div>
    <div v-if="delegationMode && !quoteBlocked" class="delegation-row" data-testid="agents-delegation">
      <v-icon :icon="mdiAccountCogOutline" size="14" aria-hidden="true" />
      <span class="delegation-text">
        <template v-if="delegateTarget">
          {{ t('dispatch.composer.delegationExecutor', { name: delegateTarget.name, role: delegateTarget.role }) }}
        </template>
        <template v-else>{{ t('dispatch.composer.noDelegateCandidate') }}</template>
      </span>
      <label v-if="delegateCandidates.length" class="delegate-picker">
        <span class="agents-sr-only">{{ t('dispatch.composer.reassignLabel') }}</span>
        <span class="recipient-select-wrap">
          <select
            v-model="draft.delegateId"
            class="recipient-select delegate-select"
            :disabled="draft.sending"
            data-testid="agents-delegate-picker"
          >
            <option value="">{{ t('dispatch.composer.reassignAuto', { name: autoDelegateTarget?.name ?? '' }) }}</option>
            <option v-for="member in delegateCandidates" :key="member.id" :value="member.id">{{ member.name }}</option>
          </select>
          <v-icon :icon="mdiChevronDown" size="16" aria-hidden="true" />
        </span>
      </label>
    </div>
    <div class="composer-box" :class="{ sending: draft.sending }">
      <div class="composer-input-wrap">
        <label for="agents-message" class="agents-sr-only">{{ t('agents.composer.label') }}</label>
        <textarea
          id="agents-message"
          ref="messageInput"
          v-model="draft.content"
          :placeholder="t('agents.composer.placeholder')"
          rows="3"
          maxlength="20000"
          role="combobox"
          aria-multiline="true"
          aria-haspopup="listbox"
          :aria-expanded="mentionOpen"
          :aria-controls="mentionOpen ? 'agents-mention-list' : undefined"
          :aria-activedescendant="activeMentionId"
          :aria-describedby="blockedReason ? 'agents-composer-shortcut agents-composer-state' : 'agents-composer-shortcut'"
          data-testid="agents-composer-input"
          @keydown="handleKeydown"
          @input="onTextInput"
          @keyup="onTextKeyup"
          @click="refreshMention"
          @blur="closeMentionMenu"
          @compositionstart="composing = true"
          @compositionend="onCompositionEnd"
        ></textarea>
        <ul
          v-if="mentionOpen"
          id="agents-mention-list"
          class="mention-menu"
          role="listbox"
          data-testid="agents-mention-menu"
        >
          <li
            v-for="suggestion in mentionSuggestions"
            :id="`agents-mention-option-${suggestion.member.id}`"
            :key="suggestion.member.id"
            role="option"
            :aria-selected="suggestion.member.id === activeSuggestion?.member.id"
            :class="{ active: suggestion.member.id === activeSuggestion?.member.id }"
            @mousedown.prevent="applyMention(suggestion)"
          >
            <span class="mention-name">@{{ suggestion.member.name }}</span>
            <span class="mention-role">{{ suggestion.member.role }}</span>
            <span class="mention-host">{{ suggestion.engineName }}</span>
            <span
              v-if="!suggestion.member.enabled || !suggestion.available"
              class="mention-status"
            >{{ t(!suggestion.member.enabled ? 'dispatch.composer.pausedSuffix' : 'dispatch.composer.unavailableSuffix') }}</span>
          </li>
        </ul>
      </div>
      <div class="composer-footer">
        <span id="agents-composer-shortcut">{{ t('agents.composer.shortcut') }}</span>
        <div class="composer-actions">
          <button
            class="agents-button schedule-button"
            type="button"
            :disabled="!draft.content.trim() || draft.sending"
            data-testid="agents-schedule"
            @click="openScheduleDraft"
          >
            <v-icon :icon="mdiCalendarClockOutline" size="15" aria-hidden="true" />
            {{ t('dispatch.composer.scheduleButton') }}
          </button>
          <button
            class="agents-button primary send-button"
            type="submit"
            :disabled="!canSend && !scheduleIntent"
            :aria-label="t(draft.sending ? 'agents.composer.sending' : 'agents.composer.send')"
            :title="t(draft.sending ? 'agents.composer.sending' : 'agents.composer.send')"
            data-testid="agents-send"
          >
            <v-progress-circular v-if="draft.sending" indeterminate size="15" width="2" aria-hidden="true" />
            <v-icon v-else :icon="mdiArrowUp" size="19" aria-hidden="true" />
          </button>
        </div>
      </div>
    </div>
    <div v-if="scheduleIntent" class="schedule-hint" role="status" data-testid="agents-schedule-hint">
      <v-icon :icon="mdiCalendarClockOutline" size="14" aria-hidden="true" />
      <span>{{ t('dispatch.composer.scheduleDetected') }}</span>
      <button
        type="button"
        class="agents-button quiet schedule-open"
        data-testid="agents-schedule-open"
        @click="openScheduleDraft"
      >
        {{ t('dispatch.composer.scheduleOpen') }}
      </button>
    </div>
    <p v-if="blockedReason" id="agents-composer-state" class="composer-state" role="status" data-testid="agents-composer-state">
      <v-icon :icon="mdiInformationOutline" size="14" aria-hidden="true" />
      {{ blockedReason }}
    </p>
  </form>
</template>

<script setup lang="ts">
import {
  mdiAccountCogOutline,
  mdiArrowUp,
  mdiCalendarClockOutline,
  mdiChevronDown,
  mdiClose,
  mdiInformationOutline,
} from '@mdi/js'
import { computed, nextTick, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { isReportSchedule } from '@/agent/taskInbox'
import type { AgentEngineOption, AgentGroup, AgentGroupMember, AgentGroupRun } from '@/types/agents'
import { engineSupportsMode, isActiveRun } from './agent-ui'
import {
  agentDraftFor,
  draftHasQuotedLine,
  planReportQuoteFollowup,
  releaseReportQuote,
  resolveReportQuoteAuthor,
} from './use-agent-drafts'

const props = defineProps<{
  group: AgentGroup
  engines: AgentEngineOption[]
  activeRuns: AgentGroupRun[]
  scanning: boolean
  saving: boolean
  sendMessage: (content: string, recipients: string[]) => Promise<void>
}>()

const emit = defineEmits<{ schedule: [text: string] }>()

const { t, locale } = useI18n()

// Hosted groups delegate to one member by default; this selector value marks
// "Jedi picks the executor" inside the existing recipient select. Legacy groups
// never see the option and keep their original group-send default.
const HOST_RECIPIENT = 'host'

const hosted = computed(() => props.group.hosted === true)
const draft = computed(() => {
  const recipientId = hosted.value ? HOST_RECIPIENT : 'all'
  return agentDraftFor(props.group.id, { recipientId })
})
const composing = ref(false)
const messageInput = ref<HTMLTextAreaElement | null>(null)

// Removed members keep message attribution but are never recipients again.
const liveMembers = computed(() => props.group.members.filter(member => !member.removed))
const enabledMembers = computed(() => liveMembers.value.filter(member => member.enabled))
const selectableMember = computed(() => {
  const id = draft.value.recipientId
  if (!id || id === 'all' || id === HOST_RECIPIENT) return undefined
  return liveMembers.value.find(member => member.id === id)
})

function memberAvailable(engineId: string): boolean {
  return engineSupportsMode(
    props.engines.find(engine => engine.id === engineId),
    props.group.executionMode
  )
}

const isMemberAvailable = (member: AgentGroupMember) => memberAvailable(member.engineId)

// Report quote gate (PA-06): while a quoted report is part of the draft, the
// original author is re-resolved on every members/engines change. Drift after
// the quote blocks the send — it never falls back to another recipient.
const reportQuote = computed(() => {
  if (draft.value.quoteAuthorId === null) return null
  return resolveReportQuoteAuthor({
    authorId: draft.value.quoteAuthorId || undefined,
    members: props.group.members,
    memberAvailable: isMemberAvailable,
  })
})
const quoteBlocked = computed(() => reportQuote.value?.status !== 'bound' && !!reportQuote.value)

// 引用时引擎可能尚不可用。重新扫描或切回群组时，同步原作者与收件人控件。
watch(
  reportQuote,
  quote => {
    if (quote?.status !== 'bound' || !quote.member) return
    const current = draft.value
    if (
      current.recipientId === quote.member.id &&
      !current.mentions.length &&
      !current.delegateId
    ) {
      return
    }
    const plan = planReportQuoteFollowup({
      message: { authorId: quote.member.id, authorName: quote.member.name },
      draft: current,
      members: props.group.members,
      memberAvailable: isMemberAvailable,
    })
    if (plan.recipientId === undefined) return
    current.recipientId = plan.recipientId
    current.mentions = plan.mentions ?? []
    current.delegateId = plan.delegateId ?? ''
    current.quoteReplaced = plan.replaced
  },
  { immediate: true }
)

const QUOTE_BLOCK_KEYS = {
  missing: 'agents.composer.quoteAuthorMissing',
  removed: 'agents.composer.quoteAuthorRemoved',
  paused: 'agents.composer.quoteAuthorPaused',
  unavailable: 'agents.composer.quoteAuthorUnavailable',
}

// Explicit @ mentions become removable recipient tags. They stay the only
// recipients until the user adds more; delegation never replaces them.
// Removed members keep their tag visible and removable: silently dropping it
// would fall back to the hosted default without an explicit user action.
const tagMembers = computed<AgentGroupMember[]>(() => {
  const seen = new Set<string>()
  const tags: AgentGroupMember[] = []
  for (const id of draft.value.mentions) {
    if (seen.has(id)) continue
    const member = props.group.members.find(item => item.id === id)
    if (member) {
      seen.add(id)
      tags.push(member)
    }
  }
  return tags
})

function removeTag(memberId: string): void {
  const index = draft.value.mentions.indexOf(memberId)
  if (index >= 0) draft.value.mentions.splice(index, 1)
}

// Jedi-hosted delegation: one target call, no extra model round trip. A member
// whose name or role appears in the message text executes; otherwise the first
// available member runs the request. The shown executor can be reassigned.
const delegateCandidates = computed(() =>
  enabledMembers.value.filter(member => memberAvailable(member.engineId))
)
function textMemberMatch(value: string, text: string): boolean {
  return value.length > 0 && text.includes(value.toLowerCase())
}
const autoDelegateTarget = computed<AgentGroupMember | undefined>(() => {
  const text = draft.value.content
    .split('\n')
    .filter(line => !line.trimStart().startsWith('>'))
    .join('\n')
    .toLowerCase()
  const candidates = delegateCandidates.value
  const byName = candidates.find(member => textMemberMatch(member.name, text))
  const byRole = candidates.find(member => textMemberMatch(member.role, text))
  return byName ?? byRole ?? candidates[0]
})
const delegateTarget = computed<AgentGroupMember | undefined>(() => {
  const override = draft.value.delegateId
  if (!override) return autoDelegateTarget.value
  const chosen = delegateCandidates.value.find(member => member.id === override)
  return chosen
})
const delegationMode = computed(
  () => hosted.value && draft.value.recipientId === HOST_RECIPIENT && !tagMembers.value.length
)

const recipients = computed<AgentGroupMember[]>(() => {
  // 即使同一轮更新中控件尚未同步，引用也不能退回托管或群发。
  const quote = reportQuote.value
  if (quote) return quote.status === 'bound' && quote.member ? [quote.member] : []
  const tags = tagMembers.value
  const select = draft.value.recipientId
  if (select === HOST_RECIPIENT && hosted.value) {
    return tags.length ? tags : delegateTarget.value ? [delegateTarget.value] : []
  }
  if (select === 'all') return tags.length ? tags : enabledMembers.value
  if (!selectableMember.value) return []
  // The selector choice and the @ tags are both explicit; send to their union.
  return tags.some(tag => tag.id === select) ? tags : [...tags, selectableMember.value]
})

const recipientHint = computed(() => {
  const quoteStatus = reportQuote.value?.status
  if (quoteStatus && quoteStatus !== 'bound') return t(QUOTE_BLOCK_KEYS[quoteStatus])
  if (quoteNotice.value) return quoteNotice.value
  if (tagMembers.value.length) return t('dispatch.composer.tagHint')
  if (delegationMode.value) {
    if (delegateTarget.value) {
      return t('dispatch.composer.hostHint', { name: delegateTarget.value.name })
    }
    return t('dispatch.composer.noDelegateCandidate')
  }
  if (draft.value.recipientId === 'all') return t('agents.composer.groupHint')
  return t('agents.composer.directHint', { name: selectableMember.value?.name ?? '' })
})

// Non-silent rebinding: naming the recipients the quote binding displaced.
const quoteNotice = computed(() => {
  const quote = reportQuote.value
  if (!quote || quote.status !== 'bound' || !quote.member) return ''
  const replaced = draft.value.quoteReplaced
  if (!replaced.length) return ''
  const names = replaced.join(locale.value.startsWith('zh') ? '、' : ', ')
  return t('agents.composer.quoteBoundReplaced', {
    author: quote.member.name,
    names,
  })
})

const blockedReason = computed(() => {
  const quoteStatus = reportQuote.value?.status
  if (quoteStatus && quoteStatus !== 'bound') return t(QUOTE_BLOCK_KEYS[quoteStatus])
  const removedMention = draft.value.mentions.find(
    id => props.group.members.find(member => member.id === id)?.removed
  )
  if (removedMention) {
    const member = props.group.members.find(item => item.id === removedMention)
    return t('agents.composer.recipientRemovedTag', { name: member?.name ?? removedMention })
  }
  const missingMention = draft.value.mentions.find(
    id => !props.group.members.some(member => member.id === id)
  )
  if (missingMention) return t('agents.composer.recipientMissingTag', { name: missingMention })
  if (props.scanning) return t('agents.composer.scanning')
  if (hosted.value && !props.group.projectPath) return t('dispatch.composer.directoryRequired')
  if (delegationMode.value && !delegateTarget.value)
    return t('dispatch.composer.noDelegateCandidate')
  if (!recipients.value.length) return t('agents.composer.allPaused')
  if (recipients.value.some(member => !member.enabled)) return t('agents.composer.recipientPaused')
  if (recipients.value.some(member => !memberAvailable(member.engineId)))
    return t('agents.composer.recipientUnavailable')
  if (
    props.activeRuns.some(
      run => isActiveRun(run) && recipients.value.some(member => member.id === run.memberId)
    )
  ) {
    return t('agents.composer.recipientsBusy')
  }
  if (props.saving) return t('agents.composer.savePending')
  return ''
})
const canSend = computed(
  () => !!draft.value.content.trim() && !draft.value.sending && !blockedReason.value
)

// @ mention suggestions: matched by name or role, showing name, role and host.
// Paused or unavailable members stay selectable so the send block explains why.
const MENTION_QUERY = /(?:^|\s)[@＠]([^\s@＠]*)$/
interface MentionSuggestion {
  member: AgentGroupMember
  engineName: string
  available: boolean
}
const enginesById = computed(() => new Map(props.engines.map(engine => [engine.id, engine])))
const mentionMenu = ref<{ query: string; start: number; end: number } | null>(null)
const mentionIndex = ref(0)

function suggestionMatches(suggestion: MentionSuggestion, query: string): boolean {
  if (!query) return true
  const name = suggestion.member.name.toLowerCase()
  const role = suggestion.member.role.toLowerCase()
  return name.includes(query) || role.includes(query)
}

const mentionSuggestions = computed<MentionSuggestion[]>(() => {
  const menu = mentionMenu.value
  if (!menu) return []
  const query = menu.query.toLowerCase()
  const suggestions: MentionSuggestion[] = []
  for (const member of liveMembers.value) {
    const suggestion: MentionSuggestion = {
      member,
      engineName: enginesById.value.get(member.engineId)?.name ?? member.engineId,
      available: memberAvailable(member.engineId),
    }
    if (suggestionMatches(suggestion, query)) suggestions.push(suggestion)
  }
  return suggestions
})
const mentionOpen = computed(() => !!mentionMenu.value && mentionSuggestions.value.length > 0)
const activeSuggestion = computed<MentionSuggestion | undefined>(() => {
  const suggestions = mentionSuggestions.value
  if (!suggestions.length) return undefined
  const index = Math.min(mentionIndex.value, suggestions.length - 1)
  return suggestions[index]
})
const activeMentionId = computed(() => {
  const active = activeSuggestion.value
  return active ? `agents-mention-option-${active.member.id}` : undefined
})

function refreshMention(): void {
  const input = messageInput.value
  if (!input || draft.value.sending) {
    mentionMenu.value = null
    return
  }
  const caret = input.selectionStart ?? input.value.length
  const match = MENTION_QUERY.exec(input.value.slice(0, caret))
  if (!match) {
    mentionMenu.value = null
    return
  }
  if (!mentionMenu.value) mentionIndex.value = 0
  mentionMenu.value = { query: match[1], start: caret - match[1].length - 1, end: caret }
}

function closeMentionMenu(): void {
  mentionMenu.value = null
}

function scrollActiveMention(): void {
  const active = activeSuggestion.value
  if (!active) return
  const option = document.getElementById(`agents-mention-option-${active.member.id}`)
  option?.scrollIntoView({ block: 'nearest' })
}

function moveMentionHighlight(delta: number): void {
  const count = mentionSuggestions.value.length
  if (!count) return
  mentionIndex.value = (mentionIndex.value + delta + count) % count
  void nextTick(scrollActiveMention)
}

function applyMention(suggestion: MentionSuggestion): void {
  const menu = mentionMenu.value
  if (!menu) return
  const current = draft.value
  const inserted = `@${suggestion.member.name} `
  const before = current.content.slice(0, menu.start)
  const after = current.content.slice(menu.end)
  current.content = before + inserted + after
  if (!current.mentions.includes(suggestion.member.id)) {
    current.mentions.push(suggestion.member.id)
    // Picking a recipient explicitly ends the quote context (PA-06): the user,
    // not the quoted report, then decides where the message goes.
    releaseReportQuote(current)
  }
  closeMentionMenu()
  const caret = menu.start + inserted.length
  void nextTick(() => {
    const input = messageInput.value
    if (!input) return
    input.focus()
    input.setSelectionRange(caret, caret)
  })
}

function onTextInput(): void {
  if (composing.value) return
  refreshMention()
}

function onTextKeyup(): void {
  if (composing.value) return
  refreshMention()
}

function onCompositionEnd(): void {
  composing.value = false
  refreshMention()
}

function handleKeydown(event: KeyboardEvent): void {
  if ((event.ctrlKey || event.metaKey) && event.key === 'Enter') {
    if (event.isComposing || composing.value || event.keyCode === 229) return
    event.preventDefault()
    void send()
    return
  }
  if (composing.value || event.isComposing) return
  if (!mentionMenu.value || !mentionSuggestions.value.length) return
  switch (event.key) {
    case 'ArrowDown':
      event.preventDefault()
      moveMentionHighlight(1)
      break
    case 'ArrowUp':
      event.preventDefault()
      moveMentionHighlight(-1)
      break
    case 'Enter':
    case 'Tab': {
      event.preventDefault()
      const suggestion = activeSuggestion.value
      if (suggestion) applyMention(suggestion)
      break
    }
    case 'Escape':
      event.preventDefault()
      closeMentionMenu()
      break
  }
}

async function send(): Promise<void> {
  if (scheduleIntent.value && !composing.value) return openScheduleDraft()
  if (!canSend.value || composing.value) return
  closeMentionMenu()
  const sendingDraft = draft.value
  const original = sendingDraft.content
  const targetIds = recipients.value.map(member => member.id)
  sendingDraft.sending = true
  try {
    await props.sendMessage(original.trim(), targetIds)
    // A user can keep writing, or switch groups, while dispatch is persisted.
    if (sendingDraft.content === original) {
      sendingDraft.content = ''
      sendingDraft.mentions = []
      sendingDraft.delegateId = ''
      releaseReportQuote(sendingDraft)
    }
  } catch {
    // The page displays the store/dispatch error. Keep the draft for retry.
  } finally {
    sendingDraft.sending = false
  }
}

// Explicit recipient picks end the report quote context (PA-06).
function onRecipientChange(): void {
  releaseReportQuote(draft.value)
  draft.value.mentions = []
  draft.value.delegateId = ''
}

// Dropping the quoted lines ends the quote context, so the gate must not block
// unrelated new content written into the same draft afterwards.
watch(
  () => draft.value.content,
  content => {
    if (draft.value.quoteAuthorId !== null && !draftHasQuotedLine(content)) {
      releaseReportQuote(draft.value)
    }
  }
)

// Waiting for submit avoids taking focus away mid-sentence or sending the
// request to the CLI before the confirmation dialog opens.
const scheduleIntent = computed(() => isReportSchedule(draft.value.content))
function openScheduleDraft(): void {
  if (!draft.value.sending) emit('schedule', draft.value.content.trim())
}
</script>

<style scoped>
/* 画板 02 composer：独立圆角卡片，聚焦时描边加浅色光环 */
.composer { flex-shrink: 0; padding: 12px 22px 16px; background: var(--bg); min-width: 0; }
.recipient-row { display: flex; align-items: center; flex-wrap: wrap; gap: 6px 10px; margin-bottom: 8px; }
.recipient-row label { font-size: 11px; color: var(--text-muted); }
.recipient-select-wrap { position: relative; display: inline-flex; align-items: center; max-width: 100%; min-width: 0; }
.recipient-select-wrap > .v-icon { position: absolute; right: 7px; pointer-events: none; color: var(--text-muted); }
.recipient-select { appearance: none; border: 1px solid var(--border); border-radius: 8px; padding: 5px 27px 5px 9px; background: var(--bg-elevated); color: var(--text); font: inherit; font-size: 11px; min-height: 30px; max-width: 210px; cursor: pointer; text-overflow: ellipsis; }
.recipient-select option { background: var(--bg); color: var(--text); }
.recipient-tags { display: flex; align-items: center; flex-wrap: wrap; gap: 5px; min-width: 0; }
.recipient-tag { display: inline-flex; align-items: center; gap: 3px; padding: 3px 5px 3px 9px; border: 1px solid rgb(var(--accent-rgb) / 0.35); border-radius: 999px; background: rgb(var(--accent-rgb) / 0.08); color: var(--text); font-size: 11px; line-height: 1.6; max-width: 200px; }
.tag-name { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.tag-state { flex-shrink: 0; padding: 0 5px; border-radius: 999px; background: var(--bg); border: 1px solid var(--border); color: var(--text-muted); font-size: 10px; }
.tag-remove { display: inline-flex; align-items: center; justify-content: center; width: 16px; height: 16px; flex-shrink: 0; padding: 0; border: 0; border-radius: 50%; background: transparent; color: var(--text-muted); cursor: pointer; }
.tag-remove:hover:not(:disabled) { color: var(--text); background: rgb(var(--accent-rgb) / 0.2); }
.tag-remove:disabled { opacity: 0.5; cursor: default; }
.delegation-row { display: flex; align-items: center; flex-wrap: wrap; gap: 6px 10px; margin-bottom: 8px; font-size: 11px; color: var(--text-muted); }
.delegation-row > .v-icon { flex-shrink: 0; color: var(--accent); }
.delegation-text { min-width: 0; overflow-wrap: anywhere; }
.delegate-picker { display: inline-flex; align-items: center; }
.delegate-select { max-width: 170px; }
.composer-box { padding: 12px 12px 10px; border: 1px solid var(--border-strong); border-radius: 20px; background: var(--bg-elevated); transition: border-color var(--motion-fast), box-shadow var(--motion-fast); }
.composer-box:focus-within { border-color: var(--accent); box-shadow: 0 0 0 3px rgb(var(--accent-rgb) / 0.1); }
.composer-input-wrap { position: relative; }
.composer-box textarea { display: block; width: 100%; min-height: 56px; max-height: 24vh; resize: vertical; border: 0; background: transparent; color: var(--text); padding: 0 6px 8px; font: inherit; font-size: 13.5px; line-height: 1.7; }
.composer-box textarea::placeholder { color: var(--text-subtle); opacity: 1; }
.composer-box textarea:focus-visible { outline-offset: 3px; }
.mention-menu { position: absolute; left: 2px; right: 2px; bottom: 10px; z-index: 6; margin: 0; padding: 4px; list-style: none; display: flex; flex-direction: column; gap: 1px; max-height: 180px; overflow-y: auto; border: 1px solid var(--border-strong); border-radius: 10px; background: var(--bg); box-shadow: 0 10px 28px rgb(0 0 0 / 0.22); }
.mention-menu li { display: flex; align-items: center; gap: 8px; padding: 5px 8px; border-radius: 6px; font-size: 11px; color: var(--text); cursor: pointer; }
.mention-menu li.active { background: rgb(var(--accent-rgb) / 0.12); }
.mention-name { flex-shrink: 0; color: var(--accent); font-weight: 550; }
.mention-role { flex: 1 1 auto; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-muted); }
.mention-host { flex-shrink: 0; color: var(--text-subtle); }
.mention-status { flex-shrink: 0; padding: 1px 6px; border-radius: 999px; background: var(--bg-elevated); border: 1px solid var(--border); color: var(--text-muted); font-size: 10px; }
.composer-footer { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 8px; }
.composer-footer > span { color: var(--text-muted); font-size: 10px; }
.composer-actions { display: flex; align-items: center; gap: 8px; margin-left: auto; }
.schedule-button { min-height: 34px; }
/* 画板 02：圆形主发送按钮（图标 + 无障碍标签） */
.send-button { width: 40px; min-width: 40px; height: 40px; padding: 0; border-radius: 50%; }
.schedule-hint { display: flex; align-items: baseline; gap: 6px; margin: 8px 0 0; font-size: 11px; color: var(--text-muted); line-height: 1.6; overflow-wrap: anywhere; }
.schedule-hint .v-icon { flex-shrink: 0; }
.schedule-hint > span { min-width: 0; }
.schedule-open { flex-shrink: 0; min-height: 24px; padding: 2px 9px; font-size: 11px; }
.composer-state { display: flex; align-items: baseline; gap: 5px; margin: 8px 0 0; color: var(--text-muted); font-size: 11px; line-height: 1.6; overflow-wrap: anywhere; }
.composer-state .v-icon { flex-shrink: 0; }
@media (max-height: 740px) {
  .composer { padding: 6px var(--page-gutter) 10px; }
  .composer-box { padding: 8px 10px; border-radius: 12px; }
  .composer-box textarea { height: 54px; min-height: 54px; }
  .recipient-row, .delegation-row { margin-bottom: 4px; }
}
@media (max-width: 700px) {
  .composer { padding: 10px 14px 12px; }
  .recipient-row p { flex-basis: 100%; }
  .composer-box { padding: 10px; border-radius: 16px; }
  .composer-box textarea { min-height: 50px; }
  .composer-footer > span { font-size: 9px; }
  .send-button { width: 36px; min-width: 36px; height: 36px; }
}
@media (prefers-reduced-motion: reduce) { .composer-box { transition: none; } }
</style>
