// Approval / question / plan dialogs (spec 0026b R9-R11): state machines and
// the round trip through the interactions store.

import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ApprovalView, QuestionView } from '../src/api/generated';
import ApprovalDialog from '../src/features/approvals/ApprovalDialog.vue';
import {
  APPROVAL_OPTIONS,
  answerFor,
  approvalTitle,
  handleApprovalKey,
  openApproval,
  submitFeedback,
} from '../src/features/approvals/approval';
import QuestionDialog from '../src/features/questions/QuestionDialog.vue';
import {
  allAnswered,
  answersPayload,
  nextTab,
  openQuestions,
  setOther,
  toggleOption,
} from '../src/features/questions/question';
import { useInteractionsStore } from '../src/stores/interactions';

const approval = (id = 'ap-1'): ApprovalView => ({
  action: 'rm -rf build',
  args: { command: 'rm -rf build' },
  expires_at_ms: 2,
  id,
  requested_at_ms: 1,
  session_id: 's-1',
  tool_call_id: 'c-1',
  tool_name: 'Bash',
});

const question = (): QuestionView => ({
  expires_at_ms: 2,
  id: 'q-1',
  requested_at_ms: 1,
  session_id: 's-1',
  tool_call_id: 'c-2',
  questions: [
    {
      question: 'Which database?',
      header: 'Storage',
      options: [{ label: 'SQLite' }, { label: 'Postgres', description: 'needs a server' }],
    },
    {
      question: 'Which features?',
      multi_select: true,
      options: [{ label: 'search' }, { label: 'tasks' }],
    },
  ],
});

describe('approval state machine', () => {
  it('starts on Reject and maps keys 1-4 to decisions', () => {
    const state = openApproval(approval());
    expect(APPROVAL_OPTIONS[state.selected]?.choice).toBe('deny');
    expect(handleApprovalKey(state, '1')).toEqual({
      kind: 'answer',
      answer: { decision: 'allow' },
    });
    expect(handleApprovalKey(state, '2')).toEqual({
      kind: 'answer',
      answer: { decision: 'allow_session' },
    });
    expect(handleApprovalKey(state, '3')).toEqual({ kind: 'answer', answer: { decision: 'deny' } });
  });

  it('collects feedback for "reject with feedback" and requires text', () => {
    const state = openApproval(approval());
    expect(handleApprovalKey(state, '4')).toEqual({ kind: 'handled' });
    expect(state.collecting).toBe(true);
    expect(submitFeedback(state)).toBeNull();
    state.feedback = '  use a scratch dir  ';
    expect(submitFeedback(state)).toEqual({ decision: 'deny', reason: 'use a scratch dir' });
  });

  it('Esc cancels and Enter answers the selection', () => {
    const state = openApproval(approval());
    expect(handleApprovalKey(state, 'Escape')).toEqual({ kind: 'cancel' });
    state.selected = 0;
    expect(handleApprovalKey(state, 'Enter')).toEqual({
      kind: 'answer',
      answer: { decision: 'allow' },
    });
    expect(answerFor(state)).toEqual({ decision: 'allow' });
  });

  it('uses the TUI copy for titles and previews the action', () => {
    expect(approvalTitle('Bash')).toBe('Run this command?');
    expect(approvalTitle('Write')).toBe('Write this file?');
    expect(approvalTitle('Mystery')).toBe('Approve Mystery?');
  });
});

describe('question dialog', () => {
  it('collects single, multi and free-text answers into the payload', () => {
    const view = question();
    const progress = openQuestions(view);
    expect(allAnswered(progress)).toBe(false);
    toggleOption(view, progress, 0, 'SQLite');
    toggleOption(view, progress, 1, 'search');
    toggleOption(view, progress, 1, 'tasks');
    expect(progress.answers[1]?.labels).toEqual(['search', 'tasks']);
    expect(allAnswered(progress)).toBe(true);
    expect(answersPayload(view, progress)).toEqual({
      'Which database?': 'SQLite',
      'Which features?': 'search, tasks',
    });
  });

  it('single-select replaces and free text clears the option choice', () => {
    const view = question();
    const progress = openQuestions(view);
    toggleOption(view, progress, 0, 'SQLite');
    toggleOption(view, progress, 0, 'Postgres');
    expect(progress.answers[0]?.labels).toEqual(['Postgres']);
    setOther(view, progress, 0, 'MySQL');
    expect(progress.answers[0]?.labels).toEqual([]);
    expect(answersPayload(view, progress)['Which database?']).toBe('MySQL');
    nextTab(view, progress);
    expect(progress.tab).toBe(1);
    nextTab(view, progress);
    nextTab(view, progress);
    expect(progress.tab).toBe(0);
  });
});

describe('dialogs over the interactions store', () => {
  beforeEach(() => setActivePinia(createPinia()));

  it('answers a pending approval through the daemon route', async () => {
    const store = useInteractionsStore();
    const client = {
      request: vi.fn(async () => ({})),
      onFrame: () => () => {},
    };
    store.upsertApproval(approval('ap-9'));
    const wrapper = mount(ApprovalDialog, { props: { request: approval('ap-9') } });
    const buttons = wrapper.findAll('menu button');
    expect(buttons).toHaveLength(4);
    await buttons[0]?.trigger('click');
    expect(wrapper.emitted('decide')?.[0]).toEqual([{ decision: 'allow' }]);

    await store.decide(client as never, 'ap-9', 'allow');
    expect(client.request).toHaveBeenCalledWith('POST', '/api/v1/approvals/ap-9', {
      decision: 'allow',
      reason: null,
    });
    expect(store.approvals).toHaveLength(0);
    wrapper.unmount();
  });

  it('submits a question answer and dismisses', async () => {
    const store = useInteractionsStore();
    const client = { request: vi.fn(async () => ({})), onFrame: () => () => {} };
    store.upsertQuestion(question());
    const wrapper = mount(QuestionDialog, { props: { request: question() } });
    const radios = wrapper.findAll('input[type="radio"]');
    await radios[0]?.setValue(true);
    await flushPromises();
    // Move to the multi-select tab, pick one, then the review tab.
    await wrapper.findAll('footer button')[1]?.trigger('click');
    await wrapper.findAll('input[type="checkbox"]')[0]?.setValue(true);
    await wrapper.findAll('footer button')[1]?.trigger('click');
    const review = wrapper.findAll('footer button');
    await review[review.length - 2]?.trigger('click');
    const emitted = wrapper.emitted('answer')?.[0]?.[0];
    expect(emitted).toEqual({
      'Which database?': 'SQLite',
      'Which features?': 'search',
    });

    await store.answer(client as never, 'q-1', emitted as Record<string, string>);
    expect(client.request).toHaveBeenCalledWith('POST', '/api/v1/questions/q-1', {
      answers: { 'Which database?': 'SQLite', 'Which features?': 'search' },
    });
    expect(store.questions).toHaveLength(0);
    wrapper.unmount();
  });

  it('tracks approval_request / approval_resolved frames', () => {
    const store = useInteractionsStore();
    let emit: (frame: unknown) => void = () => {};
    const client = {
      onFrame: (listener: (frame: unknown) => void) => {
        emit = listener;
        return () => {};
      },
    };
    store.listen(client as never);
    emit({ type: 'approval_request', request: approval('ap-1') });
    emit({ type: 'question_request', request: question() });
    expect(store.pendingCount).toBe(2);
    emit({ type: 'approval_resolved', id: 'ap-1', decision: 'deny', session_id: 's-1' });
    expect(store.approvals).toHaveLength(0);
    expect(store.questions).toHaveLength(1);
    emit({ type: 'question_resolved', id: 'q-1', dismissed: true, session_id: 's-1', answers: {} });
    expect(store.pendingCount).toBe(0);
  });
});
