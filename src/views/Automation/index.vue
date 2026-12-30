<template>
  <div class="automation-page" data-testid="automation-page">
    <div v-if="store.loading" class="automation-state" role="status" data-testid="automation-loading">
      <v-progress-circular indeterminate size="28" width="2" color="primary" aria-hidden="true" />
      <p>{{ t('desktop.tasks.loading') }}</p>
    </div>
    <div v-else-if="!store.initialized" class="automation-state" data-testid="automation-init-failed">
      <v-icon :icon="mdiAlertCircleOutline" size="30" aria-hidden="true" />
      <h2>{{ t('desktop.tasks.initFailed') }}</h2>
      <button type="button" class="agents-button" data-testid="automation-retry-load" @click="init">
        <v-icon :icon="mdiRefresh" size="16" aria-hidden="true" />
        {{ t('desktop.tasks.retryLoad') }}
      </button>
    </div>
    <AutomationPanel
      v-else
      :groups="store.groups"
      :mode="mode"
      :initial-group-id="entry.groupId"
      :initial-text="entry.text"
      :initial-run-id="entry.runId"
      :initial-plan-id="entry.planId"
      :entry-seq="taskCenterSeq"
      @create="goEditor"
      @edit="goEditor"
      @back="goList"
      @open-group="openGroup"
      @followup="followup"
    />
  </div>
</template>

<script setup lang="ts">
import { mdiAlertCircleOutline, mdiRefresh } from '@mdi/js'
import { computed, nextTick, onMounted, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import {
  consumeTaskCenter,
  openTaskPlan,
  type TaskCenterEntry,
  taskCenterSeq,
} from '@/agent/taskInbox'
import type { Plan, Run } from '@/api/personalTasks'
import { useAgentsStore } from '@/stores/agents'
import AutomationPanel from '@/views/Agents/AutomationPanel.vue'
import { engineSupportsMode } from '@/views/Agents/agent-ui'
// 共享的 agents 样式类（agents-button/agents-input 等）：本页独立于 Agents
// 路由挂载，必须自行引入一次（Vite 会对重复导入去重）。
import '@/views/Agents/agents.css'
import { agentDraftFor, planReportQuoteFollowup } from '@/views/Agents/use-agent-drafts'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const store = useAgentsStore()

// /automation/new 是编辑器（新建与既有计划编辑共用该屏），其余都是列表。
const mode = computed(() => (route.path === '/automation/new' ? 'editor' : 'list'))

// 入口状态只在内存中流转（A12/A13）：openTaskCenter 置入、本页消费一次。
// 重挂载（列表 ↔ 编辑器互跳）凭 taskInbox 的已消费序号不会拿到过期入口。
const entry = shallowRef<TaskCenterEntry>({ text: '' })
function consume() {
  const next = consumeTaskCenter()
  if (next) entry.value = next
}
// setup 即消费本次入口（页面未挂载完成前入口桥已就位）；页面已打开时的
// 后续入口（重复点击同一通知）经序号监听补充消费，runId 重新聚焦一次。
consume()
watch(taskCenterSeq, consume)

async function init(): Promise<void> {
  try {
    await store.init()
  } catch {
    // 失败信息在 store.error / initialized 中呈现，重试按钮可再次发起。
  }
}

function goEditor(): void {
  void router.push('/automation/new')
}
async function goList(plan?: Pick<Plan, 'id' | 'groupId'>): Promise<void> {
  const seq = taskCenterSeq.value
  const failure = await router.push('/automation')
  if (failure || !plan) return
  // 等列表页挂载后再交接，避免编辑页提前消费或覆盖更新的通知。
  await nextTick()
  if (route.path === '/automation' && taskCenterSeq.value === seq) openTaskPlan(plan)
}

// 回到原对话：选中产生该任务的群组并进入 Agents 工作台。
function openGroup(groupId: string): void {
  if (!store.groups.some(group => group.id === groupId)) return
  store.selectGroup(groupId)
  void router.push('/agents')
}

/**
 * 追问：回到原对话并把报告以引用行带入草稿；阅读视图里输入的问题一并预填在引用上方。
 * 与消息线程的引用动作共用同一份报告绑定判定（PA-06）：只绑定原执行者，被顶掉的
 * 收件人显式提示，作者缺失或不可用时只带引用不改收件人。这里只预填草稿，绝不自动发送。
 */
function followup(run: Run, question = '') {
  const group = store.groups.find(item => item.id === run.groupId)
  if (!group) return
  store.selectGroup(group.id)
  const draft = agentDraftFor(group.id, group.hosted ? { recipientId: 'host' } : undefined)
  if (!draft.sending && run.output) {
    const author = group.members.find(member => member.id === run.memberId)
    const message = {
      authorId: run.memberId,
      authorName: author?.name ?? run.memberId,
      content: run.output,
    }
    const plan = planReportQuoteFollowup({
      message,
      draft,
      members: group.members,
      memberAvailable: member =>
        engineSupportsMode(
          store.engineOptions.find(engine => engine.id === member.engineId),
          group.executionMode
        ),
    })
    draft.quoteAuthorId = message.authorId ?? ''
    draft.quoteReplaced = plan.replaced
    if (plan.recipientId !== undefined) {
      draft.recipientId = plan.recipientId
      draft.mentions = plan.mentions ?? []
      draft.delegateId = plan.delegateId ?? ''
    }
    const quote = run.output
      .split('\n')
      .map(line => '> ' + line)
      .join('\n')
    // 追问文字紧贴引用上方，末尾留空行供继续补充
    const lead = [draft.content.trimEnd(), question.trim()].filter(Boolean).join('\n')
    draft.content = [lead, quote + '\n\n'].filter(Boolean).join('\n')
  }
  void router.push('/agents')
}

onMounted(() => {
  void init()
})
</script>

<style scoped>
.automation-page {
  display: flex;
  flex: 1;
  min-height: 0;
  min-width: 0;
  flex-direction: column;
  color: var(--text);
  font-family: var(--jedi-font-ui);
  font-size: 13px;
  line-height: 1.55;
}
.automation-state {
  display: flex;
  flex: 1;
  min-height: 0;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 13px;
  padding: 24px;
  overflow-y: auto;
  text-align: center;
}
.automation-state p {
  margin: 0;
  color: var(--text-muted);
}
.automation-state h2 {
  margin: 0;
  font-size: 17px;
  font-weight: 600;
}
.automation-state > .v-icon {
  color: var(--text-muted);
}
</style>
