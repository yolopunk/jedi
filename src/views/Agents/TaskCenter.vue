<template>
  <!-- 任务中心入口桥：openTaskCenter 的所有入口都经这里路由到 /automation
       独立页，自身没有任何可见 UI。指令文本入口直达 /automation/new，其余
       （通知、报告行、纯列表）进列表页。入口状态由自动化页经 taskInbox 消费，
       消费后 taskCenter 清空、本桥随之卸载。 -->
</template>

<script setup lang="ts">
import { watch } from 'vue'
import { useRouter } from 'vue-router'
import { taskCenter, taskCenterSeq } from '@/agent/taskInbox'

const router = useRouter()

// 以任务中心状态为源：App.vue 挂载本组件时入口已就位，immediate 立即跳转；
// 页面已打开时的后续入口（重复通知等）同样经序号监听补一次路由兜底。
function navigate() {
  const target = taskCenter.value?.text.trim() ? '/automation/new' : '/automation'
  void router.push(target).catch(() => {
    // 路由未注册等导航失败不阻塞入口：状态仍在 taskInbox，页面可用时再消费。
  })
}
watch(taskCenterSeq, navigate, { immediate: true })
</script>
