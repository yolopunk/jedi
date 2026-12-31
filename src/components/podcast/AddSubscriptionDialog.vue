<template>
  <v-dialog
    :model-value="modelValue"
    max-width="560"
    :persistent="resolving || submitting"
    :aria-label="$t('desktop.pod.addTitle')"
    @after-enter="urlInputRef?.focus()"
    @update:model-value="v => !v && requestClose()"
  >
    <div class="add-sub-sheet">
      <!-- 头部（Sub.dc.html：标题 + 副标题 + 返回） -->
      <div class="sheet-head">
        <div class="sheet-heading">
          <h2>{{ $t('desktop.pod.addTitle') }}</h2>
          <small>{{ $t('desktop.pod.addSubtitle') }}</small>
        </div>
        <button
          type="button"
          class="pod-icon-btn"
          :aria-label="$t('common.close')"
          :disabled="resolving || submitting"
          @click="requestClose"
        >
          <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M5 5L19 19M5 19L19 5" /></svg>
        </button>
      </div>

      <div class="sheet-body">
        <!-- Tabs（Sub.dc.html：RSS 地址 / 导入 OPML） -->
        <div class="tabs" role="tablist" :aria-label="$t('desktop.pod.addTitle')" @keydown="navigateTabs">
          <button
            v-for="opt in modes"
            :disabled="resolving || submitting"
            :key="opt.value"
            type="button"
            role="tab"
            class="tab"
            :class="{ selected: mode === opt.value }"
            :aria-selected="mode === opt.value"
            :tabindex="mode === opt.value ? 0 : -1"
            @click="switchMode(opt.value)"
          >
            <svg v-if="opt.value === 'paste'" aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M17 10A7 7 0 1 1 3 10A7 7 0 1 1 17 10M15 15L21 21" /></svg>
            <svg v-else aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M5 3H14L19 8V21H5ZM14 3V8H19M9 12H15M9 16H14" /></svg>
            <span>{{ opt.label }}</span>
          </button>
        </div>

        <!-- RSS 地址 -->
        <div v-if="mode === 'paste'" class="rss-pane">
          <label class="field-label" for="feed-url-input">
            {{ $t('desktop.pod.feedUrlLabel') }}
          </label>
          <input
            id="feed-url-input"
            ref="urlInputRef"
            v-model="feedUrl"
            type="text"
            class="url-input"
            :class="{ 'has-error': urlError }"
            :aria-invalid="!!urlError"
            :aria-describedby="statusLine ? 'feed-url-status' : undefined"
            :placeholder="t('podcast.feedUrlPlaceholder')"
            autocomplete="off"
            spellcheck="false"
            :disabled="resolving"
            @keydown.enter.prevent="resolveNow"
            @input="onUrlInput"
          />

          <!-- 状态行 -->
          <div v-if="statusLine" id="feed-url-status" role="status" class="status-line" :class="statusKind">
            <svg v-if="statusKind === 'ok'" aria-hidden="true" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 12L10 18 20 6" /></svg>
            <svg v-else-if="statusKind === 'loading'" aria-hidden="true" class="spinning" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 11A8 8 0 1 0 19 16M20 4V11H13" /></svg>
            <svg v-else-if="statusKind === 'error'" aria-hidden="true" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3L22 20H2ZM12 10V14M12 17H12.01" /></svg>
            <span>{{ statusLine }}</span>
          </div>

          <!-- 预览卡 / skeleton（Sub.dc.html .box 预览） -->
          <div v-if="resolving" class="preview-card skeleton">
            <div class="skel cover"></div>
            <div class="skel-lines">
              <div class="skel l1"></div>
              <div class="skel l2"></div>
              <div class="skel l3"></div>
            </div>
          </div>
          <div v-else-if="resolvedSub" class="preview-card">
            <span class="preview-cover">
              <img v-if="resolvedSub.image_url" :src="resolvedSub.image_url" alt="" />
              <span v-else class="preview-cover-fallback" aria-hidden="true">📻</span>
            </span>
            <div class="preview-info">
              <h3 class="preview-title">{{ resolvedSub.title }}</h3>
              <small class="preview-meta">
                <span v-if="resolvedSub.author">{{ resolvedSub.author }}</span>
                <span v-if="resolvedSub.author && resolvedSub.pay_type !== 'FREE'">·</span>
                <span v-if="resolvedSub.pay_type !== 'FREE'" class="paid-badge">
                  {{ $t('podcast.paidEpisodes', { count: resolvedSub.paid_episode_count }) }}
                </span>
              </small>
              <small class="preview-rss mono">{{ shorten(resolvedSub.rss_url, 52) }}</small>
            </div>
            <span class="free-badge" :class="{ paid: resolvedSub.pay_type !== 'FREE' }">
              {{ resolvedSub.pay_type === 'FREE' ? 'FREE' : $t('podcast.paid') }}
            </span>
          </div>

          <!-- 帮助 + 预览按钮（设计稿 between 行） -->
          <div class="between-row">
            <a class="help-link" href="#" @click.prevent="openRssHelp">
              {{ $t('podcast.howToFindRss') }}
            </a>
            <button
              type="button"
              class="pod-btn outline"
              :disabled="!feedUrl.trim() || resolving"
              @click="resolveNow"
            >
              <svg aria-hidden="true" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" :class="{ spinning: resolving }"><path d="M20 11A8 8 0 1 0 19 16M20 4V11H13" /></svg>
              <span>{{ resolving ? t('desktop.pod.previewing') : t('desktop.pod.previewButton') }}</span>
            </button>
          </div>
        </div>

        <!-- OPML 导入 -->
        <div v-else class="opml-pane">
          <div class="quiet">
            <b>{{ $t('desktop.pod.opmlHeading') }}</b>
            <p>{{ $t('desktop.pod.opmlBody') }}</p>
          </div>
          <div class="input-wrapper">
            <v-file-input
              v-model="opmlFile"
              class="console-file-input"
              :label="$t('podcast.opmlFile')"
              variant="plain"
              density="compact"
              accept=".opml,.xml"
              :error-messages="opmlError"
              hide-details
            />
          </div>
          <OpmlExportGuide />
        </div>
      </div>

      <!-- 底部动作 -->
      <div class="sheet-actions">
        <button type="button" class="pod-btn outline" :disabled="resolving || submitting" @click="requestClose">
          {{ $t('common.cancel') }}
        </button>
        <button type="button" class="pod-btn primary" :disabled="!canSubmit" @click="submit">
          <svg v-if="submitting" aria-hidden="true" class="spinning" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M20 11A8 8 0 1 0 19 16M20 4V11H13" /></svg>
          <span>{{ submitLabel }}</span>
        </button>
      </div>
    </div>
  </v-dialog>
</template>

<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import {
  importOpml,
  type OpmlImportResult,
  type PodcastSubscription,
  resolveSubscription,
} from '@/api/podcast'
import { navigateTabs } from '@/components/common/tabNavigation'
import OpmlExportGuide from '@/components/podcast/OpmlExportGuide.vue'

const props = defineProps<{
  modelValue: boolean
  subscriptions: PodcastSubscription[]
  initialUrl?: string
}>()

const emit = defineEmits<{
  (e: 'update:modelValue', value: boolean): void
  (e: 'resolved', sub: PodcastSubscription): void
  (e: 'imported', result: OpmlImportResult): void
}>()

const { t } = useI18n()

type Mode = 'paste' | 'opml'
const mode = ref<Mode>('paste')
const feedUrl = ref('')
const urlError = ref('')
const resolvedSub = ref<PodcastSubscription | null>(null)
const resolving = ref(false)
const submitting = ref(false)
const opmlFile = ref<File | File[] | null>(null)
const opmlError = ref('')
const urlInputRef = ref<HTMLInputElement | null>(null)

const modes = computed(() => [
  { value: 'paste' as Mode, label: t('desktop.pod.tabRss') },
  { value: 'opml' as Mode, label: t('desktop.pod.tabOpml') },
])

const isXiaoyuzhou = (u: string) => u.includes('xiaoyuzhoufm.com')

const statusKind = computed<'ok' | 'loading' | 'error' | ''>(() => {
  if (resolving.value) return 'loading'
  if (urlError.value) return 'error'
  if (resolvedSub.value) return 'ok'
  return ''
})

const statusLine = computed(() => {
  if (resolving.value) return t('podcast.resolvingFeed')
  if (urlError.value) return urlError.value
  if (resolvedSub.value) {
    return isXiaoyuzhou(feedUrl.value.trim())
      ? t('podcast.resolvedFromXiaoyuzhou')
      : t('podcast.feedValid')
  }
  return ''
})

const canSubmit = computed(() => {
  if (submitting.value) return false
  if (mode.value === 'paste') return !!resolvedSub.value
  return !!opmlFile.value
})

const submitLabel = computed(() => {
  if (mode.value === 'paste') {
    return submitting.value ? t('podcast.subscribing') : t('podcast.subscribe')
  }
  return submitting.value ? t('podcast.importing') : t('podcast.import')
})

function switchMode(m: Mode) {
  if (resolving.value) return
  mode.value = m
}

function reset() {
  mode.value = 'paste'
  feedUrl.value = ''
  urlError.value = ''
  resolvedSub.value = null
  resolving.value = false
  submitting.value = false
  opmlFile.value = null
  opmlError.value = ''
}

function requestClose() {
  if (resolving.value || submitting.value) return
  emit('update:modelValue', false)
}

function shorten(u: string, max: number) {
  return u.length > max ? `${u.slice(0, max - 1)}…` : u
}

function onUrlInput() {
  // 编辑即清空上一次校验结果，避免残留错误/预览
  urlError.value = ''
  resolvedSub.value = null
}

async function resolveNow() {
  cancelPreview()
  const url = feedUrl.value.trim()
  if (!props.modelValue || mode.value !== 'paste' || !url || resolving.value) return

  urlError.value = ''
  resolvedSub.value = null
  resolving.value = true
  try {
    resolvedSub.value = await resolveSubscription(url)
  } catch (e: unknown) {
    const msg = e instanceof Error ? e.message : String(e)
    urlError.value = isXiaoyuzhou(url)
      ? t('podcast.noRssExposed')
      : t('podcast.resolveFailed', { message: shorten(msg, 80) })
  } finally {
    resolving.value = false
  }
}

// 粘贴链接后自动校验（去掉常见前后空白即触发）
let autoResolveTimer: ReturnType<typeof setTimeout> | undefined
function cancelPreview() {
  clearTimeout(autoResolveTimer)
  autoResolveTimer = undefined
}

watch([feedUrl, mode, () => props.modelValue], ([value, tab, open], _, onCleanup) => {
  if (!open || tab !== 'paste' || resolvedSub.value || !/^https?:\/\//i.test(value.trim())) return
  autoResolveTimer = setTimeout(resolveNow, 400)
  onCleanup(cancelPreview)
})

async function submit() {
  if (!canSubmit.value) return

  if (mode.value === 'paste' && resolvedSub.value) {
    const sub = resolvedSub.value
    if (props.subscriptions.some(s => s.rss_url === sub.rss_url)) {
      urlError.value = t('podcast.alreadySubscribed')
      return
    }
    submitting.value = true
    try {
      emit('resolved', sub)
      emit('update:modelValue', false)
    } finally {
      submitting.value = false
    }
    return
  }

  // OPML 模式
  let file: File | null = null
  if (Array.isArray(opmlFile.value)) {
    file = opmlFile.value[0] ?? null
  } else {
    file = opmlFile.value
  }

  if (!file) {
    opmlError.value = t('podcast.opmlFileRequired')
    return
  }
  if (!file.name.endsWith('.opml') && !file.name.endsWith('.xml')) {
    opmlError.value = t('podcast.opmlFileInvalid')
    return
  }

  submitting.value = true
  try {
    const text = await file.text()
    if (text.length === 0) {
      throw new Error(t('podcast.opmlEmpty'))
    }
    const result = await importOpml(text)
    emit('imported', result)
    emit('update:modelValue', false)
  } catch (e: unknown) {
    opmlError.value = e instanceof Error ? e.message : String(e)
  } finally {
    submitting.value = false
  }
}

function openRssHelp() {
  // 打开 OPML 导出指南作为帮助入口（后续可换成专门的 RSS 查找指南）
  // 这里先用 alert 类提示代替，避免引入新依赖
  window.alert(t('podcast.rssHelpHint'))
}

watch(
  () => props.modelValue,
  open => {
    if (open) {
      reset()
      // OPML 失败条目「手动添加」带回的链接：回填并自动校验
      if (props.initialUrl) {
        feedUrl.value = props.initialUrl
      }
    }
  }
)
</script>

<style scoped>
.add-sub-sheet {
  width: 100%;
  max-width: 560px;
  margin: 0 auto;
  background: var(--bg-elevated);
  border: 1px solid var(--border);
  border-radius: 16px;
  overflow: hidden;
  box-shadow: var(--shadow-dialog, 0 18px 48px rgb(var(--ink-rgb) / 0.28));
}

.sheet-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  padding: 18px 20px 4px;
}

.sheet-heading h2 {
  margin: 0;
  font-size: 20px;
  font-weight: 600;
  letter-spacing: -0.3px;
  color: var(--text);
}

.sheet-heading small {
  display: block;
  margin-top: 3px;
  color: var(--text-muted);
}

.pod-icon-btn {
  display: grid;
  place-items: center;
  width: 32px;
  height: 32px;
  flex-shrink: 0;
  color: var(--text-muted);
  background: transparent;
  border: none;
  border-radius: 8px;
  cursor: pointer;
  transition: background var(--motion-fast), color var(--motion-fast);
}

.pod-icon-btn:hover {
  background: var(--bg-elevated-2);
  color: var(--text);
}

.pod-icon-btn:disabled {
  opacity: 0.5;
  cursor: default;
}

.sheet-body {
  display: flex;
  flex-direction: column;
  gap: 14px;
  padding: 12px 20px 6px;
}

/* Tabs */
.tabs {
  display: flex;
  gap: 22px;
  border-bottom: 1px solid var(--border);
  margin-bottom: 2px;
}

.tab {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  padding: 0 2px 9px;
  font: inherit;
  font-size: 13px;
  font-weight: 500;
  color: var(--text-muted);
  background: transparent;
  border: 0;
  border-bottom: 2px solid transparent;
  border-radius: 0;
  cursor: pointer;
  transition: color var(--motion-fast), border-color var(--motion-fast);
}

.tab:hover {
  color: var(--accent);
  background: transparent;
}

.tab.selected {
  color: var(--accent);
  background: transparent;
  border-bottom-color: var(--accent);
  font-weight: 600;
}

.tab:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.55);
  outline-offset: 3px;
}

/* RSS pane */
.rss-pane {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.field-label {
  font-size: 12px;
  font-weight: 600;
  color: var(--text-muted);
}

.url-input {
  min-height: 42px;
  padding: 9px 13px;
  font: inherit;
  font-family: var(--jedi-font-mono);
  font-size: 12.5px;
  color: var(--text);
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: 10px;
  outline: none;
  transition: border-color var(--motion-fast), box-shadow var(--motion-fast);
}

.add-sub-sheet .url-input:focus {
  outline: none;
  border-color: var(--accent);
  box-shadow: 0 0 0 3px rgb(var(--accent-rgb) / 0.16);
}

.add-sub-sheet .url-input.has-error {
  box-shadow: 0 0 0 3px rgb(var(--danger-rgb) / 0.14);
  border-color: var(--danger);
}

.url-input:disabled {
  opacity: 0.6;
}

.status-line {
  display: flex;
  align-items: center;
  gap: 6px;
  font-family: var(--jedi-font-mono);
  font-size: 11px;
  line-height: 1.6;
}

.status-line.ok {
  color: var(--success);
}

.status-line.error {
  color: var(--danger);
}

.status-line.loading {
  color: var(--accent);
}

/* 预览卡 */
.preview-card {
  display: flex;
  gap: 14px;
  padding: 14px;
  background: var(--bg);
  border: 1px solid rgb(var(--accent-rgb) / 0.3);
  border-radius: 14px;
  align-items: center;
}

.preview-card.skeleton {
  border-color: var(--border);
}

.preview-cover {
  display: grid;
  place-items: center;
  width: 72px;
  height: 72px;
  flex-shrink: 0;
  border-radius: 12px;
  overflow: hidden;
  border: 1px solid var(--border);
  background: var(--bg-elevated-2);
}

.preview-cover img {
  width: 100%;
  height: 100%;
  object-fit: cover;
  display: block;
}

.preview-cover-fallback {
  font-size: 26px;
  opacity: 0.6;
}

.preview-info {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.preview-title {
  margin: 0;
  font-size: 15px;
  font-weight: 600;
  color: var(--text);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.preview-meta {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
  color: var(--text-muted);
  min-width: 0;
  white-space: nowrap;
  overflow: hidden;
}

.paid-badge {
  color: var(--warning);
}

.preview-rss {
  font-size: 11px;
  color: var(--text-subtle);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.mono {
  font-family: var(--jedi-font-mono);
}

.free-badge {
  font-family: var(--jedi-font-mono);
  font-size: 10px;
  letter-spacing: 1px;
  color: var(--success);
  border: 1px solid rgb(var(--success-rgb, 32 138 60) / 0.35);
  background: rgb(var(--success-rgb, 32 138 60) / 0.1);
  border-radius: 6px;
  padding: 4px 8px;
  flex-shrink: 0;
}

.free-badge.paid {
  color: var(--warning);
  border-color: rgb(var(--warning-rgb, 164 103 4) / 0.35);
  background: rgb(var(--warning-rgb, 164 103 4) / 0.1);
}

/* skeleton 动画 */
.skel {
  background: var(--bg-elevated-2);
  border-radius: 6px;
  animation: skel-pulse 1.4s ease-in-out infinite;
}

.skel.cover {
  width: 72px;
  height: 72px;
  border-radius: 12px;
  flex-shrink: 0;
}

.skel-lines {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.skel.l1 {
  height: 16px;
  width: 55%;
}

.skel.l2 {
  height: 12px;
  width: 75%;
}

.skel.l3 {
  height: 11px;
  width: 90%;
}

@keyframes skel-pulse {
  0%,
  100% {
    opacity: 0.45;
  }
  50% {
    opacity: 0.9;
  }
}

/* 帮助 + 预览行 */
.between-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  flex-wrap: wrap;
}

.help-link {
  font-size: 12px;
  color: var(--accent);
  text-decoration: none;
}

.help-link:hover {
  text-decoration: underline;
}

/* OPML pane */
.opml-pane {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.quiet {
  display: flex;
  flex-direction: column;
  gap: 5px;
  padding: 14px 16px;
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: 12px;
}

.quiet b {
  font-size: 14px;
  color: var(--text);
}

.quiet p {
  margin: 0;
  font-size: 12.5px;
  line-height: 1.7;
  color: var(--text-muted);
}

.input-wrapper {
  display: flex;
  align-items: center;
  gap: 8px;
}

.console-file-input {
  flex: 1;
}

.console-file-input :deep(.v-file-input__text) {
  color: var(--accent) !important;
  font-family: var(--jedi-font-mono) !important;
  font-size: 12px !important;
}

.console-file-input :deep(.v-field__input) {
  padding: 0 !important;
}

.console-file-input :deep(.v-label) {
  color: var(--text-subtle) !important;
  font-family: var(--jedi-font-mono) !important;
  font-size: 10px !important;
  letter-spacing: 1px;
}

/* 动作区 */
.sheet-actions {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 10px;
  padding: 12px 20px 18px;
}

.pod-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  min-height: 38px;
  padding: 0 16px;
  font: inherit;
  font-size: 13px;
  border: 0;
  border-radius: 10px;
  cursor: pointer;
  color: var(--text);
  background: transparent;
  transition: background var(--motion-fast), color var(--motion-fast), border-color var(--motion-fast), filter var(--motion-fast);
}

.pod-btn:hover {
  background: rgb(var(--accent-rgb) / 0.1);
  color: var(--accent);
}

.pod-btn.primary {
  background: var(--accent);
  color: var(--on-accent);
  font-weight: 600;
}

.pod-btn.primary:hover {
  background: var(--accent-hover, var(--accent));
  color: var(--on-accent);
  filter: brightness(0.95);
}

.pod-btn.outline {
  border: 1px solid var(--border);
  background: var(--bg);
}

.pod-btn:disabled {
  opacity: 0.5;
  cursor: default;
}

.pod-btn:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.55);
  outline-offset: 1px;
}

.spinning {
  animation: pod-spin 1s linear infinite;
}

@keyframes pod-spin {
  to {
    transform: rotate(360deg);
  }
}

@media (prefers-reduced-motion: reduce) {
  .skel,
  .spinning {
    animation: none;
  }
}
</style>
