<script setup lang="ts">
// Mounts the pending approval/question dialogs (spec 0026b): one at a time,
// oldest first, driven by the interactions store.

import { computed } from 'vue';
import type { DaemonClient } from '../../api/daemon';
import { useInteractionsStore } from '../../stores/interactions';
import ApprovalDialog from '../approvals/ApprovalDialog.vue';
import type { ApprovalAnswer } from '../approvals/approval';
import QuestionDialog from '../questions/QuestionDialog.vue';

const props = defineProps<{ client: DaemonClient }>();
const store = useInteractionsStore();
const approval = computed(() => store.approvals[0]);
const question = computed(() => (approval.value ? undefined : store.questions[0]));

async function decide(answer: ApprovalAnswer) {
  const current = approval.value;
  if (!current) return;
  try {
    await store.decide(props.client, current.id, answer.decision, answer.reason);
  } catch {
    store.approvals = store.approvals.filter((row) => row.id !== current.id);
  }
}

async function cancelApproval() {
  await decide({ decision: 'deny', reason: 'rejected' });
}

async function answer(payload: Record<string, string>) {
  const current = question.value;
  if (!current) return;
  await store.answer(props.client, current.id, payload);
}

async function dismiss() {
  const current = question.value;
  if (!current) return;
  await store.dismiss(props.client, current.id);
}
</script>

<template>
  <ApprovalDialog
    v-if="approval"
    :key="approval.id"
    :request="approval"
    @decide="decide"
    @cancel="cancelApproval"
  />
  <QuestionDialog
    v-else-if="question"
    :key="question.id"
    :request="question"
    @answer="answer"
    @dismiss="dismiss"
  />
</template>
