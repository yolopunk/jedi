<template>
  <div class="request-host">
    <!-- 读屏播报：请求出现即朗读，不依赖焦点是否移动 -->
    <span class="request-live" role="alert">{{ req ? askText : '' }}</span>
    <Transition name="confirm-rise">
      <div
        v-if="req"
        ref="cardEl"
        class="request-card"
        :class="`risk-${req.risk}`"
        role="group"
        tabindex="-1"
        :aria-labelledby="titleId"
        :aria-describedby="scopeId"
      >
        <div class="request-head">
          <b :id="titleId" class="request-title">
            <span class="confirm-risk" :class="`risk-${req.risk}`">{{ riskLabel }}</span>
            <span class="request-ask">{{ askText }}</span>
          </b>
          <button
            v-if="hasArgs"
            type="button"
            class="request-toggle"
            :aria-expanded="argsOpen"
            :aria-controls="argsId"
            @click="argsOpen = !argsOpen"
          >
            {{ argsOpen ? t('desktop.chat.request.hideArgs') : t('desktop.chat.request.viewArgs') }}
          </button>
        </div>

        <pre :id="argsId" class="request-args" :class="{ open: argsOpen }">{{ argsText }}</pre>

        <p v-if="isSystemRisk" class="confirm-warning">
          {{ $t('skills.confirm.systemWarning') }}
        </p>
        <small :id="scopeId" class="request-scope">{{ t('desktop.chat.request.scopeNote') }}</small>

        <div :key="req.requestId" class="request-actions" :data-request-id="req.requestId">
          <button type="button" class="btn btn-deny" @click="decide(false, $event)">
            {{ t('desktop.chat.request.deny') }}
          </button>
          <button type="button" class="btn btn-approve" @click="decide(true, $event)">
            {{ t('desktop.chat.request.allowOnce') }}
          </button>
        </div>
      </div>
    </Transition>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, useId, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useAiChatStore } from '@/stores/aiChat'

/**
 * 执行请求卡（画板 02 .request）：位于聊天内容区、编辑器上方的非遮罩卡片。
 * 只有「仅允许本次」和「拒绝执行」两个动作，没有始终允许，也没有默认批准；
 * Escape 明确拒绝当前这一条。真实授权仍由 store 的 resolveConfirmation 完成，
 * 这里不写入任何全局白名单。
 */
const store = useAiChatStore()
const { t } = useI18n()

const titleId = useId()
const argsId = useId()
const scopeId = useId()
const cardEl = ref<HTMLElement | null>(null)
const argsOpen = ref(false)

/** 队首的这条请求：卡片的动作只对它生效 */
const req = computed(() => store.pendingConfirmation)
const isSystemRisk = computed(() => req.value?.risk === 'system')

const riskLabel = computed(() => {
  switch (req.value?.risk) {
    case 'system':
      return t('skills.confirm.riskSystem')
    case 'write':
      return t('skills.confirm.riskWrite')
    default:
      return t('skills.confirm.riskDefault')
  }
})

const askText = computed(() => {
  const tool = req.value?.toolName ?? ''
  const name = req.value?.engineName
  return name ? t('desktop.chat.request.ask', { name, tool }) : tool
})

function stringifyArgs(args: unknown, space: number): string {
  try {
    return JSON.stringify(args, null, space) ?? ''
  } catch {
    return String(args)
  }
}

const hasArgs = computed(() => {
  const args = req.value?.args
  if (args == null) return false
  return !(typeof args === 'object' && !Array.isArray(args) && Object.keys(args).length === 0)
})
/** 收起时只给一行调用对象，完整参数展开后再看 */
const argsText = computed(() => {
  if (!hasArgs.value) return t('desktop.chat.request.emptyArgs')
  return stringifyArgs(req.value?.args, argsOpen.value ? 2 : 0)
})

// 一条请求刚处理完的短时间内忽略再次触发：双击的第二下、连点、按住按键的重复
// 触发都会落在同一位置的新请求上，不能替用户批准下一条。
const RESOLVE_GUARD_MS = 500
let lastResolvedAt = 0

function decide(approved: boolean, event?: MouseEvent) {
  if (!req.value) return
  if (event && event.detail > 1) return
  if (Date.now() - lastResolvedAt < RESOLVE_GUARD_MS) return
  const actions = event
    ? (event.currentTarget as HTMLElement | null)?.closest<HTMLElement>('.request-actions')
    : cardEl.value?.querySelector<HTMLElement>('.request-actions')
  const requestId = Number(actions?.dataset.requestId)
  if (requestId !== req.value.requestId || req.value.sessionId !== store.currentSessionId) return
  lastResolvedAt = Date.now()
  store.resolveConfirmation(approved, requestId)
}

/** 是否落在别的浮层（对话框 / 菜单 / 列表）里：那里的 Escape 归它们自己 */
function inOwnOverlay(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLElement &&
    target.closest('[role="dialog"], [role="menu"], [role="listbox"], .v-overlay') !== null
  )
}

/** Escape 明确拒绝当前请求；输入法合成、按键重复或焦点在别的浮层时不处理 */
function onDocumentKeydown(e: KeyboardEvent) {
  if (e.key !== 'Escape' || !req.value || e.repeat || e.defaultPrevented || e.isComposing) return
  if (inOwnOverlay(e.target)) return
  // 只认聊天内容区里的按键（含卡片自身）；焦点落在空白处时同样算数
  const inChat = e.target instanceof HTMLElement && e.target.closest('.chat-console-area')
  if (!inChat && e.target !== document.body) return
  e.preventDefault()
  decide(false)
}

/** Vuetify 浮层（设置、技能、MCP 等对话框）打开时不抢它的焦点 */
function overlayOpen(): boolean {
  return document.querySelector('.v-overlay--active') !== null
}

/** 正在输入文字时不抢焦点：非遮罩卡片允许边等边写，Escape 仍可直接拒绝 */
function isTypingTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false
  return target.isContentEditable || target.tagName === 'TEXTAREA' || target.tagName === 'INPUT'
}

let focusReturn: HTMLElement | null = null

watch(req, async (next, prev) => {
  if (next) {
    if (!prev) {
      // 记住卡片出现前的焦点，收起时还回去
      const active = document.activeElement
      focusReturn =
        active instanceof HTMLElement && active !== document.body && !inOwnOverlay(active)
          ? active
          : null
    }
    argsOpen.value = false
    if (overlayOpen() || isTypingTarget(document.activeElement)) return
    await nextTick()
    // 焦点落在卡片本身而不是某个按钮：Enter / 空格不会触发任何默认动作，Tab 先到「拒绝执行」
    cardEl.value?.focus({ preventScroll: true })
    return
  }
  if (!prev) return
  // 卡片收起时焦点还在它里面：还给出现前的元素（通常是输入框），键盘用户不丢位置
  const active = document.activeElement
  const inside = !!cardEl.value && cardEl.value.contains(active)
  const area = cardEl.value?.closest('.chat-console-area') ?? null
  const target = focusReturn ?? area?.querySelector<HTMLElement>('.chat-input') ?? null
  focusReturn = null
  if (!inside) return
  await nextTick()
  if (target?.isConnected) target.focus({ preventScroll: true })
})

onMounted(() => document.addEventListener('keydown', onDocumentKeydown))
onUnmounted(() => document.removeEventListener('keydown', onDocumentKeydown))
</script>

<style scoped>
/* 外壳不占盒子：卡片直接参与编辑器列的排版 */
.request-host {
  display: contents;
}

.request-live {
  position: absolute;
  width: 1px;
  height: 1px;
  margin: -1px;
  padding: 0;
  overflow: hidden;
  clip: rect(0 0 0 0);
  white-space: nowrap;
  border: 0;
}

.request-card {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin: 0 4px 10px;
  padding: 13px 18px 14px;
  border: 1px solid var(--border);
  border-radius: 14px;
  background: var(--bg-elevated);
  box-shadow: var(--shadow-md);
  color: var(--text);
}

.request-card:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

.request-card.risk-write {
  border-color: rgb(var(--warning-rgb) / 0.4);
}

.request-card.risk-system {
  border-color: rgb(var(--danger-rgb) / 0.45);
}

.request-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 8px 12px;
  flex-wrap: wrap;
}

.request-title {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
  font-size: 14px;
  font-weight: 600;
}

.request-ask {
  min-width: 0;
  overflow-wrap: anywhere;
}

.confirm-risk {
  flex: none;
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.3px;
  padding: 2px 8px;
  border-radius: 6px;
  text-transform: uppercase;
}

.risk-system {
  background: rgb(var(--danger-rgb) / 0.16);
  color: var(--danger);
  border: 1px solid rgb(var(--danger-rgb) / 0.35);
}

.risk-write {
  background: rgb(var(--warning-rgb) / 0.14);
  color: var(--warning);
  border: 1px solid rgb(var(--warning-rgb) / 0.32);
}

.request-toggle {
  flex: none;
  padding: 4px 8px;
  border: 0;
  border-radius: 7px;
  background: transparent;
  color: var(--accent);
  font: 500 12px var(--jedi-font-ui);
  cursor: pointer;
}

.request-toggle:hover {
  background: rgb(var(--accent-rgb) / 0.08);
}

.request-toggle:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

/* 收起时只留一行；展开后换行并可滚动 */
.request-args {
  margin: 0;
  padding: 9px 12px;
  border: 0;
  border-radius: 8px;
  background: rgb(var(--ink-rgb) / 0.06);
  color: var(--text);
  font-family: var(--jedi-font-mono);
  font-size: 12px;
  line-height: 1.55;
  white-space: pre;
  overflow: hidden;
  text-overflow: ellipsis;
}

.request-args.open {
  max-height: 220px;
  overflow: auto;
  white-space: pre-wrap;
  word-break: break-word;
  overflow-wrap: anywhere;
}

.confirm-warning {
  margin: 0;
  padding: 8px 10px;
  border-radius: 8px;
  font-size: 12px;
  background: rgb(var(--danger-rgb) / 0.1);
  border: 1px solid rgb(var(--danger-rgb) / 0.25);
  color: var(--danger);
}

.request-scope {
  font-size: 11.5px;
  color: var(--text-muted);
}

.request-actions {
  display: flex;
  justify-content: flex-end;
  flex-wrap: wrap;
  gap: 10px;
  margin-top: 4px;
}

.btn {
  cursor: pointer;
  border: none;
  border-radius: 8px;
  padding: 8px 16px;
  font-size: 13px;
  font-weight: 600;
  transition:
    background-color 0.15s ease,
    filter 0.15s ease,
    border-color 0.15s ease;
}

.btn:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

.btn-deny {
  background: transparent;
  color: var(--text);
  /* 卡片带警告/危险底色，暗色下 --border 会没入背景 */
  border: 1px solid var(--border-strong, var(--border));
}

.btn-deny:hover {
  background: rgb(var(--ink-rgb) / 0.05);
  border-color: var(--border-strong, var(--border));
}

.btn-approve {
  background: var(--accent);
  color: var(--on-accent);
}

.btn-approve:hover {
  filter: brightness(1.08);
}

.confirm-rise-enter-active,
.confirm-rise-leave-active {
  transition:
    opacity 0.18s ease,
    transform 0.18s ease;
}

.confirm-rise-enter-from,
.confirm-rise-leave-to {
  opacity: 0;
  transform: translateY(6px);
}

@media (prefers-reduced-motion: reduce) {
  .confirm-rise-enter-active,
  .confirm-rise-leave-active,
  .btn {
    transition: none;
  }
}
</style>
