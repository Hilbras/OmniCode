// Question dialog state (spec 0026b R10): one tab per question plus a review
// tab, single/multi select, an implicit "Other" free-text choice and answers
// in the `{question: answer}` map the daemon expects.

import type { QuestionItem, QuestionView } from '../../api/generated';

export interface QuestionProgress {
  /** One entry per question: selected option labels plus optional free text. */
  answers: { labels: string[]; other: string }[];
  /** Tab index; the last tab is the review/submit tab. */
  tab: number;
}

export function openQuestions(view: QuestionView): QuestionProgress {
  return {
    answers: view.questions.map(() => ({ labels: [], other: '' })),
    tab: 0,
  };
}

export function isReviewTab(view: QuestionView, progress: QuestionProgress): boolean {
  return progress.tab === view.questions.length;
}

/** Whether a question has an answer (a label or free text). */
export function isAnswered(progress: QuestionProgress, index: number): boolean {
  const answer = progress.answers[index];
  return Boolean(answer && (answer.labels.length > 0 || answer.other.trim()));
}

export function allAnswered(progress: QuestionProgress): boolean {
  return progress.answers.every((_, index) => isAnswered(progress, index));
}

/** Toggle an option; single-select questions keep only the new choice. */
export function toggleOption(
  view: QuestionView,
  progress: QuestionProgress,
  questionIndex: number,
  label: string,
): void {
  const question = view.questions[questionIndex];
  const answer = progress.answers[questionIndex];
  if (!question || !answer) return;
  if (question.multi_select) {
    answer.labels = answer.labels.includes(label)
      ? answer.labels.filter((existing) => existing !== label)
      : [...answer.labels, label];
  } else {
    answer.labels = [label];
  }
}

/** Set the free-text "Other" answer; single-select clears option labels. */
export function setOther(
  view: QuestionView,
  progress: QuestionProgress,
  questionIndex: number,
  text: string,
): void {
  const question = view.questions[questionIndex];
  const answer = progress.answers[questionIndex];
  if (!question || !answer) return;
  answer.other = text;
  if (!question.multi_select && text.trim()) answer.labels = [];
}

/**
 * The `answers` map keyed by the question text (the daemon's
 * `QuestionAnswer::Answered` shape). Multi-select joins labels with ", ";
 * free text wins when present.
 */
export function answersPayload(
  view: QuestionView,
  progress: QuestionProgress,
): Record<string, string> {
  const out: Record<string, string> = {};
  view.questions.forEach((question: QuestionItem, index) => {
    const answer = progress.answers[index];
    if (!answer) return;
    const text = answer.other.trim() || answer.labels.join(', ');
    if (text) out[question.question] = text;
  });
  return out;
}

/** Move to the next tab (wraps across questions and the review tab). */
export function nextTab(view: QuestionView, progress: QuestionProgress): void {
  progress.tab = (progress.tab + 1) % (view.questions.length + 1);
}

export function previousTab(view: QuestionView, progress: QuestionProgress): void {
  progress.tab = (progress.tab + view.questions.length) % (view.questions.length + 1);
}
