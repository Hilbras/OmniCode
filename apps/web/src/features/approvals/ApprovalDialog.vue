<script setup lang="ts">
import { computed, ref } from 'vue';
import type { ApprovalView } from '../../api/generated';
import { t } from '../../i18n';
import {
  APPROVAL_OPTIONS,
  type ApprovalAnswer,
  approvalTitle,
  handleApprovalKey,
  openApproval,
  previewText,
} from './approval';

const props = defineProps<{ request: ApprovalView }>();
const emit = defineEmits<{ decide: [answer: ApprovalAnswer]; cancel: [] }>();

const state = ref(openApproval(props.request));
const preview = computed(() => previewText(props.request));
const title = computed(() => approvalTitle(props.request.tool_name));
const expanded = ref(false);

function choose(index: number) {
  state.value.selected = index;
  const option = APPROVAL_OPTIONS[index];
  if (!option) return;
  if (option.needsFeedback) {
    state.value.collecting = true;
    return;
  }
  emit('decide', { decision: option.choice === 'deny_feedback' ? 'deny' : option.choice });
}

function onKey(event: KeyboardEvent) {
  const result = handleApprovalKey(state.value, event.key);
  if (result.kind === 'ignored' || result.kind === 'handled') return;
  event.preventDefault();
  if (result.kind === 'cancel') emit('cancel');
  else emit('decide', result.answer);
}

function submitFeedback() {
  const reason = state.value.feedback.trim();
  if (reason) emit('decide', { decision: 'deny', reason });
}
</script>

<template>
  <dialog class="approval" open aria-modal="true" aria-labelledby="approval-title" @keydown="onKey">
    <header>
      <h2 id="approval-title">{{ title }}</h2>
      <span class="tool">{{ props.request.tool_name }}</span>
    </header>
    <pre class="args" :class="{ expanded }" @dblclick="expanded = !expanded">{{ preview }}</pre>
    <p class="hint">{{ t('approval.hint') }}</p>
    <menu v-if="!state.collecting">
      <li v-for="(option, index) in APPROVAL_OPTIONS" :key="option.choice">
        <button
          type="button"
          :class="{ selected: state.selected === index, danger: option.needsFeedback || option.choice === 'deny' }"
          :aria-pressed="state.selected === index"
          @click="choose(index)"
        >
          <kbd>{{ index + 1 }}</kbd> {{ t(`approval.${option.choice}`) }}
        </button>
      </li>
    </menu>
    <form v-else class="feedback" @submit.prevent="submitFeedback">
      <label for="feedback">{{ t('approval.whyReject') }}</label>
      <textarea id="feedback" v-model="state.feedback" rows="3" autofocus />
      <div class="row">
        <button type="submit" class="danger" :disabled="!state.feedback.trim()">
          {{ t('approval.deny') }}
        </button>
        <button type="button" @click="state.collecting = false">{{ t('approval.back') }}</button>
      </div>
    </form>
  </dialog>
</template>

<style scoped>
.approval {
  border: 1px solid var(--accent, #c9a227);
  border-radius: 10px;
  background: var(--bg, #141414);
  color: inherit;
  padding: 14px 16px;
  min-width: min(420px, 92vw);
  max-width: min(720px, 94vw);
}
header {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 10px;
}
h2 {
  font-size: 15px;
  margin: 0 0 8px;
}
.tool {
  font-size: 11px;
  opacity: 0.6;
}
.args {
  max-height: 180px;
  overflow: auto;
  padding: 8px;
  border-radius: 6px;
  background: color-mix(in srgb, var(--fg) 8%, transparent);
  font-size: 12px;
  white-space: pre-wrap;
}
.args.expanded {
  max-height: 60vh;
}
.hint {
  font-size: 11px;
  opacity: 0.6;
}
menu {
  list-style: none;
  padding: 0;
  margin: 8px 0 0;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
button.selected {
  border-color: var(--accent, #c9a227);
}
button.danger {
  border-color: var(--err, #b23a48);
  color: var(--err, #b23a48);
}
kbd {
  opacity: 0.6;
  margin-right: 6px;
}
.feedback {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
textarea {
  font: inherit;
  border-radius: 6px;
  border: 1px solid var(--border, #2a2a2a);
  background: transparent;
  color: inherit;
  padding: 6px;
}
.row {
  display: flex;
  gap: 8px;
}
</style>
