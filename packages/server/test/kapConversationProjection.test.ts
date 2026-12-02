import { describe, expect, it } from 'vitest';

import type { TranscriptTurn } from '@hilbras/omnicode-transcript';

import {
  diffTurns,
  projectTurns,
  type KapTurn,
  type SentState,
} from '../src/transport/ws/kap/conversationProjection';

const NOW = '2026-01-01T00:00:00.000Z';

function turn(overrides: Partial<TranscriptTurn> = {}): TranscriptTurn {
  return {
    kind: 'turn',
    turnId: 't0',
    ordinal: 0,
    state: 'completed',
    origin: { kind: 'user' },
    steps: [
      {
        kind: 'step',
        stepId: 't0.1',
        turnId: 't0',
        ordinal: 1,
        state: 'completed',
        frames: [
          {
            kind: 'text',
            frameId: 'f_user',
            role: 'user',
            text: 'hello',
            promptIds: ['p1'],
          },
          {
            kind: 'thinking',
            frameId: 'f_think',
            text: 'thinking…',
          },
          {
            kind: 'tool',
            frameId: 'f_tool',
            toolCallId: 'call_1',
            name: 'read_file',
            state: 'done',
            input: { path: 'a.ts' },
            output: 'contents',
          },
          {
            kind: 'text',
            frameId: 'f_assistant',
            role: 'assistant',
            text: 'hi there',
          },
        ],
      },
    ],
    startedAt: NOW,
    endedAt: NOW,
    ...overrides,
  } as unknown as TranscriptTurn;
}

describe('KAP conversation projection', () => {
  it('maps transcript frames to KAP items', () => {
    const turns = projectTurns({ turns: [turn()], now: () => NOW });
    expect(turns).toHaveLength(1);
    const [first] = turns;
    if (first === undefined) throw new Error('missing turn');
    expect(first.turn_id).toBe('t0');
    expect(first.status).toBe('ended');
    expect(first.outcome).toBe('completed');
    expect(first.items.map((item) => item.type)).toEqual([
      'user_message',
      'reasoning',
      'tool_call',
      'assistant_message',
    ]);
    const user = first.items[0];
    if (user?.type !== 'user_message') throw new Error('expected user_message');
    expect(user.text).toBe('hello');
    expect(user.placement).toBe('opener');
    expect(user.prompt_ids).toEqual(['p1']);
    expect(user.origin).toEqual({ kind: 'user' });
    const tool = first.items[2];
    if (tool?.type !== 'tool_call') throw new Error('expected tool_call');
    expect(tool.name).toBe('read_file');
    expect(tool.output).toBe('contents');
    expect(tool.status).toBe('ended');
  });

  it('synthesizes the opener from the turn prompt and marks later user frames as steers', () => {
    const turns = projectTurns({
      turns: [
        turn({
          prompt: 'open the file',
          triggerPromptId: 'p0',
          steps: [
            {
              kind: 'step',
              stepId: 't0.1',
              turnId: 't0',
              ordinal: 1,
              state: 'completed',
              frames: [
                { kind: 'text', frameId: 'f_steer', role: 'user', text: 'also check this' },
                { kind: 'text', frameId: 'f_assistant', role: 'assistant', text: 'done' },
              ],
            },
          ],
        } as unknown as Partial<TranscriptTurn>),
      ],
      now: () => NOW,
    });
    const [first] = turns;
    if (first === undefined) throw new Error('missing turn');
    expect(first.items.map((item) => item.type)).toEqual([
      'user_message',
      'user_message',
      'assistant_message',
    ]);
    const opener = first.items[0];
    if (opener?.type !== 'user_message') throw new Error('expected opener');
    expect(opener.item_id).toBe('t0.opener');
    expect(opener.placement).toBe('opener');
    expect(opener.text).toBe('open the file');
    expect(opener.prompt_ids).toEqual(['p0']);
    const steer = first.items[1];
    if (steer?.type !== 'user_message') throw new Error('expected steer');
    expect(steer.placement).toBe('steer');
    expect(steer.text).toBe('also check this');
  });

  it('emits a seed then incremental deltas as text grows and the turn ends', () => {
    const running = turn({
      state: 'running',
      endedAt: undefined,
      steps: [
        {
          kind: 'step',
          stepId: 't0.1',
          turnId: 't0',
          ordinal: 1,
          state: 'running',
          frames: [
            { kind: 'text', frameId: 'f_user', role: 'user', text: 'hello', promptIds: ['p1'] },
            { kind: 'text', frameId: 'f_assistant', role: 'assistant', text: 'hi' },
          ],
        },
      ],
    } as unknown as Partial<TranscriptTurn>);
    const projected = projectTurns({ turns: [running], now: () => NOW });
    const state: SentState = new Map();
    const seed = diffTurns(state, projected);
    expect(seed.map((frame) => frame.type)).toEqual([
      'turn.started',
      'item.started',
      'item.started',
    ]);

    const grown = projectTurns({
      turns: [
        turn({
          state: 'running',
          endedAt: undefined,
          steps: [
            {
              kind: 'step',
              stepId: 't0.1',
              turnId: 't0',
              ordinal: 1,
              state: 'running',
              frames: [
                { kind: 'text', frameId: 'f_user', role: 'user', text: 'hello', promptIds: ['p1'] },
                { kind: 'text', frameId: 'f_assistant', role: 'assistant', text: 'hi there' },
              ],
            },
          ],
        } as unknown as Partial<TranscriptTurn>),
      ],
      now: () => NOW,
    });
    const deltas = diffTurns(state, grown);
    expect(deltas).toContainEqual({
      type: 'item.delta',
      turn_id: 't0',
      item_id: 'f_assistant',
      field: 'text',
      delta: ' there',
    });

    const finished = projectTurns({ turns: [turn()], now: () => NOW });
    const endFrames = diffTurns(state, finished);
    expect(endFrames.some((frame) => frame.type === 'turn.ended')).toBe(true);
  });

  it('reports removed turns', () => {
    const state: SentState = new Map();
    const seeded: KapTurn[] = projectTurns({ turns: [turn()], now: () => NOW });
    diffTurns(state, seeded);
    expect(diffTurns(state, [])).toEqual([{ type: 'turns.removed', turn_ids: ['t0'] }]);
  });
});
