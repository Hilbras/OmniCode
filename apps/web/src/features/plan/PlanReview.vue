<script setup lang="ts">
// Plan review pane (spec 0026b R11): shows the plan document and the two
// decisions — approve (ExitPlanMode) or reject with feedback.

import { computed, ref } from 'vue';
import { t } from '../../i18n';
import { renderMarkdown } from '../../lib/markdown';

const props = defineProps<{ plan: string }>();
const emit = defineEmits<{ approve: []; reject: [reason: string] }>();

const html = computed(() => renderMarkdown(props.plan));
const rejecting = ref(false);
const reason = ref('');

function reject() {
  const text = reason.value.trim();
  if (text) emit('reject', text);
}
</script>

<template>
  <section class="plan" aria-labelledby="plan-title">
    <header>
      <h2 id="plan-title">{{ t('plan.title') }}</h2>
      <span class="hint">{{ t('plan.hint') }}</span>
    </header>
    <div class="markdown" v-html="html" />
    <form v-if="rejecting" class="reject" @submit.prevent="reject">
      <label for="plan-feedback">{{ t('plan.feedback') }}</label>
      <textarea id="plan-feedback" v-model="reason" rows="3" autofocus />
      <div class="row">
        <button type="submit" class="danger" :disabled="!reason.trim()">
          {{ t('plan.sendFeedback') }}
        </button>
        <button type="button" @click="rejecting = false">{{ t('plan.back') }}</button>
      </div>
    </form>
    <footer v-else>
      <button type="button" class="danger" @click="rejecting = true">
        {{ t('plan.requestChanges') }}
      </button>
      <button type="button" class="primary" @click="emit('approve')">
        {{ t('plan.approve') }}
      </button>
    </footer>
  </section>
</template>

<style scoped>
.plan {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 12px 16px;
  border: 1px solid var(--accent, #c9a227);
  border-radius: 10px;
  margin: 0 16px 10px;
}
header {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
}
h2 {
  font-size: 14px;
  margin: 0;
}
.hint {
  font-size: 11px;
  opacity: 0.6;
}
.markdown {
  max-height: 40vh;
  overflow-y: auto;
  font-size: 13px;
}
footer,
.row {
  display: flex;
  gap: 8px;
  justify-content: flex-end;
}
button.danger {
  border-color: var(--err, #b23a48);
  color: var(--err, #b23a48);
}
.reject {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
textarea {
  font: inherit;
  padding: 6px;
  border-radius: 6px;
  border: 1px solid var(--border, #2a2a2a);
  background: transparent;
  color: inherit;
}
</style>
