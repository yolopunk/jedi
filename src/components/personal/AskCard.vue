<template>
  <!--
    用 Vuetify 对话框承载：从图库的 v-dialog 里打开时，它进入同一个浮层栈，
    一定显示在图库之上，并接管键盘焦点（下层对话框的焦点陷阱随之让位）。
    persistent：点击遮罩不关闭，Esc 由卡片自己处理为明确的「关闭问答」。
  -->
  <v-dialog
    :model-value="!!ask"
    persistent
    max-width="720"
    :content-props="overlayProps"
    @after-enter="focusQuestion"
  >
    <div
      v-if="ask"
      class="ask-layer"
      @keydown.esc.stop="close"
      @keydown.tab="cycleFocus"
    >
      <div class="ask-card">
        <header class="ask-head">
          <b>{{ t('desktop.home.ask.title') }}</b>
          <button
            type="button"
            class="ask-close"
            :aria-label="t('desktop.home.ask.close')"
            @click="close"
          >
            <v-icon :icon="mdiClose" size="18" />
          </button>
        </header>

        <!-- 待确认上下文：截图 / 文本摘录，逐项可见、可移除 -->
        <div v-if="hasContext" class="ask-context" :class="{ 'ask-context--broken': imageBroken }">
          <div class="ask-context-head">
            <span class="ask-context-name">
              {{ imageRemoved ? t('desktop.home.ask.imageRemoved') : contextName }}
            </span>
            <button
              v-if="ask.imagePath"
              type="button"
              class="ask-remove"
              @click="toggleImage"
            >
              {{ imageRemoved ? t('desktop.home.ask.restoreImage') : t('desktop.home.ask.removeImage') }}
            </button>
          </div>
          <img
            v-if="effectiveImage"
            class="ask-preview"
            :src="previewSrc"
            alt=""
            draggable="false"
            @load="imageReady = true"
            @error="imageBroken = true"
          />
          <p v-if="imageBroken && effectiveImage" class="ask-warn">
            {{ t('desktop.home.ask.imageMissing') }}
          </p>
          <label v-if="ask.text" class="ask-excerpt">
            <input v-model="includeExcerpt" type="checkbox" />
            {{ t('desktop.home.ask.includeExcerpt') }}
          </label>
          <p v-if="ask.text && includeExcerpt" class="ask-text">{{ ask.text }}</p>
        </div>

        <!-- 空上下文（顶栏快速问答）：不显示空白容器，明确说明未附带内容，由用户显式导入图片 -->
        <div v-else class="ask-empty">
          <p class="ask-empty-text">{{ t('desktop.home.ask.noContext') }}</p>
          <button
            type="button"
            class="ask-import"
            :disabled="importing"
            @click="importImage"
          >
            <v-icon :icon="mdiImagePlusOutline" size="16" aria-hidden="true" />
            {{ importing ? t('desktop.home.ask.importing') : t('desktop.home.ask.importImage') }}
          </button>
          <small class="ask-import-hint">{{ t('desktop.home.ask.importHint') }}</small>
        </div>
        <p v-if="importError" class="ask-warn" role="alert">{{ importError }}</p>

        <label class="ask-question">
          <span>{{ t('desktop.home.ask.questionLabel') }}</span>
          <textarea
            ref="questionEl"
            v-model="question"
            rows="2"
            :placeholder="t('desktop.home.ask.questionPlaceholder')"
            :aria-label="t('desktop.home.ask.questionLabel')"
            @keydown="onQuestionKeydown"
          ></textarea>
        </label>

        <footer class="ask-foot">
          <small>{{ footHint }}</small>
          <button
            type="button"
            class="ask-send"
            :disabled="!canSend"
            @click="submit"
          >
            {{ hasImage ? t('desktop.home.ask.sendImage') : t('desktop.home.ask.send') }}
            <v-icon :icon="mdiArrowUp" size="18" />
          </button>
        </footer>
      </div>
    </div>
  </v-dialog>
</template>

<script setup lang="ts">
import { mdiArrowUp, mdiClose, mdiImagePlusOutline } from '@mdi/js'
import { convertFileSrc } from '@tauri-apps/api/core'
import { computed, nextTick, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { dismissAsk, pendingAsk, sendAsk } from '@/agent/desktopAsk'
import { importScreenshot } from '@/api/screenshot'
import { useAiChatStore } from '@/stores/aiChat'

// 桌面问答卡片（Quick / ShotAI 设计稿）：呈现 openAsk 带入的待确认上下文。
// 只有用户在这里显式点击发送，内容才会进入聊天页；关闭/移除都不发送。
const { t } = useI18n()

const question = ref('')
const imageBroken = ref(false)
const imageReady = ref(false)
const includeExcerpt = ref(true)
/** 被用户显式移除的截图路径；null 表示未移除过。 */
const removedImagePath = ref<string | null>(null)
const questionEl = ref<HTMLTextAreaElement | null>(null)
const importing = ref(false)
const importError = ref('')

const ask = pendingAsk

/**
 * Vuetify 渲染的内容元素拿不到本组件的 scoped 样式（组件规范要求样式必须 scoped），
 * 尺寸与边距用内联样式交给它；配色全部沿用卡片自己的主题变量。
 */
const overlayProps = computed(() => ({
  'aria-label': t('desktop.home.ask.title'),
  class: 'ask-overlay',
  style: { width: 'calc(100% - 32px)', maxHeight: 'calc(100% - 32px)' },
}))

/** 来源是否带了任何上下文（截图 / 文字摘录 / 标题）；空上下文时不渲染上下文盒。 */
const hasContext = computed(() =>
  Boolean(ask.value && (ask.value.imagePath || ask.value.text || ask.value.title))
)

/** 实际参与本次问答的截图路径（被移除后即不存在）。 */
const effectiveImage = computed(() => {
  const path = ask.value?.imagePath
  return path && path !== removedImagePath.value ? path : undefined
})
const hasImage = computed(
  () => Boolean(effectiveImage.value) && imageReady.value && !imageBroken.value
)
// 导入图片进行中不允许发送：避免把一次尚未落定的附件漏发出去
const canSend = computed(
  () =>
    question.value.trim().length > 0 &&
    !importing.value &&
    (!effectiveImage.value || hasImage.value)
)
/** 「已移除截图」仅指来源带图但被用户移除；来源本无图不算。 */
const imageRemoved = computed(() => Boolean(ask.value?.imagePath) && !effectiveImage.value)
/** 没有任何附带内容（截图与摘录都不参与）时，提示语明确说明这一点。 */
const footHint = computed(() =>
  effectiveImage.value || (ask.value?.text && includeExcerpt.value)
    ? t('desktop.home.ask.hint')
    : t('desktop.home.ask.hintNoImage')
)

const contextName = computed(() => {
  const path = effectiveImage.value
  if (path) return path.split(/[\\/]/).pop() || path
  return ask.value?.title || ''
})

const previewSrc = computed(() => {
  return effectiveImage.value ? convertFileSrc(effectiveImage.value) : ''
})

// 会话序号：每次关闭或换上下文递增。迟到的导入结果据此丢弃，
// 不会把一张图片带到另一个问题上。
let session = 0
// 给当前问题补上导入的图片时置位：这次上下文变化不清空已输入的问题
let keepQuestion = false

watch(ask, async (value, old) => {
  imageReady.value = false
  imageBroken.value = false
  if (!(keepQuestion && value && old)) {
    includeExcerpt.value = true
    removedImagePath.value = null
    question.value = ''
  }
  keepQuestion = false
  importError.value = ''
  session += 1
  if (value) {
    await nextTick()
    questionEl.value?.focus({ preventScroll: true })
  }
})

/** 对话框入场完成后把焦点交给提问框（同一对话框内换上下文由上面的 watch 处理）。 */
function focusQuestion(): void {
  questionEl.value?.focus({ preventScroll: true })
}

function cycleFocus(event: KeyboardEvent): void {
  const layer = event.currentTarget as HTMLElement
  const controls = layer.querySelectorAll<HTMLElement>('button:enabled, textarea, input:enabled')
  const first = controls[0]
  const last = controls[controls.length - 1]
  if (!first || !last) return
  if (event.shiftKey ? event.target === first : event.target === last) {
    event.preventDefault()
    ;(event.shiftKey ? last : first).focus()
  }
}

function toggleImage(): void {
  imageReady.value = false
  imageBroken.value = false
  removedImagePath.value = imageRemoved.value ? null : (ask.value?.imagePath ?? null)
}

/**
 * 用户显式导入图片：importScreenshot 会弹出系统文件选择器，并把选中的图片存入截图库。
 * 取消选择返回空串；导入期间卡片被关闭或换了上下文，则结果不再附加到任何问题上。
 */
async function importImage(): Promise<void> {
  if (importing.value || !ask.value) return
  const started = session
  importing.value = true
  importError.value = ''
  try {
    const path = await importScreenshot()
    if (!path || started !== session || !ask.value) return
    keepQuestion = true
    pendingAsk.value = { ...ask.value, imagePath: path }
  } catch (error) {
    if (started === session) {
      importError.value = t('desktop.home.ask.importFailed', {
        message: error instanceof Error ? error.message : String(error),
      })
    }
  } finally {
    importing.value = false
  }
}

function close(): void {
  question.value = ''
  // 作废在途的导入：关闭后到达的图片不带入任何问题
  session += 1
  dismissAsk()
}

function submit(): void {
  // sendAsk 校验问题非空；失败时保持卡片打开让用户继续输入。
  if (!canSend.value) return
  if (
    sendAsk(
      question.value,
      { image: hasImage.value, excerpt: includeExcerpt.value },
      useAiChatStore().currentSessionId
    )
  ) {
    question.value = ''
  }
}

function onQuestionKeydown(event: KeyboardEvent): void {
  // 与首页编辑器一致：Enter 发送，Shift + Enter 换行；输入法组合中不触发。
  if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) {
    event.preventDefault()
    submit()
  }
}
</script>

<style scoped>
/* 由 Vuetify 对话框负责定位与遮罩；本层只承载键盘处理与卡片排版 */
.ask-layer {
  display: block;
  min-width: 0;
}

.ask-card {
  display: flex;
  flex-direction: column;
  gap: 16px;
  width: 100%;
  max-height: min(86vh, 720px);
  padding: 24px;
  border: 1px solid var(--border);
  border-radius: 24px;
  background: var(--bg);
  color: var(--text);
  box-shadow: var(--shadow-dialog, var(--shadow-lg));
  overflow-y: auto;
  font-family: var(--jedi-font-ui);
}

.ask-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.ask-head b {
  font-size: 16px;
  font-weight: 600;
}

.ask-close {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 40px;
  min-height: 40px;
  padding: 0;
  border: 0;
  border-radius: 10px;
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
}

.ask-close:hover {
  background: rgb(var(--text-rgb) / 0.06);
  color: var(--text);
}

/* 待确认上下文盒：设计稿的深色 mono 盒 */
.ask-context {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 16px;
  border: 1px solid var(--border-strong);
  border-radius: 14px;
  background: var(--bg-elevated);
  min-width: 0;
}

.ask-context-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.ask-context-name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-family: var(--jedi-font-mono);
  font-size: 13px;
  color: var(--accent);
}

.ask-remove {
  flex-shrink: 0;
  padding: 6px 10px;
  border: 0;
  border-radius: 8px;
  background: transparent;
  color: var(--text-muted);
  font: inherit;
  font-size: 13px;
  cursor: pointer;
}

.ask-remove:hover {
  background: rgb(var(--text-rgb) / 0.08);
  color: var(--text);
}

.ask-preview {
  max-width: 100%;
  max-height: 320px;
  border-radius: 10px;
  border: 1px solid var(--border);
  object-fit: contain;
}

.ask-context--broken .ask-preview {
  display: none;
}

.ask-warn {
  margin: 0;
  font-size: 13px;
  color: var(--warning);
}

/* 空上下文：一句话说明 + 显式导入入口（导入会存入图库，照实标注） */
.ask-empty {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 8px;
  padding: 14px 16px;
  border: 1px dashed var(--border-strong);
  border-radius: 14px;
  min-width: 0;
}

.ask-empty-text {
  margin: 0;
  font-size: 13px;
  line-height: 1.6;
  color: var(--text-muted);
}

.ask-import {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-height: 34px;
  padding: 0 12px;
  border: 1px solid var(--border-strong);
  border-radius: 9px;
  background: var(--bg);
  color: var(--text);
  font: inherit;
  font-size: 13px;
  font-weight: 500;
  cursor: pointer;
  transition: border-color var(--motion-fast) ease, color var(--motion-fast) ease;
}

.ask-import:hover:enabled {
  border-color: var(--accent);
  color: var(--accent);
}

.ask-import:disabled {
  opacity: 0.55;
  cursor: default;
}

.ask-import:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

.ask-import-hint {
  font-size: 12px;
  line-height: 1.5;
  color: var(--text-muted);
}

.ask-excerpt { display: flex; gap: 8px; align-items: center; font-size: 13px; cursor: pointer; }

.ask-text {
  margin: 0;
  font-family: var(--jedi-font-mono);
  font-size: 12px;
  line-height: 1.8;
  color: var(--text-muted);
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  max-height: 180px;
  overflow-y: auto;
}

.ask-question {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.ask-question > span {
  font-size: 13px;
  color: var(--text-muted);
}

.ask-question textarea {
  width: 100%;
  padding: 10px 13px;
  border: 1px solid var(--border-strong);
  border-radius: 10px;
  background: var(--bg);
  color: inherit;
  font: inherit;
  resize: none;
}

.ask-question textarea:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 0;
}

.ask-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}

.ask-foot small {
  font-size: 12px;
  color: var(--text-muted);
}

.ask-send {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-height: 44px;
  padding: 0 18px;
  border: 0;
  border-radius: 12px;
  background: var(--accent);
  color: var(--on-accent, #fff);
  font: inherit;
  font-weight: 600;
  cursor: pointer;
  transition: filter var(--motion-fast) ease, opacity var(--motion-fast) ease;
}

.ask-send:hover:enabled {
  filter: brightness(0.92);
}

.ask-send:disabled {
  opacity: 0.45;
  cursor: default;
}

.ask-send:focus-visible,
.ask-remove:focus-visible,
.ask-close:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

@media (max-height: 760px) {
  .ask-card { padding: 16px; gap: 12px; max-height: calc(100vh - 64px); }
  .ask-context { gap: 6px; padding: 10px 14px; min-height: 0; overflow: auto; }
  .ask-preview { max-height: 30vh; flex: none; }
  .ask-text { max-height: 15vh; flex: none; }
  .ask-question, .ask-foot, .ask-head, .ask-empty { flex: none; }
}

@media (max-width: 560px) {
  .ask-card {
    padding: 16px;
    border-radius: 18px;
  }
}

@media (prefers-reduced-motion: reduce) {
  .ask-card {
    animation: none;
  }
}
</style>
