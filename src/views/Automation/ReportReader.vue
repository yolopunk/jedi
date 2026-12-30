<template>
  <section
    ref="rootEl"
    class="report"
    role="region"
    tabindex="-1"
    :aria-label="t('desktop.tasks.readerLabel')"
    @keydown="onKeydown"
  >
    <div class="report-scroll">
      <article class="report-page">
        <div class="report-top">
          <span class="report-state" :class="statusTone" data-testid="automation-report-state">
            <v-icon :icon="statusIcon" size="17" aria-hidden="true" />
            {{ stateText }}
          </span>
          <div class="report-nav">
            <button
              v-if="canFollowUp"
              type="button"
              class="agents-button quiet"
              data-testid="automation-report-open-group"
              @click="emit('openGroup')"
            >
              {{ t('desktop.tasks.openConversation') }}
            </button>
            <button
              type="button"
              class="agents-button quiet"
              data-testid="automation-report-back"
              @click="emit('close')"
            >
              <v-icon :icon="mdiArrowLeft" size="16" aria-hidden="true" />
              {{ t('desktop.tasks.reader.back') }}
            </button>
          </div>
        </div>

        <h1 class="report-title">{{ run.name }}</h1>

        <dl class="report-meta">
          <div>
            <dt>{{ t('desktop.tasks.reader.source') }}</dt>
            <dd>{{ triggerLabel }} · {{ groupName }} · {{ authorName }}</dd>
          </div>
          <div>
            <dt>{{ t('desktop.tasks.reader.dueAt') }}</dt>
            <dd>{{ dueTime }}</dd>
          </div>
          <div v-if="finishedTime">
            <dt>{{ t('desktop.tasks.reader.finishedAt') }}</dt>
            <dd>{{ finishedTime }}</dd>
          </div>
        </dl>

        <p v-if="run.error" class="agents-field-error" role="alert">
          {{ t('desktop.tasks.errorLabel') }}: {{ run.error }}
        </p>

        <!-- 正文只来自这条运行的真实输出：有 Markdown 结构时走与聊天相同的净化管线；
             无结构文本原样安全展示。链接不跳转，也不补任何画板里的演示内容。 -->
        <div v-if="html" class="report-body" v-html="html" />
        <p v-else class="report-body report-plain">{{ run.output }}</p>
      </article>
    </div>

    <form v-if="canFollowUp" class="report-ask" @submit.prevent="submit">
      <textarea
        v-model="question"
        class="report-input"
        rows="2"
        :placeholder="t('desktop.tasks.reader.followupPlaceholder')"
        :aria-label="t('desktop.tasks.reader.followupLabel')"
        @keydown="onQuestionKeydown"
      ></textarea>
      <div class="report-ask-row">
        <small class="report-ask-hint">{{ t('desktop.tasks.reader.followupHint') }}</small>
        <button
          type="submit"
          class="agents-button primary"
          data-testid="automation-report-followup"
          :disabled="!question.trim()"
        >
          {{ t('desktop.tasks.followup') }}
        </button>
      </div>
    </form>
    <div v-else class="report-ask">
      <p class="report-ask-hint">{{ t('desktop.tasks.reader.noConversation') }}</p>
    </div>
  </section>
</template>

<script setup lang="ts">
import { mdiArrowLeft, mdiCheck, mdiClockOutline } from '@mdi/js'
import { computed, nextTick, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import type { Run } from '@/api/personalTasks'
import { createMarkdownRenderer, renderSafe } from '@/utils/markdown'

/**
 * 报告阅读视图（Report 画板）：居中独立阅读一条已完成运行的真实输出。
 * 追问只把问题交给父级去预填原对话的草稿（绑定该运行与原作者），这里不发送任何消息。
 */
const props = defineProps<{
  run: Run
  statusLabel: string
  /** 面板按运行状态给出的色调类名（is-ok / is-warn / is-muted / is-live） */
  statusTone: string
  triggerLabel: string
  groupName: string
  authorName: string
  dueTime: string
  finishedTime: string
  /** 原对话存在时才提供追问与回到原对话 */
  canFollowUp: boolean
}>()
const emit = defineEmits<{
  close: []
  openGroup: []
  followup: [text: string]
}>()
const { t } = useI18n()

const rootEl = ref<HTMLElement | null>(null)
const question = ref('')

const stateText = computed(() => {
  const time = props.finishedTime || props.dueTime
  return time ? `${time} · ${props.statusLabel}` : props.statusLabel
})
const statusIcon = computed(() => (props.run.status === 'completed' ? mdiCheck : mdiClockOutline))

// 阅读视图不提供跳转：链接按「文字（地址）」呈现，既不在应用内导航，也不打开外部程序。
const reportMd = createMarkdownRenderer()
let pendingHref = ''
reportMd.renderer.rules.link_open = (tokens, idx) => {
  const href = tokens[idx]?.attrGet('href') ?? ''
  const inner = tokens[idx + 1]
  const bare =
    inner?.type === 'text' && tokens[idx + 2]?.type === 'link_close' && inner.content === href
  pendingHref = bare ? '' : href
  return ''
}
reportMd.renderer.rules.link_close = () => {
  const href = pendingHref
  pendingHref = ''
  return href ? ` (${reportMd.utils.escapeHtml(href)})` : ''
}

/** 标题、列表、引用、表格、代码、强调、链接：命中任一结构才按 Markdown 渲染。 */
const MARKDOWN_HINT =
  /(^|\n)\s*(?:#{1,6}\s|[-*+]\s|\d{1,3}[.)]\s|>\s|\|.*\|\s*$)|```|`[^`\n]+`|(?:\*\*|__)[^\n]+?(?:\*\*|__)|\[[^\]\n]+\]\([^)\s]+\)/
function looksLikeMarkdown(text: string): boolean {
  return MARKDOWN_HINT.test(text)
}
const html = computed(() =>
  looksLikeMarkdown(props.run.output) ? renderSafe(reportMd, props.run.output) : ''
)

function submit() {
  const text = question.value.trim()
  if (!text || !props.canFollowUp) return
  emit('followup', text)
}

/** 输入框内 Enter 追问、Shift + Enter 换行；输入法合成中的 Enter 不算确认。 */
function onQuestionKeydown(e: KeyboardEvent) {
  if (e.key !== 'Enter' || e.shiftKey || e.isComposing) return
  e.preventDefault()
  submit()
}

/** Escape 返回自动化列表（保留详情）；输入法合成中不处理。 */
function onKeydown(e: KeyboardEvent) {
  if (e.key !== 'Escape' || e.isComposing || e.repeat) return
  e.preventDefault()
  emit('close')
}

onMounted(async () => {
  await nextTick()
  // 焦点落在阅读视图本身：读屏先读标题，Tab 再到返回与追问
  rootEl.value?.focus({ preventScroll: true })
})
</script>

<style scoped>
.report {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.report:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: -2px;
}

.report-scroll {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
}

/* 画板 .digest：居中单栏，最大 820px */
.report-page {
  width: 100%;
  max-width: 820px;
  margin: 0 auto;
  padding: 12px 28px 28px;
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.report-top {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px 14px;
}

.report-state {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  font-size: 13px;
  font-weight: 600;
}

.report-state.is-ok {
  color: var(--success);
}

.report-state.is-warn {
  color: var(--warning);
}

.report-state.is-muted {
  color: var(--text-muted);
}

.report-state.is-live {
  color: var(--accent);
}

.report-nav {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}

.report-title {
  margin: 0;
  font-size: 26px;
  font-weight: 650;
  letter-spacing: -0.7px;
  line-height: 1.3;
  overflow-wrap: anywhere;
}

.report-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 6px 22px;
  margin: 0;
  font-size: 12.5px;
}

.report-meta div {
  display: flex;
  gap: 6px;
}

.report-meta dt {
  color: var(--text-muted);
}

.report-meta dd {
  margin: 0;
  color: var(--text);
  overflow-wrap: anywhere;
}

/* 正文 */
.report-body {
  margin: 0;
  font-size: 15px;
  line-height: 1.8;
  color: var(--text);
  overflow-wrap: anywhere;
}

.report-plain {
  white-space: pre-wrap;
}

.report-body :deep(h1),
.report-body :deep(h2),
.report-body :deep(h3),
.report-body :deep(h4),
.report-body :deep(h5),
.report-body :deep(h6) {
  margin: 18px 0 8px;
  font-size: 17px;
  font-weight: 650;
  line-height: 1.4;
}

.report-body :deep(h1) {
  font-size: 20px;
}

.report-body :deep(p),
.report-body :deep(ul),
.report-body :deep(ol),
.report-body :deep(blockquote),
.report-body :deep(table),
.report-body :deep(pre) {
  margin: 0 0 12px;
}

.report-body :deep(ul),
.report-body :deep(ol) {
  padding-left: 22px;
}

.report-body :deep(blockquote) {
  padding: 6px 14px;
  border-left: 3px solid rgb(var(--accent-rgb) / 0.45);
  color: var(--text-muted);
}

.report-body :deep(code) {
  padding: 1px 5px;
  border-radius: 5px;
  background: rgb(var(--ink-rgb) / 0.07);
  font-family: var(--jedi-font-mono);
  font-size: 0.9em;
}

.report-body :deep(pre) {
  padding: 12px 14px;
  border: 1px solid var(--border);
  border-radius: 10px;
  background: var(--bg-elevated);
  overflow: auto;
  white-space: pre;
}

.report-body :deep(pre code) {
  padding: 0;
  background: transparent;
}

.report-body :deep(table) {
  border-collapse: collapse;
  font-size: 13.5px;
}

.report-body :deep(th),
.report-body :deep(td) {
  padding: 6px 10px;
  border: 1px solid var(--border);
  text-align: left;
}

.report-body :deep(hr) {
  margin: 16px 0;
  border: 0;
  border-top: 1px solid var(--border);
}

.report-body :deep(a) {
  color: inherit;
  text-decoration: none;
  cursor: text;
}

/* 底部追问栏 */
.report-ask {
  flex-shrink: 0;
  width: 100%;
  max-width: 820px;
  margin: 0 auto;
  padding: 12px 28px 16px;
  border-top: 1px solid var(--border);
  background: var(--bg);
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.report-ask-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 6px 14px;
}

.report-ask-row .agents-button {
  flex-shrink: 0;
}

.report-ask-hint {
  margin: 0;
  color: var(--text-muted);
  font-size: 11.5px;
  line-height: 1.6;
}

.report-input {
  width: 100%;
  min-height: 60px;
  padding: 9px 12px;
  border: 1px solid var(--border);
  border-radius: 10px;
  background: var(--bg);
  color: var(--text);
  font: inherit;
  font-size: 13.5px;
  line-height: 1.6;
  resize: vertical;
}

.report-input:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 1px;
}

@media (max-width: 620px) {
  .report-page,
  .report-ask {
    padding-inline: 14px;
  }

  .report-title {
    font-size: 22px;
  }
}
</style>
