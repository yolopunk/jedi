<template>
  <section ref="panel" class="ocr-panel" :aria-label="t('screenshot.ocr.title')" :aria-busy="busy">
    <header class="ocr-head">
      <div class="ocr-heading">
        <h2>{{ t('desktop.capture.ocrPanel.result') }}</h2>
        <span class="ocr-badge">{{ t('screenshot.ocr.offlineBadge') }}</span>
      </div>
      <button
        class="ocr-tool"
        type="button"
        :disabled="busy"
        :title="t('desktop.capture.ocrPanel.reRecognize')"
        @click="recognize"
      >
        <v-icon :icon="mdiRefresh" size="14" aria-hidden="true" />
        {{ t('desktop.capture.ocrPanel.reRecognize') }}
      </button>
    </header>

    <div v-if="busy" class="ocr-body" role="status">
      <p class="ocr-note">{{ t('screenshot.ocr.loading') }}</p>
      <div class="runbar" aria-hidden="true"></div>
    </div>

    <div v-else-if="error && !draft" class="ocr-body">
      <v-alert type="error" variant="tonal" density="compact" role="alert">{{ error }}</v-alert>
      <div class="ocr-actions">
        <button class="ocr-btn primary" type="button" @click="recognize">{{ t('common.retry') }}</button>
      </div>
    </div>

    <div v-else class="ocr-body">
      <v-alert v-if="error" type="error" variant="tonal" density="compact" role="alert">{{ error }}</v-alert>
      <p class="ocr-subtitle">{{ t('desktop.capture.ocrPanel.subtitle') }}</p>
      <textarea
        v-model="text"
        class="ocr-result"
        rows="10"
        :aria-label="t('screenshot.ocr.result')"
        :placeholder="t('screenshot.ocr.empty')"
        spellcheck="false"
      ></textarea>
      <small class="ocr-count">{{ t('desktop.capture.ocrPanel.charCount', { count: text.length }) }}</small>
    </div>

    <footer class="ocr-foot">
      <span v-if="draft?.engine && !busy && !error" class="ocr-engine">
        {{ draft.engine }}<template v-if="draft.language"> · {{ draft.language }}</template>
      </span>
      <div class="ocr-actions">
        <button
          class="ocr-btn primary"
          type="button"
          :disabled="!text.trim() || copying || busy"
          @click="copy"
        >
          {{ copying ? t('screenshot.ocr.copying') : copied ? t('screenshot.ocr.copied') : t('desktop.capture.ocrPanel.copyText') }}
        </button>
        <button class="ocr-btn" type="button" :disabled="!text.trim() || busy" @click="ask">
          <v-icon :icon="mdiRobotOutline" size="14" aria-hidden="true" />
          {{ t('desktop.capture.quickLinks.ask') }}
        </button>
        <button class="ocr-btn" type="button" :title="t('desktop.capture.mark.annotateHint')" @click="emit('annotate')">
          <v-icon :icon="mdiPencilOutline" size="14" aria-hidden="true" />
          {{ t('desktop.capture.ocrPanel.annotate') }}
        </button>
      </div>
    </footer>
  </section>
</template>

<script setup lang="ts">
import { mdiPencilOutline, mdiRefresh, mdiRobotOutline } from '@mdi/js'
import { computed, onBeforeUnmount, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { openAsk } from '@/agent/desktopAsk'
import { copyScreenshotText, recognizeScreenshot } from '@/api/screenshot'

const props = defineProps<{ path: string }>()
const emit = defineEmits<{ annotate: [] }>()
const { t, te } = useI18n()
const panel = ref<HTMLElement | null>(null)
const busy = ref(false)
const draft = defineModel<Awaited<ReturnType<typeof recognizeScreenshot>> | null>({
  required: true,
})
const text = computed({
  get: () => draft.value?.text ?? '',
  set(value: string) {
    if (draft.value) draft.value = { ...draft.value, text: value }
    copied.value = false
    copyVersion++
  },
})
const error = ref('')
const copied = ref(false)
const copying = ref(false)
let copyVersion = 0
let copyTimer: number | undefined
let request = 0

async function recognize() {
  const version = ++request
  busy.value = true
  error.value = ''
  copyVersion++
  copied.value = false
  try {
    const result = await recognizeScreenshot(props.path)
    if (version !== request) return
    draft.value = result
  } catch (cause) {
    if (version !== request) return
    const key = `screenshot.ocr.errors.${String(cause)}`
    error.value = t(te(key) ? key : 'screenshot.ocr.errors.failed')
  } finally {
    if (version === request) busy.value = false
  }
}

async function copy() {
  if (copying.value || busy.value) return
  const version = ++copyVersion
  window.clearTimeout(copyTimer)
  copied.value = false
  error.value = ''
  copying.value = true
  try {
    await copyScreenshotText(text.value)
    if (version !== copyVersion) return
    copied.value = true
    copyTimer = window.setTimeout(() => {
      copied.value = false
    }, 2200)
  } catch {
    if (version === copyVersion) error.value = t('screenshot.ocr.errors.copyFailed')
  } finally {
    copying.value = false
  }
}

/** 把识别文本作为上下文带入截图问答；图片由用户主动附加并可预览，不自动发送 */
function ask() {
  openAsk({
    title: t('desktop.capture.ask.title'),
    text: text.value,
    imagePath: props.path,
  })
}

onMounted(() => panel.value?.scrollIntoView({ block: 'nearest' }))
if (!draft.value) void recognize()
onBeforeUnmount(() => {
  request++
  copyVersion++
  window.clearTimeout(copyTimer)
})
</script>

<style scoped>
.ocr-panel {
  width: 300px;
  flex: none;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  border-left: 1px solid var(--border);
  background: var(--bg);
}

.ocr-head {
  flex: none;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding: 13px 14px 11px;
  border-bottom: 1px solid var(--border);
}

.ocr-heading {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

h2 {
  margin: 0;
  font-size: 14px;
  font-weight: 600;
  letter-spacing: -0.2px;
}

.ocr-badge {
  flex: none;
  padding: 3px 8px;
  border-radius: 7px;
  background: var(--bg-elevated-2);
  color: var(--text-muted);
  font: 500 10px var(--jedi-font-ui);
}

.ocr-tool {
  flex: none;
  display: inline-flex;
  align-items: center;
  gap: 5px;
  height: 28px;
  padding: 0 10px;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: var(--text-muted);
  font: 500 11px var(--jedi-font-ui);
  cursor: pointer;
  transition: background var(--motion-fast), color var(--motion-fast);
}

.ocr-tool:hover:not(:disabled) {
  background: rgb(var(--accent-rgb) / 0.1);
  color: var(--accent);
}

.ocr-tool:disabled {
  opacity: 0.5;
  cursor: default;
}

.ocr-tool:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 1px;
}

.ocr-body {
  flex: 1;
  min-height: 0;
  padding: 13px 14px;
  overflow-y: auto;
}

.ocr-subtitle {
  margin: 0 0 10px;
  font-size: 10.5px;
  line-height: 1.7;
  color: var(--text-muted);
}

.ocr-note {
  margin: 0;
  font-size: 10.5px;
  line-height: 1.7;
  color: var(--text-muted);
}

/* 识别中的进度条：与设计稿一致的细条扫过动画 */
.runbar {
  height: 4px;
  overflow: hidden;
  margin-top: 12px;
  border-radius: 4px;
  background: rgb(var(--accent-rgb) / 0.14);
}

.runbar::before {
  content: '';
  display: block;
  width: 45%;
  height: 4px;
  border-radius: 4px;
  background: var(--accent);
  animation: ocr-working 1.1s ease-in-out infinite;
}

@keyframes ocr-working {
  from {
    transform: translateX(-105%);
  }
  to {
    transform: translateX(230%);
  }
}

/* 识别结果可编辑：校对后再复制或提问 */
.ocr-result {
  display: block;
  width: 100%;
  min-height: 0;
  padding: 10px 12px;
  border: 1px solid var(--border);
  border-radius: 10px;
  background: var(--bg);
  color: var(--text);
  font: 400 12px/1.75 var(--jedi-font-ui);
  resize: none;
  overflow-wrap: anywhere;
}

.ocr-result:focus {
  outline: 2px solid var(--accent);
  outline-offset: -1px;
}

.ocr-count {
  display: block;
  margin-top: 7px;
  font: 400 10px var(--jedi-font-mono);
  color: var(--text-muted);
}

.ocr-foot {
  flex: none;
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 12px 14px 14px;
  border-top: 1px solid var(--border);
  background: var(--bg-elevated);
}

.ocr-engine {
  font: 400 9.5px var(--jedi-font-mono);
  color: var(--text-muted);
}

.ocr-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.ocr-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  flex: 1 1 auto;
  height: 34px;
  padding: 0 12px;
  border: 1px solid var(--border);
  border-radius: 9px;
  background: var(--bg);
  color: var(--text-muted);
  font: 500 11.5px var(--jedi-font-ui);
  cursor: pointer;
  transition: background var(--motion-fast), color var(--motion-fast), border-color var(--motion-fast);
}

.ocr-btn:hover:not(:disabled) {
  background: rgb(var(--accent-rgb) / 0.1);
  border-color: rgb(var(--accent-rgb) / 0.4);
  color: var(--accent);
}

.ocr-btn.primary {
  border-color: var(--accent);
  background: var(--accent);
  color: var(--on-accent);
  font-weight: 600;
}

.ocr-btn.primary:hover:not(:disabled) {
  background: var(--accent-hover);
  border-color: var(--accent-hover);
  color: var(--on-accent);
}

.ocr-btn:disabled {
  opacity: 0.5;
  cursor: default;
}

.ocr-btn:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 1px;
}

@media (max-width: 880px) {
  .ocr-panel {
    width: 100%;
    min-height: 360px;
    border-top: 1px solid var(--border);
    border-left: 0;
  }
}

@media (prefers-reduced-motion: reduce) {
  .runbar::before {
    animation: none;
  }
}
</style>
