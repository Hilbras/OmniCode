<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { Spinner } from '@vendor/app-ui';
import type { BootStage, ConnectIssue } from '@vendor/app-core/lib';

const props = defineProps<{
  stage?: BootStage;
  retries?: number;
  issue?: ConnectIssue | null;
}>();

const { t } = useI18n();

const stageLabel = computed(() => {
  let label: string;
  switch (props.stage) {
    case 'auth':
      label = t('app.connectingStageAuth');
      break;
    case 'server':
      label = t('app.connectingStageServer');
      break;
    case 'config':
      label = t('app.connectingStageConfig');
      break;
    case 'sessions':
      label = t('app.connectingStageSessions');
      break;
    case 'session':
      label = t('app.connectingStageSession');
      break;
    default:
      return '';
  }
  if (props.retries !== undefined && props.retries > 0) {
    label += t('app.connectingRetrySuffix', { n: props.retries });
  }
  return label;
});

const issueTitle = computed(() => {
  switch (props.issue?.kind) {
    case 'network':
      return t('app.connectingIssueNetworkTitle');
    case 'timeout':
      return t('app.connectingIssueTimeoutTitle');
    case 'api':
      return t('app.connectingIssueApiTitle');
    case 'unknown':
      return t('app.connectingIssueUnknownTitle');
    default:
      return '';
  }
});

const issueMessage = computed(() => {
  switch (props.issue?.kind) {
    case 'network':
      return t('app.connectingIssueNetworkMessage');
    case 'timeout':
      return t('app.connectingIssueTimeoutMessage');
    case 'api':
    case 'unknown':
      return props.issue.message;
    default:
      return '';
  }
});
</script>

<template>
  <div class="gload" role="status" :aria-label="t('app.connecting')">
    <div class="gload-box">
      <div class="gload-logo" aria-hidden="true">
        <img class="gload-icon gload-icon-light" src="/brand/icon-light.svg" alt="" />
        <img class="gload-icon gload-icon-dark" src="/brand/icon-dark.svg" alt="" />
      </div>
      <Spinner size="md" :label="t('app.connecting')" />
      <div class="gload-textbox">
        <div class="gload-text">{{ t('app.connecting') }}</div>
        <div v-if="stageLabel" class="gload-stage">{{ stageLabel }}</div>
        <div v-if="issueTitle" class="gload-issue">{{ issueTitle }}</div>
        <div v-if="issueMessage" class="gload-issue-detail">{{ issueMessage }}</div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.gload {
  position: fixed;
  top: 0;
  left: 0;
  width: 100vw;
  height: 100vh;
  height: 100dvh;
  min-width: 100vw;
  min-height: 100dvh;
  z-index: var(--z-toast);
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--bg);
}
.gload-box {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 22px;
  transform: translateY(-6%);
}
.gload-logo {
  width: 84px;
  height: 84px;
  animation: gload-pop 0.55s cubic-bezier(0.22, 1, 0.36, 1) both;
}
.gload-icon {
  display: block;
  width: 100%;
  height: 100%;
}
.gload-icon-dark { display: none; }
html[data-color-scheme="dark"] .gload-icon-light { display: none; }
html[data-color-scheme="dark"] .gload-icon-dark { display: block; }
@media (prefers-color-scheme: dark) {
  html[data-color-scheme="system"] .gload-icon-light { display: none; }
  html[data-color-scheme="system"] .gload-icon-dark { display: block; }
}
.gload-text {
  font-family: var(--mono);
  font-size: var(--text-base);
  color: var(--muted);
  letter-spacing: 0.04em;
}
.gload-textbox {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
}
.gload-stage {
  font-size: var(--text-sm);
  color: var(--muted);
}
.gload-issue {
  max-width: 420px;
  text-align: center;
  font-size: var(--text-xs);
  color: var(--color-warning);
  overflow-wrap: anywhere;
}
.gload-issue-detail {
  max-width: 420px;
  text-align: center;
  font-size: var(--text-xs);
  color: var(--muted);
  overflow-wrap: anywhere;
}
@keyframes gload-pop {
  from { opacity: 0; transform: translateY(6px) scale(0.96); }
  to { opacity: 1; transform: translateY(0) scale(1); }
}
@media (prefers-reduced-motion: reduce) {
  .gload-logo { animation: none; }
}

.gload-text { font-family: var(--sans); }
</style>
