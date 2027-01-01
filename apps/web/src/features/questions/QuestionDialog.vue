<script setup lang="ts">
import { computed, ref } from 'vue';
import type { QuestionView } from '../../api/generated';
import { t } from '../../i18n';
import {
  allAnswered,
  answersPayload,
  isAnswered,
  isReviewTab,
  nextTab,
  openQuestions,
  previousTab,
  setOther,
  toggleOption,
} from './question';

const props = defineProps<{ request: QuestionView }>();
const emit = defineEmits<{ answer: [answers: Record<string, string>]; dismiss: [] }>();

const progress = ref(openQuestions(props.request));
const current = computed(() => props.request.questions[progress.value.tab]);
const review = computed(() => isReviewTab(props.request, progress.value));
const payload = computed(() => answersPayload(props.request, progress.value));

function submit() {
  if (!allAnswered(progress.value)) return;
  emit('answer', payload.value);
}

function onKey(event: KeyboardEvent) {
  if (event.key === 'Escape') emit('dismiss');
  else if (event.key === 'ArrowRight' || event.key === 'Tab') {
    event.preventDefault();
    nextTab(props.request, progress.value);
  } else if (event.key === 'ArrowLeft') {
    event.preventDefault();
    previousTab(props.request, progress.value);
  }
}
</script>

<template>
  <dialog class="question" open aria-modal="true" aria-labelledby="question-title" @keydown="onKey">
    <header>
      <span v-if="current && current.header" class="header">{{ current.header }}</span>
      <h2 id="question-title">{{ review ? t('question.review') : current?.question }}</h2>
      <span class="tabs">{{ progress.tab + 1 }} / {{ props.request.questions.length + 1 }}</span>
    </header>
    <p v-if="current?.body && !review" class="body">{{ current.body }}</p>

    <template v-if="current && !review">
      <ul class="options">
        <li v-for="option in current.options ?? []" :key="option.label">
          <label>
            <input
              :type="current.multi_select ? 'checkbox' : 'radio'"
              :checked="progress.answers[progress.tab]?.labels.includes(option.label)"
              @change="toggleOption(props.request, progress, progress.tab, option.label)"
            />
            <span class="label">{{ option.label }}</span>
            <span v-if="option.description" class="description">{{ option.description }}</span>
          </label>
        </li>
        <li>
          <label class="other">
            <span class="label">{{ current.other_label ?? t('question.other') }}</span>
            <input
              type="text"
              :placeholder="current.other_description ?? t('question.otherPlaceholder')"
              :aria-label="current.other_label ?? t('question.other')"
              :value="progress.answers[progress.tab]?.other"
              @input="
                setOther(
                  props.request,
                  progress,
                  progress.tab,
                  ($event.target as HTMLInputElement).value,
                )
              "
            />
          </label>
        </li>
      </ul>
    </template>

    <ul v-else class="review">
      <li v-for="(question, index) in props.request.questions" :key="question.question">
        <span class="q">{{ question.question }}</span>
        <span class="a" :class="{ missing: !isAnswered(progress, index) }">
          {{ payload[question.question] ?? t('question.unanswered') }}
        </span>
      </li>
    </ul>

    <footer>
      <button type="button" @click="previousTab(props.request, progress)">
        {{ t('question.back') }}
      </button>
      <button v-if="!review" type="button" @click="nextTab(props.request, progress)">
        {{ t('question.next') }}
      </button>
      <button v-else type="button" class="primary" :disabled="!allAnswered(progress)" @click="submit">
        {{ t('question.submit') }}
      </button>
      <button type="button" class="ghost" @click="emit('dismiss')">{{ t('question.dismiss') }}</button>
    </footer>
  </dialog>
</template>

<style scoped>
.question {
  border: 1px solid var(--accent, #c9a227);
  border-radius: 10px;
  background: var(--bg, #141414);
  color: inherit;
  padding: 14px 16px;
  min-width: min(440px, 92vw);
  max-width: min(760px, 94vw);
}
header {
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.header,
.tabs {
  font-size: 11px;
  opacity: 0.6;
}
h2 {
  font-size: 15px;
  margin: 0;
}
.body {
  font-size: 12px;
  opacity: 0.8;
}
.options,
.review {
  list-style: none;
  padding: 0;
  margin: 10px 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.options label {
  display: grid;
  grid-template-columns: auto 1fr;
  gap: 4px 8px;
  align-items: baseline;
  cursor: pointer;
}
.description {
  grid-column: 2;
  font-size: 11px;
  opacity: 0.65;
}
.other {
  grid-template-columns: 1fr;
}
.review li {
  display: flex;
  justify-content: space-between;
  gap: 12px;
  font-size: 12px;
}
.a {
  font-weight: 600;
}
.a.missing {
  opacity: 0.5;
  font-weight: 400;
}
footer {
  display: flex;
  gap: 8px;
  justify-content: flex-end;
}
input[type='text'] {
  width: 100%;
  margin-top: 4px;
  padding: 6px 8px;
  border-radius: 6px;
  border: 1px solid var(--border, #2a2a2a);
  background: transparent;
  color: inherit;
  font: inherit;
}
</style>
