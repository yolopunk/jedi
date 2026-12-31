<template>
  <!-- 行内映射编辑器（Entry 稿：域名 / IPv4 / 启用开关 + 变更预览 + 移除确认） -->
  <div class="entry-editor">
    <div class="editor-head">
      <div>
        <h2 class="editor-title">{{ isEdit ? t('desktop.hosts.entry.editTitle') : t('desktop.hosts.entry.newTitle') }}</h2>
        <small class="editor-subtitle">{{ t('desktop.hosts.entry.groupSubtitle', { group: group.name }) }}</small>
      </div>
      <button type="button" class="outline-btn" @click="$emit('cancel')">
        <v-icon :icon="mdiArrowLeft" size="16" aria-hidden="true" />
        <span>{{ t('desktop.hosts.entry.back') }}</span>
      </button>
    </div>

    <div class="editor-stripe">
      <div class="editor-form boxed">
        <label class="stack-label">
          <span class="label-text">{{ t('desktop.hosts.entry.domainLabel') }}</span>
          <input
            v-model="domain"
            :aria-invalid="!!domain.trim() && (!domainValid || duplicateDomain)"
            :aria-describedby="errorMessage ? 'host-entry-error' : undefined"
            type="text"
            class="editor-input mono-input"
            :placeholder="domainPlaceholder"
            :aria-label="t('desktop.hosts.entry.domainLabel')"
            spellcheck="false"
          />
        </label>

        <label class="stack-label">
          <span class="label-text">{{ t('desktop.hosts.entry.ipLabel') }}</span>
          <input
            v-model="ip"
            :aria-invalid="!!ip.trim() && !ipValid"
            :aria-describedby="errorMessage ? 'host-entry-error' : undefined"
            type="text"
            class="editor-input mono-input"
            :placeholder="ipPlaceholder"
            :aria-label="t('desktop.hosts.entry.ipLabel')"
            spellcheck="false"
          />
        </label>

        <label class="check-row">
          <input v-model="active" type="checkbox" class="switch-input" />
          <span>{{ t('desktop.hosts.entry.enableLabel') }}</span>
        </label>

        <p v-if="errorMessage" id="host-entry-error" class="form-error" role="alert">{{ errorMessage }}</p>

        <div class="form-keyline">
          <button v-if="isEdit" type="button" class="ghost-btn" @click="requestRemove">
            <v-icon :icon="mdiTrashCanOutline" size="16" aria-hidden="true" />
            <span>{{ t('desktop.hosts.entry.remove') }}</span>
          </button>
          <span class="grow"></span>
          <button type="button" class="primary-btn" :disabled="invalid" @click="save">
            {{ t('desktop.hosts.entry.save') }}
          </button>
        </div>

        <!-- 移除确认（Entry 稿：quiet 内联确认） -->
        <div v-if="confirmingRemove && host" class="confirm-box">
          <p class="confirm-text">{{ t('desktop.hosts.entry.removeConfirm') }}</p>
          <div class="confirm-actions">
            <button type="button" class="outline-btn" @click="confirmingRemove = false">
              {{ t('desktop.hosts.entry.cancel') }}
            </button>
            <button type="button" class="danger-btn" @click="confirmRemove">
              {{ t('desktop.hosts.entry.confirmRemove') }}
            </button>
          </div>
        </div>
      </div>

      <div class="editor-side">
        <h3 class="side-title">{{ t('desktop.hosts.entry.previewTitle') }}</h3>
        <pre class="preview-block mono">{{ previewLine }}</pre>
        <small class="side-hint">{{ t('desktop.hosts.entry.previewHint') }}</small>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { mdiArrowLeft, mdiTrashCanOutline } from '@mdi/js'
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import type { Group, HostEntry } from '@/types/hosts'

const { t } = useI18n()

const props = withDefaults(
  defineProps<{
    /** 目标分组（本地分组；远程订阅分组不进入编辑器） */
    group: Group
    /** null = 新增映射 */
    host?: HostEntry | null
  }>(),
  {
    host: null,
  }
)

const emit = defineEmits<{
  (e: 'cancel'): void
  (
    e: 'save',
    payload: {
      originalHost: HostEntry | null
      ip: string
      domain: string
      enabled: boolean
    }
  ): void
  (e: 'remove', host: HostEntry): void
}>()

const isEdit = computed(() => !!props.host)

const domain = ref('')
const ip = ref('')
const active = ref(true)
const confirmingRemove = ref(false)

watch(
  () => [props.group.name, props.host] as const,
  () => {
    domain.value = props.host?.domain ?? ''
    ip.value = props.host?.ip ?? ''
    active.value = props.host ? !props.host.disabled : true
    confirmingRemove.value = false
  },
  { immediate: true }
)

// 与设计稿一致的校验：完整域名 + 四段 0-255 IPv4
const domainValid = computed(() => /^[a-z0-9-]+([.][a-z0-9-]+)+$/i.test(domain.value.trim()))

const ipValid = computed(() => {
  const parts = ip.value.trim().split('.')
  return parts.length === 4 && parts.every(part => /^\d{1,3}$/.test(part) && Number(part) <= 255)
})

const duplicateDomain = computed(() => {
  const target = domain.value.trim()
  if (!target) return false
  return props.group.hosts.some(
    host => host.domain === target && (!props.host || host !== props.host)
  )
})

const errorMessage = computed(() => {
  if (domain.value.trim() && !domainValid.value) return t('desktop.hosts.entry.errorDomain')
  if (ip.value.trim() && !ipValid.value) return t('desktop.hosts.entry.errorIp')
  if (duplicateDomain.value) return t('desktop.hosts.entry.errorDuplicate')
  return ''
})

const invalid = computed(() => {
  const touched = domain.value.trim() !== '' && ip.value.trim() !== ''
  return !touched || !!errorMessage.value
})

const previewLine = computed(
  () => `${active.value ? '' : '# '}${ip.value.trim()}  ${domain.value.trim()}`
)

const domainPlaceholder = 'api.jedi.test'
const ipPlaceholder = '127.0.0.1'

function save() {
  if (invalid.value) return
  emit('save', {
    originalHost: props.host,
    ip: ip.value.trim(),
    domain: domain.value.trim(),
    enabled: active.value,
  })
}

function requestRemove() {
  if (!props.host) return
  confirmingRemove.value = !confirmingRemove.value
}

function confirmRemove() {
  if (!props.host) return
  emit('remove', props.host)
}
</script>

<style scoped>
.entry-editor {
  display: flex;
  flex-direction: column;
  gap: 16px;
  min-width: 0;
}

.editor-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}

.editor-title {
  margin: 0;
  font-size: 18px;
  font-weight: 600;
  color: var(--text);
  font-family: var(--jedi-font-ui);
}

.editor-subtitle {
  display: block;
  margin-top: 4px;
  font-size: 12px;
  color: var(--text-subtle);
}

.outline-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  min-height: 32px;
  padding: 0 12px;
  font-size: 13px;
  font-family: var(--jedi-font-ui);
  color: var(--text-muted);
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: 8px;
  cursor: pointer;
  transition: color var(--motion-fast), border-color var(--motion-fast);
}

.outline-btn:hover {
  color: var(--accent);
  border-color: rgb(var(--accent-rgb) / 0.5);
}

.outline-btn:focus-visible,
.ghost-btn:focus-visible,
.danger-btn:focus-visible,
.primary-btn:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.6);
  outline-offset: 1px;
}

.editor-stripe {
  display: flex;
  align-items: flex-start;
  gap: 20px;
  flex-wrap: wrap;
}

.editor-form {
  flex: 999 1 440px;
  min-width: 0;
}

.boxed {
  display: flex;
  flex-direction: column;
  gap: 14px;
  padding: 18px;
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: 12px;
}

.stack-label {
  display: flex;
  flex-direction: column;
  gap: 7px;
}

.label-text {
  font-size: 12px;
  font-weight: 600;
  color: var(--text-subtle);
}

.editor-input {
  width: 100%;
  min-height: 36px;
  padding: 6px 12px;
  font-size: 13px;
  color: var(--text);
  background: var(--bg-input);
  border: 1px solid var(--border);
  border-radius: 8px;
  outline: none;
  transition: border-color var(--motion-fast), box-shadow var(--motion-fast);
}

.editor-form .editor-input:focus {
  outline: none;
  border-color: var(--accent);
  box-shadow: 0 0 0 3px rgb(var(--accent-rgb) / 0.16);
}
.editor-form .editor-input[aria-invalid="true"] {
  border-color: var(--danger);
}
.editor-form .editor-input[aria-invalid="true"]:focus {
  box-shadow: 0 0 0 3px rgb(var(--danger-rgb) / 0.14);
}

.mono-input {
  font-family: var(--jedi-font-mono);
}

.check-row {
  display: flex;
  align-items: center;
  gap: 10px;
  font-size: 13px;
  color: var(--text);
  cursor: pointer;
}

/* 设计稿胶囊开关（原生 checkbox 定制） */
.switch-input {
  appearance: none;
  position: relative;
  width: 36px;
  height: 20px;
  margin: 0;
  border: none;
  border-radius: 999px;
  background: rgb(var(--ink-rgb) / 0.22);
  cursor: pointer;
  flex-shrink: 0;
  transition: background var(--motion-fast);
}

.switch-input::before {
  content: '';
  position: absolute;
  top: 2px;
  left: 2px;
  width: 16px;
  height: 16px;
  border-radius: 50%;
  background: #fff;
  box-shadow: 0 1px 2px rgb(var(--ink-rgb) / 0.3);
  transition: transform var(--motion-fast);
}

.switch-input:checked {
  background: var(--accent);
}

.switch-input:checked::before {
  transform: translateX(16px);
}

.switch-input:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

.form-error {
  margin: 0;
  font-size: 12px;
  color: var(--danger);
}

.form-keyline {
  display: flex;
  align-items: center;
  gap: 10px;
  padding-top: 14px;
  border-top: 1px solid var(--border);
}

.grow {
  flex: 1;
}

.primary-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  min-height: 32px;
  padding: 0 14px;
  font-size: 13px;
  font-weight: 600;
  font-family: var(--jedi-font-ui);
  color: var(--on-accent);
  background: var(--accent);
  border: none;
  border-radius: 8px;
  cursor: pointer;
  transition: background var(--motion-fast);
}

.primary-btn:hover:not(:disabled) {
  background: var(--accent-hover);
}

.primary-btn:disabled {
  opacity: 0.45;
  cursor: default;
}

.ghost-btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-height: 32px;
  padding: 0 10px;
  font-size: 13px;
  color: var(--text-muted);
  background: transparent;
  border: none;
  border-radius: 8px;
  cursor: pointer;
  transition: color var(--motion-fast), background var(--motion-fast);
}

.ghost-btn:hover {
  color: var(--danger);
  background: rgb(var(--danger-rgb) / 0.1);
}

.danger-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-height: 32px;
  padding: 0 12px;
  font-size: 13px;
  font-weight: 600;
  font-family: var(--jedi-font-ui);
  color: var(--danger);
  background: rgb(var(--danger-rgb) / 0.12);
  border: 1px solid rgb(var(--danger-rgb) / 0.35);
  border-radius: 8px;
  cursor: pointer;
  transition: background var(--motion-fast);
}

.danger-btn:hover {
  background: rgb(var(--danger-rgb) / 0.2);
}

.confirm-box {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 14px;
  background: var(--bg-elevated);
  border-radius: 10px;
}

.confirm-text {
  margin: 0;
  font-size: 13px;
  color: var(--text);
}

.confirm-actions {
  display: flex;
  align-items: center;
  gap: 8px;
}

.editor-side {
  flex: 1 1 255px;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.side-title {
  margin: 0;
  font-size: 15px;
  font-weight: 600;
  color: var(--text);
  font-family: var(--jedi-font-ui);
}

.preview-block {
  margin: 0;
  padding: 14px;
  background: var(--bg-elevated);
  border-radius: 10px;
  font-size: 13px;
  line-height: 1.9;
  color: var(--text);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

.side-hint {
  font-size: 12px;
  color: var(--text-subtle);
  line-height: 1.6;
}
</style>
