import { describe, expect, it } from 'vitest';

import type { IAgentToolExecutorService } from '#/agent/toolExecutor/toolExecutor';
import type { HostFileStat, IHostFileSystem } from '#/os/interface/hostFileSystem';

import { AgentFileReadCacheService } from '#/agent/fileReadCache/fileReadCacheService';

function compose() {
  let stat: HostFileStat | null = { isFile: true, isDirectory: false, size: 10, mtimeMs: 1 };
  let before: ((event: unknown) => void) | undefined;
  const executor = {
    onBeforeExecuteTool: (handler: (event: unknown) => void) => {
      before = handler;
      return { dispose: () => undefined };
    },
    hooks: { onDidExecuteTool: { register: () => ({ dispose: () => undefined }) } },
  } as unknown as IAgentToolExecutorService;
  const fs = {
    stat: async () => {
      if (stat === null) throw new Error('ENOENT');
      return stat;
    },
  } as unknown as IHostFileSystem;
  const cache = new AgentFileReadCacheService(fs, executor);
  return {
    cache,
    before: () => before,
    setStat: (next: HostFileStat) => {
      stat = next;
    },
    setMissing: () => {
      stat = null;
    },
  };
}

describe('AgentFileReadCacheService', () => {
  it('accepts a write when the file is unchanged since the read', async () => {
    const { cache } = compose();
    await cache.record('/workspace/a.ts');
    expect(await cache.verify('/workspace/a.ts')).toBeUndefined();
  });

  it('refuses a write when the file changed after the read', async () => {
    const { cache, setStat } = compose();
    await cache.record('/workspace/a.ts');
    setStat({ isFile: true, isDirectory: false, size: 11, mtimeMs: 2 });
    expect(await cache.verify('/workspace/a.ts')).toContain('FILE_CHANGED_SINCE_READ');
  });

  it('refuses a write to an existing file that was never read', async () => {
    const { cache } = compose();
    expect(await cache.verify('/workspace/existing.ts', true)).toContain('FILE_NOT_READ');
    expect(await cache.verify('/workspace/existing.ts', false)).toBeUndefined();
  });

  it('allows a write when the target does not exist', async () => {
    const { cache, setMissing } = compose();
    setMissing();
    expect(await cache.verify('/workspace/new.ts', true)).toBeUndefined();
  });

  it('refuses a write after the read result was evicted from context', async () => {
    const { cache } = compose();
    await cache.record('/workspace/a.ts');
    cache.disarm('/workspace/a.ts');
    expect(await cache.verify('/workspace/a.ts')).toContain('FILE_READ_EVICTED');
  });

  it('re-arms on a fresh read after eviction', async () => {
    const { cache } = compose();
    await cache.record('/workspace/a.ts');
    cache.disarm('/workspace/a.ts');
    await cache.record('/workspace/a.ts');
    expect(await cache.verify('/workspace/a.ts')).toBeUndefined();
  });

  it('vetoes a write through the hook after eviction', async () => {
    const { cache, before } = compose();
    await cache.record('/workspace/a.ts');
    cache.disarm('/workspace/a.ts');

    const pending: (() => Promise<unknown>)[] = [];
    before()?.({
      toolCall: { name: 'Write' },
      execution: { accesses: [{ kind: 'file', operation: 'write', path: '/workspace/a.ts' }] },
      waitUntil: (factory: () => Promise<unknown>) => pending.push(factory),
    });
    const decision = (await pending[0]?.()) as { veto?: { output?: string } } | undefined;
    expect(decision?.veto?.output).toContain('FILE_READ_EVICTED');
  });

  it('vetoes a stale write through the executor hook', async () => {
    const { cache, before, setStat } = compose();
    await cache.record('/workspace/a.ts');
    setStat({ isFile: true, isDirectory: false, size: 12, mtimeMs: 3 });

    const pending: (() => Promise<unknown>)[] = [];
    before()?.({
      toolCall: { name: 'Write' },
      execution: { accesses: [{ kind: 'file', operation: 'write', path: '/workspace/a.ts' }] },
      waitUntil: (factory: () => Promise<unknown>) => pending.push(factory),
    });
    const decision = (await pending[0]?.()) as { veto?: { isError?: boolean } } | undefined;
    expect(decision?.veto?.isError).toBe(true);
  });

  it('vetoes an unread write from the Write tool through the hook', async () => {
    const { cache, before } = compose();

    const pending: (() => Promise<unknown>)[] = [];
    before()?.({
      toolCall: { name: 'Write' },
      execution: { accesses: [{ kind: 'file', operation: 'write', path: '/workspace/a.ts' }] },
      waitUntil: (factory: () => Promise<unknown>) => pending.push(factory),
    });
    const decision = (await pending[0]?.()) as { veto?: { output?: string } } | undefined;
    expect(decision?.veto?.output).toContain('FILE_NOT_READ');
  });

  it('keeps the stale veto for an ApplyPatch write through the hook', async () => {
    const { cache, before, setStat } = compose();
    await cache.record('/workspace/a.ts');
    setStat({ isFile: true, isDirectory: false, size: 13, mtimeMs: 4 });

    const pending: (() => Promise<unknown>)[] = [];
    before()?.({
      toolCall: { name: 'ApplyPatch' },
      execution: { accesses: [{ kind: 'file', operation: 'write', path: '/workspace/a.ts' }] },
      waitUntil: (factory: () => Promise<unknown>) => pending.push(factory),
    });
    const decision = (await pending[0]?.()) as { veto?: { output?: string } } | undefined;
    expect(decision?.veto?.output).toContain('FILE_CHANGED_SINCE_READ');
  });
});
