<template>
  <section class="member-editor" data-testid="agents-member-editor">
    <header class="editor-header">
      <h4>{{ t(mode === 'invite' ? 'agents.members.inviteTitle' : 'agents.members.editTitle') }}</h4>
      <button
        type="button"
        class="agents-icon-button quiet"
        :aria-label="t('common.close')"
        :disabled="busy"
        data-testid="agents-editor-close"
        @click="emit('done')"
      >
        <v-icon :icon="mdiClose" size="16" aria-hidden="true" />
      </button>
    </header>
    <p v-if="localError" class="agents-field-error" role="alert" data-testid="agents-editor-error">
      {{ localError }}
    </p>
    <div v-if="mode === 'invite'" class="editor-field">
      <label class="agents-field-label" for="agents-invite-engine">{{ t('agents.members.engineLabel') }}</label>
      <select
        id="agents-invite-engine"
        v-model="engineId"
        class="agents-input"
        :disabled="busy"
        data-testid="agents-invite-engine"
      >
        <option v-if="!eligibleEngines.length" value="" disabled>{{ t('agents.create.noMembersForMode') }}</option>
        <option v-for="engine in eligibleEngines" :key="engine.id" :value="engine.id">
          {{ engine.name }} · {{ engine.location || engine.id }}
        </option>
      </select>
    </div>
    <div class="editor-field">
      <label class="agents-field-label" for="agents-editor-name">{{ t('agents.members.memberName') }}</label>
      <input
        id="agents-editor-name"
        v-model="name"
        class="agents-input"
        type="text"
        autocomplete="off"
        maxlength="80"
        :placeholder="t('agents.members.memberNamePlaceholder')"
        :disabled="busy"
        data-testid="agents-editor-name"
      />
    </div>
    <div class="editor-field">
      <label class="agents-field-label" for="agents-editor-role">{{ t('agents.members.role') }}</label>
      <input
        id="agents-editor-role"
        v-model="role"
        class="agents-input"
        type="text"
        autocomplete="off"
        maxlength="160"
        :placeholder="t('agents.create.rolePlaceholder')"
        :disabled="busy"
        data-testid="agents-editor-role"
      />
    </div>
    <label v-if="mode === 'invite'" class="editor-check">
      <input v-model="saveAsContact" type="checkbox" :disabled="busy" data-testid="agents-editor-save-contact" />
      <span>{{ t('agents.members.saveAsContact') }}</span>
    </label>
    <div class="editor-actions">
      <button type="button" class="agents-button" :disabled="busy" @click="emit('done')">
        {{ t('common.cancel') }}
      </button>
      <button
        type="button"
        class="agents-button primary"
        :disabled="busy || (mode === 'invite' && !eligibleEngines.length)"
        data-testid="agents-editor-submit"
        @click="submit"
      >
        <v-progress-circular v-if="busy" indeterminate size="13" width="2" aria-hidden="true" />
        {{ t(busy ? busyKey : submitKey) }}
      </button>
    </div>
    <div v-if="mode === 'invite' && eligibleContacts.length" class="contact-list">
      <p class="agents-field-label">
        {{ t('agents.contacts.title') }} · {{ t('agents.contacts.count', { count: eligibleContacts.length }) }}
      </p>
      <ul>
        <li v-for="contact in eligibleContacts" :key="contact.id" class="contact-row">
          <button
            type="button"
            class="contact-use"
            :aria-label="t('agents.contacts.useNamed', { name: contact.name })"
            :data-contact-id="contact.id"
            data-testid="agents-contact-use"
            @click="applyContact(contact)"
          >
            <strong>{{ contact.name }}</strong>
            <span v-if="contact.role" class="contact-role">{{ contact.role }}</span>
            <span class="contact-engine">{{ engineName(contact.engineId) }}</span>
          </button>
          <button
            type="button"
            class="agents-icon-button quiet"
            :aria-label="t('agents.contacts.deleteNamed', { name: contact.name })"
            :data-contact-id="contact.id"
            data-testid="agents-contact-delete"
            @click="deleteContact(contact.id)"
          >
            <v-icon :icon="mdiDeleteOutline" size="14" aria-hidden="true" />
          </button>
        </li>
      </ul>
    </div>
    <p v-else-if="mode === 'invite'" class="editor-hint">{{ t('agents.contacts.none') }}</p>
  </section>
</template>

<script setup lang="ts">
import { mdiClose, mdiDeleteOutline } from '@mdi/js'
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useAgentsStore } from '@/stores/agents'
import type { AgentContact, AgentEngineOption, AgentGroup, AgentGroupMember } from '@/types/agents'
import { engineSupportsMode } from './agent-ui'

const props = defineProps<{
  mode: 'invite' | 'edit'
  group: AgentGroup
  engines: AgentEngineOption[]
  member?: AgentGroupMember
}>()

const emit = defineEmits<{
  done: []
}>()

const { t } = useI18n()
const store = useAgentsStore()
const eligibleEngines = computed(() =>
  props.engines.filter(engine => engineSupportsMode(engine, props.group.executionMode))
)
const engineId = ref(
  props.mode === 'edit' ? (props.member?.engineId ?? '') : (eligibleEngines.value[0]?.id ?? '')
)
const name = ref(props.mode === 'edit' ? (props.member?.name ?? '') : '')
const role = ref(props.mode === 'edit' ? (props.member?.role ?? '') : '')
const saveAsContact = ref(props.mode === 'invite')
const busy = ref(false)
const localError = ref<string | null>(null)
const submitKey = computed(() =>
  props.mode === 'invite' ? 'agents.members.inviteSubmit' : 'agents.members.save'
)
const busyKey = computed(() =>
  props.mode === 'invite' ? 'agents.members.inviting' : 'agents.members.saving'
)
const eligibleContacts = computed(() =>
  store.contacts.filter(contact =>
    eligibleEngines.value.some(engine => engine.id === contact.engineId)
  )
)

function engineName(id: string): string {
  return props.engines.find(engine => engine.id === id)?.name ?? id
}

function applyContact(contact: AgentContact): void {
  engineId.value = contact.engineId
  name.value = contact.name
  role.value = contact.role
  localError.value = null
}

async function deleteContact(contactId: string): Promise<void> {
  localError.value = null
  try {
    await store.removeContact(contactId)
  } catch (cause) {
    localError.value = cause instanceof Error ? cause.message : String(cause)
  }
}

async function submit(): Promise<void> {
  if (busy.value) return
  localError.value = null
  const memberName = name.value.trim()
  const memberRole = role.value.trim()
  if (props.mode === 'edit' && !memberName) {
    localError.value = t('agents.errors.memberNameRequired')
    return
  }
  if (memberName.length > 80) {
    localError.value = t('agents.errors.memberNameTooLong')
    return
  }
  if (!memberRole) {
    localError.value = t('agents.create.roleRequired')
    return
  }
  if (memberRole.length > 160) {
    localError.value = t('agents.errors.roleTooLong')
    return
  }
  busy.value = true
  try {
    if (props.mode === 'edit') {
      const member = props.member
      if (!member) return
      await store.updateMember(props.group.id, member.id, {
        name: memberName,
        role: memberRole,
      })
      emit('done')
      return
    }
    if (!engineId.value) {
      localError.value = t('agents.create.membersRequired')
      return
    }
    await store.inviteMembers(props.group.id, [
      { engineId: engineId.value, name: memberName, role: memberRole },
    ])
    if (saveAsContact.value) {
      // The member is already in; a failed contact save only keeps the editor open.
      await store.upsertContact({
        engineId: engineId.value,
        name: memberName || engineName(engineId.value),
        role: memberRole,
      })
    }
    emit('done')
  } catch (cause) {
    localError.value = cause instanceof Error ? cause.message : String(cause)
  } finally {
    busy.value = false
  }
}
</script>

<style scoped>
.member-editor { display: flex; flex-direction: column; gap: 12px; padding: 12px; border: 1px solid rgb(var(--accent-rgb) / 0.45); border-radius: var(--radius-control); background: var(--bg); min-width: 0; }
.editor-header { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.editor-header h4 { margin: 0; font-size: 12px; font-weight: 650; }
.editor-field { display: flex; flex-direction: column; gap: 4px; min-width: 0; }
.editor-field select, .editor-field input { font-size: 12px; }
.editor-check { display: flex; align-items: center; gap: 7px; font-size: 12px; color: var(--text); cursor: pointer; }
.editor-check input { accent-color: var(--accent); width: 14px; height: 14px; flex-shrink: 0; }
.editor-actions { display: flex; justify-content: flex-end; gap: 8px; }
.editor-actions .agents-button { min-height: 32px; padding: 5px 12px; font-size: 12px; }
.contact-list { display: flex; flex-direction: column; gap: 7px; border-top: 1px solid var(--border); padding-top: 10px; }
.contact-list ul { margin: 0; padding: 0; list-style: none; display: flex; flex-direction: column; gap: 5px; }
.contact-row { display: flex; align-items: stretch; gap: 5px; min-width: 0; }
.contact-use { flex: 1; min-width: 0; display: flex; flex-wrap: wrap; align-items: baseline; gap: 3px 7px; padding: 6px 8px; border: 1px solid var(--border); border-radius: var(--radius-control); background: var(--bg-elevated); cursor: pointer; text-align: left; font: inherit; }
.contact-use:hover { border-color: rgb(var(--accent-rgb) / 0.5); }
.contact-use strong { font-size: 12px; font-weight: 600; color: var(--text); overflow-wrap: anywhere; }
.contact-role { font-size: 11px; color: var(--text-muted); overflow-wrap: anywhere; }
.contact-engine { font-size: 10px; color: var(--text-muted); overflow-wrap: anywhere; }
.editor-hint { margin: 0; font-size: 11px; color: var(--text-muted); }
</style>
