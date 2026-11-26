import { afterEach, describe, expect, it, vi } from 'vitest';
import { computeTurnDiff, type TurnDiffResult } from '../src/chat/turnDiff.worker';

interface WorkerSelf {
  onmessage?: (event: MessageEvent<{ before: string; after: string }>) => void;
  postMessage: (value: TurnDiffResult) => void;
}

describe('computeTurnDiff', () => {
  it('returns context, deletion and addition rows for a changed file', () => {
    const result = computeTurnDiff('a\nb\n', 'a\nc\n');
    expect(result.unavailable).toBeUndefined();
    expect(result.lines?.map((line) => line.type)).toEqual(['context', 'del', 'add']);
  });

  it('reports size_limit when either side exceeds the line cap', () => {
    const large = Array.from({ length: 5001 }, (_value, index) => `line ${index}`).join('\n');
    const result = computeTurnDiff(large, 'x');
    expect(result.lines).toBeNull();
    expect(result.unavailable).toEqual({ reason: 'size_limit' });
  });
});

describe('worker message bridge', () => {
  // The module registers `self.onmessage` only when a `self` global exists, so
  // the Node test project exercises that branch through a stubbed worker scope.
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.resetModules();
  });

  it('posts computeTurnDiff(before, after) through the registered handler', async () => {
    const postMessage = vi.fn<(value: TurnDiffResult) => void>();
    vi.stubGlobal('self', { postMessage } satisfies WorkerSelf);
    vi.resetModules();
    await import('../src/chat/turnDiff.worker');

    const worker = globalThis.self as unknown as WorkerSelf;
    expect(typeof worker.onmessage).toBe('function');
    worker.onmessage?.({
      data: { before: 'a\nb\n', after: 'a\nc\n' },
    } as MessageEvent<{ before: string; after: string }>);

    expect(postMessage).toHaveBeenCalledTimes(1);
    const [result] = postMessage.mock.calls[0] ?? [];
    expect(result?.unavailable).toBeUndefined();
    expect(result?.lines?.map((line) => line.type)).toEqual(['context', 'del', 'add']);
  });
});
