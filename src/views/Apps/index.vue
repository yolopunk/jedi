<template>
  <div class="apps-page">
    <header class="page-head">
      <div class="page-title">
        <h1 class="page-heading">{{ $t('desktop.shell.apps.title') }}</h1>
        <small>{{ $t('desktop.shell.apps.subtitle') }}</small>
      </div>
      <RouterLink to="/apps/pins" class="btn btn-outline">
        <v-icon :icon="mdiPageLayoutSidebarLeft" size="18" />
        {{ $t('desktop.shell.apps.manage') }}
      </RouterLink>
    </header>

    <!-- 应用库：目录顺序与固定状态来自 desktop store -->
    <div class="appgrid">
      <section v-for="app in desktop.orderedApps" :key="app.id" class="app-card">
        <div class="card-top">
          <span class="tile" :class="`tile--${app.tile}`">
            <v-icon :icon="app.icon" size="24" />
          </span>
          <button
            type="button"
            class="btn btn-muted"
            :aria-pressed="desktop.isPinned(app.id)"
            :aria-label="pinLabel(app.id)"
            @click="desktop.togglePin(app.id)"
          >
            <v-icon :icon="mdiPinOutline" size="16" />
            {{ pinLabel(app.id) }}
          </button>
        </div>
        <RouterLink :to="app.path" class="card-link">
          <span class="grow">
            <h2>{{ $t(app.nameKey) }}</h2>
            <small>{{ $t(app.descKey) }}</small>
          </span>
          <v-icon :icon="mdiChevronRight" size="16" />
        </RouterLink>
      </section>
    </div>

    <!-- 助手能力 -->
    <div class="keyline">
      <h2>{{ $t('desktop.shell.apps.assistant') }}</h2>
      <RouterLink to="/agents" class="link-blue">
        <v-icon :icon="mdiRobotOutline" size="18" />
        {{ $t('desktop.shell.apps.connections') }}
      </RouterLink>
    </div>
    <RouterLink to="/tools" class="tool-item">
      <v-icon :icon="mdiViewGridOutline" size="18" />
      <span class="grow">
        <b>{{ $t('desktop.shell.apps.tools') }}</b>
        <small>{{ $t('desktop.shell.apps.toolsDesc') }}</small>
      </span>
      <v-icon :icon="mdiChevronRight" size="18" />
    </RouterLink>
  </div>
</template>

<script setup lang="ts">
import {
  mdiChevronRight,
  mdiPageLayoutSidebarLeft,
  mdiPinOutline,
  mdiRobotOutline,
  mdiViewGridOutline,
} from '@mdi/js'
import { useI18n } from 'vue-i18n'
import { useDesktopStore } from '@/stores/desktop'

const { t } = useI18n()
const desktop = useDesktopStore()

function pinLabel(id: string): string {
  return desktop.isPinned(id) ? t('desktop.shell.apps.pinned') : t('desktop.shell.apps.pin')
}
</script>

<style scoped>
/* 对应设计稿 .studio 页面容器 */
.apps-page {
  display: flex;
  flex-direction: column;
  gap: 21px;
  width: 100%;
  max-width: 1170px;
  min-width: 0;
  margin: 0 auto;
  padding: 6px var(--page-gutter) 28px;
  overflow-y: auto;
  font-family: var(--jedi-font-ui);
  color: var(--text);
}

.page-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
  padding-top: 14px;
}

.page-title h1 {
  margin: 0;
  font-size: 27px;
  font-weight: 600;
  letter-spacing: -0.6px;
  line-height: 1.4;
}

.page-title small {
  display: block;
  margin-top: 7px;
  font-size: 13px;
  color: var(--text-muted);
}

/* 按钮（设计稿 .outline / .muted） */
.btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 10px;
  min-height: 40px;
  padding: 0 14px;
  border: 0;
  border-radius: 10px;
  font: inherit;
  font-size: 14px;
  text-decoration: none;
  cursor: pointer;
  transition: background-color var(--motion-fast) ease, color var(--motion-fast) ease,
    border-color var(--motion-fast) ease;
}

.btn-outline {
  border: 1px solid var(--border);
  background: var(--bg);
  color: var(--text);
}

.btn-outline:hover {
  border-color: var(--border-strong);
  background: rgb(var(--accent-rgb) / 0.06);
  color: var(--accent);
}

.btn-muted {
  color: var(--text-muted);
}

.btn-muted:hover {
  background: rgb(var(--accent-rgb) / 0.08);
  color: var(--accent);
}

.btn:focus-visible,
.card-link:focus-visible,
.link-blue:focus-visible,
.tool-item:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: 2px;
}

/* 应用卡片网格（设计稿 .grid.appgrid） */
.appgrid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(320px, 100%), 1fr));
  gap: 16px;
}

.app-card {
  display: flex;
  flex-direction: column;
  gap: 14px;
  min-width: 0;
  padding: 18px;
  border: 1px solid var(--border);
  border-radius: 13px;
  background: var(--bg);
  transition: border-color var(--motion-fast) ease, box-shadow var(--motion-fast) ease;
}

.app-card:hover {
  border-color: var(--border-strong);
  box-shadow: var(--shadow-md);
}

.card-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

/* tile 配色（设计稿 .tile 及蓝/绿/橙/紫变体） */
.tile {
  display: inline-grid;
  place-items: center;
  width: 42px;
  height: 42px;
  flex-shrink: 0;
  border: 1px solid rgb(var(--text-rgb) / 0.08);
  border-radius: 12px;
  background: rgb(var(--accent-rgb) / 0.1);
  color: var(--accent);
}

.tile--green {
  background: #e3f4ed;
  color: #197258;
}

.tile--orange {
  background: #fff0df;
  color: #96520e;
}

.tile--purple {
  background: #efe8ff;
  color: #6b46b6;
}

/* 深色主题统一回落到主题蓝染底 */
:global(.dark-theme) .tile--green,
:global(.dark-theme) .tile--orange,
:global(.dark-theme) .tile--purple {
  background: rgb(var(--accent-rgb) / 0.12);
  color: var(--accent);
}

.card-link {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 0;
  border-radius: 9px;
  color: inherit;
  text-decoration: none;
}

.card-link:hover {
  color: var(--accent);
}

.card-link .grow {
  flex: 1;
  min-width: 0;
}

.card-link h2 {
  margin: 0;
  font-size: 16px;
  font-weight: 600;
}

.card-link small {
  display: block;
  margin-top: 3px;
  font-size: 13px;
  color: var(--text-muted);
}

/* 助手能力分区（设计稿 .keyline / .item） */
.keyline {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  flex-wrap: wrap;
  border-top: 1px solid var(--border);
  padding-top: 14px;
}

.keyline h2 {
  margin: 0;
  font-size: 16px;
  font-weight: 600;
}

.link-blue {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  min-height: 36px;
  padding: 0 10px;
  border-radius: 9px;
  color: var(--accent);
  font-size: 14px;
  text-decoration: none;
}

.link-blue:hover {
  background: rgb(var(--accent-rgb) / 0.08);
}

.tool-item {
  display: flex;
  align-items: center;
  gap: 15px;
  width: 100%;
  min-height: 56px;
  padding: 12px;
  border-radius: 10px;
  color: inherit;
  text-decoration: none;
}

.tool-item:hover {
  background: rgb(var(--text-rgb) / 0.05);
}

.tool-item > :deep(.v-icon) {
  color: var(--text-muted);
  flex-shrink: 0;
}

.tool-item .grow {
  display: flex;
  flex-direction: column;
  gap: 2px;
  flex: 1;
  min-width: 0;
}

.tool-item b {
  font-size: 14px;
  font-weight: 600;
}

.tool-item small {
  font-size: 13px;
  color: var(--text-muted);
}

@media (max-width: 600px) {
  .apps-page {
    gap: 16px;
    padding: 4px 16px 18px;
  }

  .appgrid {
    grid-template-columns: 1fr;
  }
}
</style>
