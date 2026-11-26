import { describe, expect, it } from 'vitest';
import type { DaemonOmnicodeWebApi } from '../src/api';
import { createOmnicodeWebClientCore } from '../src/client/createOmnicodeWebClientCore';

describe('createOmnicodeWebClientCore', () => {
  it('creates two isolated clients (no shared singleton state)', () => {
    const api = {} as unknown as DaemonOmnicodeWebApi;
    const a = createOmnicodeWebClientCore({ api });
    const b = createOmnicodeWebClientCore({ api });
    a.state.activeSessionId = 'x';
    expect(b.state.activeSessionId).not.toBe('x');
    expect(a.state).not.toBe(b.state);
  });

  it('copies every reducer-owned turn-state slice onto the public state', () => {
    const api = {} as unknown as DaemonOmnicodeWebApi;
    const core = createOmnicodeWebClientCore({ api });

    core.apply(
      { type: 'turnActiveChanged', sessionId: 'session-1', active: true },
      { sessionId: 'session-1', seq: 1 },
    );
    expect(core.state.turnActiveBySession['session-1']).toBe(true);
    expect(core.state.turnEndedPromptIdBySession['session-1']).toBeUndefined();

    core.apply(
      { type: 'turnActiveChanged', sessionId: 'session-1', active: false, promptId: 'prompt-1' },
      { sessionId: 'session-1', seq: 2 },
    );
    expect(core.state.turnActiveBySession['session-1']).toBeUndefined();
    expect(core.state.turnEndedPromptIdBySession['session-1']).toBe('prompt-1');
  });
});
