// Deterministic reducer tests (spec 0026 R2/R9): the same events always give
// the same transcript, live or replayed.

import { describe, expect, it } from 'vitest';
import { applyEvent, applyEvents, emptyChat } from '../src/lib/events';

const ev = (kind: string, seq: number, payload: Record<string, unknown> = {}) => ({
  kind,
  seq,
  payload,
});

describe('applyEvent', () => {
  it('builds a user turn then streams assistant text and thinking', () => {
    const state = applyEvents(emptyChat(), [
      ev('prompt_submitted', 1, { text: 'hello' }),
      ev('thinking_delta', 2, { text: 'pondering' }),
      ev('assistant_delta', 2, { text: 'Hi' }),
      ev('assistant_delta', 3, { text: ' there' }),
      ev('assistant_message', 3, { text: '!' }),
    ]);
    expect(state.entries.map((entry) => entry.role)).toEqual(['user', 'assistant']);
    const assistant = state.entries[1];
    expect(assistant?.text).toBe('Hi there!');
    expect(assistant?.thinking).toBe('pondering');
    expect(assistant?.streaming).toBe(false);
    expect(state.lastSeq).toBe(3);
  });

  it('keeps a second prompt as a new user turn and a new assistant turn', () => {
    const state = applyEvents(emptyChat(), [
      ev('prompt_submitted', 1, { text: 'one' }),
      ev('assistant_delta', 2, { text: 'first' }),
      ev('prompt_submitted', 3, { text: 'two' }),
      ev('assistant_delta', 4, { text: 'second' }),
    ]);
    expect(state.entries.map((entry) => `${entry.role}:${entry.text}`)).toEqual([
      'user:one',
      'assistant:first',
      'user:two',
      'assistant:second',
    ]);
  });

  it('tracks tool cards from start to finish, including errors', () => {
    const state = applyEvents(emptyChat(), [
      ev('tool_call_started', 1, {
        tool_call_id: 'c1',
        tool_name: 'Bash',
        args: { command: 'ls' },
      }),
      ev('tool_call_finished', 2, { tool_call_id: 'c1', output: 'a.txt' }),
      ev('tool_call_started', 3, { tool_call_id: 'c2', tool_name: 'Read' }),
      ev('tool_result', 4, { tool_call_id: 'c2', is_error: true, output: 'denied' }),
    ]);
    const [first, second] = state.entries;
    expect(first?.tool?.status).toBe('ok');
    expect(first?.tool?.output).toBe('a.txt');
    expect(first?.tool?.args).toEqual({ command: 'ls' });
    expect(second?.tool?.status).toBe('error');
  });

  it('is deterministic: replaying the same events yields equal state', () => {
    const events = [
      ev('prompt_submitted', 1, { text: 'x' }),
      ev('assistant_delta', 2, { text: 'y' }),
      ev('tool_call_started', 3, { tool_call_id: 't', tool_name: 'Bash' }),
    ];
    const once = applyEvents(emptyChat(), events);
    const twice = applyEvents(emptyChat(), events);
    expect(twice).toEqual(once);
    // Re-applying onto a fresh state from a replay cursor is the same.
    const partial = applyEvents(emptyChat(), events.slice(0, 2));
    const resumed = applyEvents(partial, events.slice(2));
    expect(resumed).toEqual(once);
  });

  it('records notices for compaction/usage and unknown kinds instead of dropping', () => {
    const compacted = applyEvent(emptyChat(), ev('compaction_applied', 1, { summary: 'trimmed' }));
    expect(compacted.notice).toContain('compaction applied');
    const usage = applyEvent(emptyChat(), ev('usage', 2, { context_tokens: 1234 }));
    expect(usage.contextTokens).toBe(1234);
    const unknown = applyEvent(emptyChat(), ev('brand_new_kind', 3));
    expect(unknown.notice).toBe('event brand_new_kind');
    expect(unknown.lastSeq).toBe(3);
  });

  it('does not mutate a frozen state object', () => {
    const state = emptyChat();
    const snapshot = JSON.stringify(state);
    const next = applyEvent(state, ev('assistant_delta', 1, { text: 'a' }));
    expect(JSON.stringify(state)).toBe(snapshot);
    expect(next).not.toBe(state);
  });
});
