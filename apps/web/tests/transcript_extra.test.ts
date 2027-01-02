// Extended projector/model tests (WEB-09): real SDK event shapes, goals,
// todos, file diffs, hidden prompts, steer dedupe and notice tones.

import { describe, expect, it } from 'vitest';
import { applyEvent, applyEvents, emptyChat } from '../src/lib/events';

const ev = (kind: string, seq: number, payload: Record<string, unknown> = {}) => ({
  kind,
  seq,
  payload,
  ts: 1_700_000_000_000 + seq,
});

describe('transcript projector extras', () => {
  it('pairs real tool_call batches with tool_result payloads', () => {
    const state = applyEvents(emptyChat(), [
      ev('tool_call', 1, {
        calls: [
          { id: 'c1', name: 'Read', args: { file_path: 'a.ts' } },
          { id: 'c2', name: 'Bash', args: { command: 'false' } },
        ],
      }),
      ev('tool_result', 2, {
        call_id: 'c1',
        name: 'Read',
        output: 'line',
        is_error: false,
        truncated: true,
      }),
      ev('tool_result', 3, {
        call_id: 'c2',
        name: 'Bash',
        output: 'boom',
        is_error: true,
        metadata: { exit: 1 },
      }),
    ]);
    expect(state.entries.map((entry) => entry.role)).toEqual(['tool', 'tool']);
    expect(state.entries[0]?.tool?.status).toBe('ok');
    expect(state.entries[0]?.tool?.truncated).toBe(true);
    expect(state.entries[1]?.tool?.status).toBe('error');
    expect(state.entries[1]?.tool?.output).toBe('boom');
    expect((state.entries[1]?.tool?.metadata as { exit?: number })?.exit).toBe(1);
  });

  it('streams thinking and accumulates assistant_message without duplicating thought', () => {
    const state = applyEvents(emptyChat(), [
      ev('prompt_submitted', 1, { text: 'q' }),
      ev('assistant_delta', 2, { thinking: 'plan' }),
      ev('assistant_delta', 3, { text: 'answer ' }),
      ev('assistant_message', 4, {
        text: 'done',
        thinking: 'plan',
        usage: { input_tokens: 10, output_tokens: 2, cache_read_tokens: 3 },
      }),
    ]);
    expect(state.entries[0]?.role).toBe('user');
    const assistant = state.entries[1];
    expect(assistant?.text).toBe('answer done');
    expect(assistant?.thinking).toBe('plan');
    expect(assistant?.streaming).toBe(false);
    expect(state.contextTokens).toBe(15);
    expect(state.promptRunning).toBe(true);
  });

  it('marks hidden prompts, keeps steer text once, and tracks todos/goals/files', () => {
    const state = applyEvents(emptyChat(), [
      ev('prompt_submitted', 1, { text: 'goal keep going', hidden: true, source: 'goal' }),
      ev('steer_delivered', 2, { text: 'focus on tests' }),
      ev('steer_delivered', 2, { text: 'focus on tests' }),
      ev('todo_updated', 3, {
        todos: [
          { title: 'write tests', status: 'in_progress' },
          { title: 'ship', status: 'pending' },
        ],
      }),
      ev('goal_set', 4, { goal: { goalId: 'g1', objective: 'ship', status: 'active' } }),
      ev('file_changed', 5, { turn_seq: 2, path: 'src/a.ts', op: 'modified' }),
      ev('turn_diff', 5, { turn_seq: 2, files: [{ path: 'src/a.ts' }] }),
    ]);
    const userEntries = state.entries.filter((entry) => entry.role === 'user');
    expect(userEntries).toHaveLength(2);
    expect(userEntries[0]?.hidden).toBe(true);
    expect(userEntries[1]?.steered).toBe(true);
    expect(state.todos.map((todo) => todo.title)).toEqual(['write tests', 'ship']);
    expect((state.goal as { objective?: string })?.objective).toBe('ship');
    expect(state.fileChanges).toEqual([{ turnSeq: 2, path: 'src/a.ts', op: 'modified' }]);
    expect(Object.keys(state.turnDiffs)).toEqual(['2']);
  });

  it('surfaces retry, guard, skill, notify and note error notices', () => {
    let state = emptyChat();
    state = applyEvent(state, ev('retry_scheduled', 1, { attempt: 2, error_class: 'rate_limit' }));
    expect(state.notice).toContain('retrying (2)');
    state = applyEvent(state, ev('guard_stopped', 2, { guard: 'loop', reason: 'repetition' }));
    expect(state.notice).toContain('guard stopped: loop');
    state = applyEvent(state, ev('skill_activated', 3, { skill_name: 'review' }));
    expect(state.notice).toContain('skill activated: review');
    state = applyEvent(state, ev('note', 4, { error: 'provider down', phase: 'model' }));
    expect(state.notice).toBe('provider down');
    expect(state.notices.at(-1)?.tone).toBe('error');
  });

  it('closes streaming on turn_finished and records turn outcomes', () => {
    let state = applyEvent(emptyChat(), ev('assistant_delta', 1, { text: 'streaming' }));
    expect(state.entries[0]?.streaming).toBe(true);
    state = applyEvent(state, ev('turn_finished', 2));
    expect(state.entries[0]?.streaming).toBe(false);
    expect(state.promptRunning).toBe(false);
    state = applyEvent(state, ev('note', 3, { turn_outcome: 'completed', steps: 2 }));
    expect(state.lastOutcome).toBe('completed');
  });
});
