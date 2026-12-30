<template>
  <!-- 冲突检查上下文面板（HostAI 稿：检查范围 + 检查结论/处理方案） -->
  <div class="conflict-panel">
    <div class="panel-head">
      <div>
        <h2 class="panel-title">{{ t('desktop.hosts.conflict.title') }}</h2>
        <small class="panel-subtitle">{{ t('desktop.hosts.conflict.subtitle') }}</small>
      </div>
      <button type="button" class="outline-btn" @click="$emit('close')">
        <v-icon :icon="mdiArrowLeft" size="16" aria-hidden="true" />
        <span>{{ t('desktop.hosts.conflict.back') }}</span>
      </button>
    </div>

    <div class="panel-stripe">
      <!-- 检查范围 -->
      <div class="scope-side">
        <div class="scope-head">
          <h3 class="side-title">{{ t('desktop.hosts.conflict.scopeTitle') }}</h3>
          <small class="scope-summary">
            {{
              t('desktop.hosts.conflict.scopeSummary', {
                groups: scan.groups,
                entries: scan.entries,
              })
            }}
          </small>
        </div>

        <template v-if="conflict">
          <div class="conflict-box">
            <div
              v-for="(side, index) in conflict.sides"
              :key="`${side.group}-${side.ip}-${index}`"
              class="side-row"
            >
              <div class="side-meta">
                <b class="side-group">{{ side.group }}</b>
                <span class="side-tag" :class="{ warn: index === targetIndex, remote: side.remote }">
                  {{ sideTag(index) }}
                </span>
              </div>
              <div class="mono side-mapping">{{ conflict.domain }}　→　{{ side.ip }}</div>
            </div>
          </div>

          <small class="context-hint">{{ t('desktop.hosts.conflict.contextConflict') }}</small>

          <!-- 多处冲突时的导航 -->
          <div v-if="total > 1" class="conflict-nav">
            <button
              type="button"
              class="outline-btn"
              :disabled="resolving || activeIndex <= 0"
              @click="$emit('navigate', activeIndex - 1)"
            >
              {{ t('desktop.hosts.conflict.prev') }}
            </button>
            <span class="nav-position">
              {{ t('desktop.hosts.conflict.position', { index: activeIndex + 1, total }) }}
            </span>
            <button
              type="button"
              class="outline-btn"
              :disabled="resolving || activeIndex >= total - 1"
              @click="$emit('navigate', activeIndex + 1)"
            >
              {{ t('desktop.hosts.conflict.next') }}
            </button>
          </div>
        </template>

        <div v-else class="conflict-box quiet-box">
          <p class="quiet-text">{{ t('desktop.hosts.conflict.noConflictContext') }}</p>
        </div>
      </div>

      <!-- 检查结论 -->
      <div class="finding-card">
        <div class="finding-head">
          <span class="brand-row">
            <v-icon :icon="mdiShieldCheckOutline" size="18" aria-hidden="true" />
            <b>{{ brand }}</b>
          </span>
          <span class="session-tag">{{ t('desktop.hosts.conflict.sessionTag') }}</span>
        </div>

        <b class="finding-title">
          {{
            conflict
              ? t('desktop.hosts.conflict.found', { count: total })
              : t('desktop.hosts.conflict.noConflict')
          }}
        </b>
        <p class="finding-explain">
          {{
            conflict
              ? t('desktop.hosts.conflict.explain', { keep: keepSide?.group ?? '', target: targetSide?.group ?? '' })
              : t('desktop.hosts.conflict.noConflictDetail')
          }}
        </p>
        <p v-if="conflict" class="impact-text">
          {{ t('desktop.hosts.conflict.impact', { domain: conflict.domain }) }}
        </p>

        <button
          v-if="conflict && !proposalVisible"
          type="button"
          class="outline-btn propose-btn"
          :disabled="resolving"
          @click="$emit('propose')"
        >
          <v-icon :icon="mdiFileDocumentOutline" size="16" aria-hidden="true" />
          <span>{{ t('desktop.hosts.conflict.propose') }}</span>
        </button>

        <!-- 处理方案：确认后仅停用目标条目 -->
        <div v-if="conflict && proposalVisible" class="proposal-box">
          <b class="proposal-title">{{ t('desktop.hosts.conflict.proposalTitle') }}</b>
          <div class="mono proposal-target">
            <div>{{ targetLine }}</div>
            <div class="target-domain">{{ conflict.domain }}</div>
          </div>
          <button type="button" class="primary-btn" :disabled="resolving" @click="$emit('confirm')">
            {{ t('desktop.hosts.conflict.confirmDisable') }}
          </button>
          <button type="button" class="outline-btn" :disabled="resolving" @click="$emit('cancel-proposal')">
            {{ t('desktop.hosts.conflict.cancel') }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { mdiArrowLeft, mdiFileDocumentOutline, mdiShieldCheckOutline } from '@mdi/js'
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { ConflictSide, HostsConflict } from '@/composables/useHostsConflict'
import {
  conflictTargetIndex,
  formatConflictTarget,
  normalizeHostsIp,
  resolveConflictTarget,
} from '@/composables/useHostsConflict'

const { t } = useI18n()

// 品牌名走脚本常量：模板静态文案门禁要求可见文本全部来自翻译
const brand = 'Jedi'

const props = withDefaults(
  defineProps<{
    conflicts: HostsConflict[]
    activeIndex?: number
    scan?: { groups: number; entries: number }
    proposalVisible?: boolean
    resolving?: boolean
  }>(),
  {
    activeIndex: 0,
    scan: () => ({ groups: 0, entries: 0 }),
    proposalVisible: false,
    resolving: false,
  }
)

defineEmits<{
  (e: 'close'): void
  (e: 'navigate', index: number): void
  (e: 'propose'): void
  (e: 'cancel-proposal'): void
  (e: 'confirm'): void
}>()

const total = computed(() => props.conflicts.length)
const conflict = computed(() => props.conflicts[props.activeIndex] ?? null)
const keepSide = computed<ConflictSide | null>(() => conflict.value?.sides[0] ?? null)
const targetIndex = computed(() => (conflict.value ? conflictTargetIndex(conflict.value) : -1))
const targetSide = computed(() => conflict.value?.sides[targetIndex.value])
const targetLine = computed(() => {
  const target = conflict.value ? resolveConflictTarget(conflict.value) : null
  if (!target) return ''
  return t('desktop.hosts.conflict.proposalTarget', {
    target: formatConflictTarget({ group: target.group, ip: target.ip }),
  })
})

function sideTag(index: number): string {
  if (index === targetIndex.value) return t('desktop.hosts.conflict.disableTag')
  const side = conflict.value?.sides[index]
  if (side && keepSide.value && normalizeHostsIp(side.ip) === normalizeHostsIp(keepSide.value.ip)) {
    return t('desktop.hosts.conflict.keepTag')
  }
  return t('desktop.hosts.conflict.unchangedTag')
}
</script>

<style scoped>
.conflict-panel {
  display: flex;
  flex-direction: column;
  gap: 16px;
  min-width: 0;
}

.panel-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
}

.panel-title {
  margin: 0;
  font-size: 18px;
  font-weight: 600;
  color: var(--text);
  font-family: var(--jedi-font-ui);
}

.panel-subtitle {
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

.outline-btn:hover:not(:disabled) {
  color: var(--accent);
  border-color: rgb(var(--accent-rgb) / 0.5);
}

.outline-btn:disabled {
  opacity: 0.45;
  cursor: default;
}

.outline-btn:focus-visible,
.primary-btn:focus-visible {
  outline: 2px solid rgb(var(--accent-rgb) / 0.6);
  outline-offset: 1px;
}

.panel-stripe {
  display: flex;
  align-items: flex-start;
  gap: 20px;
  flex-wrap: wrap;
}

/* 检查范围（左，wide） */
.scope-side {
  flex: 999 1 440px;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.scope-head {
  display: flex;
  align-items: baseline;
  gap: 12px;
  flex-wrap: wrap;
}

.side-title {
  margin: 0;
  font-size: 15px;
  font-weight: 600;
  color: var(--text);
  font-family: var(--jedi-font-ui);
}

.scope-summary {
  font-size: 12px;
  color: var(--text-subtle);
}

.conflict-box {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 16px;
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: 12px;
}

.side-row {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.side-meta {
  display: flex;
  align-items: center;
  gap: 8px;
}

.side-group {
  font-size: 13px;
  font-weight: 600;
  color: var(--text);
}

.side-tag {
  padding: 1px 8px;
  border-radius: 6px;
  font-size: 11px;
  background: rgb(var(--success-rgb) / 0.12);
  color: var(--success);
}

.side-tag.warn {
  background: rgb(var(--warning-rgb) / 0.14);
  color: var(--warning);
}

.side-mapping {
  font-size: 13px;
  line-height: 1.7;
  color: var(--text-muted);
  overflow-wrap: anywhere;
}

.context-hint {
  font-size: 12px;
  color: var(--text-subtle);
}

.conflict-nav {
  display: flex;
  align-items: center;
  gap: 10px;
}

.nav-position {
  font-size: 12px;
  color: var(--text-subtle);
  font-variant-numeric: tabular-nums;
}

.quiet-box {
  background: var(--bg-elevated);
}

.quiet-text {
  margin: 0;
  font-size: 13px;
  color: var(--text-subtle);
}

/* 检查结论（右，side 聊天卡片） */
.finding-card {
  flex: 1 1 305px;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 16px;
  background: var(--bg-elevated);
  border-radius: 14px;
}

.finding-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.brand-row {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  font-size: 14px;
  color: var(--accent);
}

.brand-row b {
  color: var(--text);
}

.session-tag {
  padding: 2px 8px;
  border-radius: 7px;
  font-size: 11px;
  background: rgb(var(--ink-rgb) / 0.06);
  color: var(--text-subtle);
}

.finding-title {
  font-size: 14px;
  font-weight: 600;
  color: var(--text);
}

.finding-explain {
  margin: 0;
  font-size: 13px;
  line-height: 1.7;
  color: var(--text-muted);
}

.impact-text {
  margin: 0;
  padding: 10px 12px;
  font-size: 12px;
  line-height: 1.7;
  color: var(--warning);
  background: rgb(var(--warning-rgb) / 0.1);
  border-radius: 9px;
}

.propose-btn {
  align-self: flex-start;
}

.proposal-box {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 14px;
  background: var(--bg);
  border: 1px solid var(--border);
  border-radius: 12px;
}

.proposal-title {
  font-size: 13px;
  font-weight: 600;
  color: var(--text);
}

.proposal-target {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 10px 12px;
  font-size: 13px;
  color: var(--text);
  background: var(--bg-elevated);
  border-radius: 9px;
  overflow-wrap: anywhere;
}

.target-domain {
  font-size: 12px;
  color: var(--text-subtle);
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
</style>
