// src/stores/assistantPrefs.ts
//
// 桌面"个人助手"偏好（settings 工作单）：个人记忆开关与内容、默认执行器、
// 任务通知与免打扰。除 engine 外统一持久化在 settings store 的
// 'desktop.assistant-prefs' 键；engine 与 agent hub 共用 'agent-hub-engine'
// 键（空串表示自动选择），保证聊天侧（useAgentHubStore）与设置页读到同一份选择。

import { defineStore } from 'pinia'
import { computed, ref, watch } from 'vue'
import { useStorage } from '@/composables/useStorage'
import { useAgentHubStore } from './agentHub'

const PREFS_KEY = 'desktop.assistant-prefs'

interface AssistantPrefsBlob {
  enabled?: unknown
  memo?: unknown
  notify?: unknown
  silent?: unknown
}

export const useAssistantPrefsStore = defineStore('assistantPrefs', () => {
  const { getItem, setItem } = useStorage()
  const hub = useAgentHubStore()

  /** 是否把已保存的记忆交给助手使用 */
  const enabled = ref(false)
  /** 记忆内容：回复习惯等用户明确要求记住的偏好 */
  const memo = ref('')
  /** 默认执行器 id；空串表示自动选择 */
  const engine = computed(() => hub.preferredEngineId)
  /** 任务完成桌面通知 */
  const notify = ref(true)
  /** 免打扰：暂停桌面通知，结果仍保留在对话中 */
  const silent = ref(false)

  /** init 完成前不回写，避免用默认值覆盖已存偏好 */
  const loaded = ref(false)

  let initializing: Promise<void> | undefined

  function init(): Promise<void> {
    initializing ??= restore()
    return initializing
  }

  async function restore(): Promise<void> {
    const [saved] = await Promise.all([getItem<AssistantPrefsBlob>(PREFS_KEY), hub.loadPersisted()])
    if (saved) {
      if (typeof saved.enabled === 'boolean') enabled.value = saved.enabled
      if (typeof saved.memo === 'string') memo.value = saved.memo
      if (typeof saved.notify === 'boolean') notify.value = saved.notify
      if (typeof saved.silent === 'boolean') silent.value = saved.silent
    }
    loaded.value = true
  }

  function persist(): void {
    if (!loaded.value) return
    void setItem(PREFS_KEY, {
      enabled: enabled.value,
      memo: memo.value,
      notify: notify.value,
      silent: silent.value,
    })
  }

  watch([enabled, notify, silent], persist, { flush: 'sync' })

  /**
   * 设置默认执行器。非空 id 同步给 agentHub（立即生效并写 hub 的持久化键）；
   * 空串表示恢复自动选择：清掉持久化键，当前会话沿用已选引擎，下次启动由
   * hub 按检测结果自动挑选。
   */
  function setEngine(id: string): void {
    const next = id.trim()
    if (next) {
      hub.selectEngine(next)
    } else {
      hub.clearEnginePreference()
    }
  }

  /** 提交记忆内容（设置页的保存按钮走这里，逐键不落盘） */
  function saveMemo(text: string): void {
    memo.value = text
    persist()
  }

  /** 删除记忆：清空内容并持久化（开关保持原样） */
  function clearMemo(): void {
    memo.value = ''
    persist()
  }

  return {
    enabled,
    memo,
    engine,
    notify,
    silent,
    loaded,
    init,
    setEngine,
    saveMemo,
    clearMemo,
  }
})
