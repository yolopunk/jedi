<template>
  <!--
    执行请求卡（画板 02 .request）：真实审批只作用于当前请求。
    数据来自 agents store 的待审批记录；允许/拒绝走 decideApproval，
    决策后审批移出列表，运行状态由消息上的状态徽标呈现。
  -->
  <div class="chat-request-card" :class="{ busy }">
    <div class="request-head">
      <strong class="request-label">
        <v-icon :icon="mdiShieldCheckOutline" size="18" aria-hidden="true" />
        <span>{{ t('desktop.chat.request.ask', { name: memberName, tool: toolName }) }}</span>
      </strong>
      <button
        v-if="argsText"
        type="button"
        class="request-toggle"
        :aria-expanded="openArgs"
        @click="openArgs = !openArgs"
      >
        {{ t(openArgs ? 'desktop.chat.request.hideArgs' : 'desktop.chat.request.viewArgs') }}
      </button>
    </div>
    <div v-if="argsText" class="request-args" :class="{ expanded: openArgs }">
      <pre>{{ argsText }}</pre>
    </div>
    <p v-else class="request-args-empty">{{ t('desktop.chat.request.emptyArgs') }}</p>
    <small class="request-scope">{{ t('desktop.chat.request.scopeNote') }}</small>
    <div class="request-actions">
      <button
        type="button"
        class="request-btn deny"
        :disabled="busy"
        :data-testid="denyTestId"
        @click="emit('deny')"
      >{{ t('desktop.chat.request.deny') }}</button>
      <button
        type="button"
        class="request-btn allow"
        :disabled="busy"
        :data-testid="allowTestId"
        @click="emit('allow')"
      >{{ t('desktop.chat.request.allowOnce') }}</button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { mdiShieldCheckOutline } from '@mdi/js'
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'

defineProps<{
  toolName: string
  memberName: string
  /** 父级已格式化的调用参数文本；空串表示无参数。 */
  argsText: string
  /** 决策提交中：禁用两个操作，防止重复提交。 */
  busy?: boolean
  /** 审批面板复用时的既有测试锚点。 */
  allowTestId?: string
  denyTestId?: string
}>()

const emit = defineEmits<{
  allow: []
  deny: []
}>()

const { t } = useI18n()
const openArgs = ref(false)
</script>

<style scoped>
.chat-request-card {
  display: flex;
  flex-direction: column;
  gap: 9px;
  min-width: 0;
  margin-top: 10px;
  padding: 14px 16px 13px;
  border: 1px solid rgb(var(--warning-rgb) / 0.32);
  border-radius: 16px;
  background: var(--bg-elevated);
  box-shadow: 0 2px 5px rgb(32 53 97 / 0.06);
}

.request-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  flex-wrap: wrap;
}

.request-label {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  color: var(--text);
  font-size: 13px;
  font-weight: 600;
  line-height: 1.6;
}

.request-label > .v-icon { flex-shrink: 0; color: var(--warning); }
.request-label span { min-width: 0; overflow-wrap: anywhere; }

.request-toggle {
  flex-shrink: 0;
  border: 0;
  background: transparent;
  padding: 3px 4px;
  border-radius: 6px;
  color: var(--accent);
  font: inherit;
  font-size: 11px;
  cursor: pointer;
}

.request-toggle:hover { background: rgb(var(--accent-rgb) / 0.08); }

.request-args {
  min-width: 0;
}

.request-args pre {
  margin: 0;
  padding: 9px 12px;
  border-radius: 8px;
  background: var(--bg);
  border: 1px solid var(--border);
  color: var(--text-muted);
  font-family: var(--jedi-font-mono);
  font-size: 11px;
  line-height: 1.8;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
}

/* 折叠态：一行等宽预览；展开态：完整参数 */
.request-args:not(.expanded) pre {
  display: -webkit-box;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 1;
  overflow: hidden;
}

.request-args-empty {
  margin: 0;
  padding: 9px 12px;
  border-radius: 8px;
  background: var(--bg);
  border: 1px solid var(--border);
  color: var(--text-muted);
  font-size: 11px;
  overflow-wrap: anywhere;
}

.request-scope {
  color: var(--text-muted);
  font-size: 11px;
  line-height: 1.7;
  overflow-wrap: anywhere;
}

.request-actions {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 8px;
  margin-top: 3px;
}

.request-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-height: 34px;
  padding: 6px 14px;
  border-radius: 10px;
  border: 1px solid var(--border-strong);
  background: var(--bg);
  color: var(--text);
  font: inherit;
  font-size: 12px;
  font-weight: 550;
  cursor: pointer;
  transition: background var(--motion-fast), border-color var(--motion-fast);
}

.request-btn.deny:hover:not(:disabled) {
  border-color: rgb(var(--danger-rgb) / 0.45);
  color: var(--danger);
  background: rgb(var(--danger-rgb) / 0.06);
}

.request-btn.allow {
  border-color: var(--accent);
  background: var(--accent);
  color: var(--on-accent);
}

.request-btn.allow:hover:not(:disabled) {
  background: var(--accent-hover);
  border-color: var(--accent-hover);
}

.request-btn:disabled { opacity: 0.5; cursor: default; }

.chat-request-card.busy { pointer-events: none; }

@media (prefers-reduced-motion: reduce) {
  .request-btn { transition: none; }
}
</style>
