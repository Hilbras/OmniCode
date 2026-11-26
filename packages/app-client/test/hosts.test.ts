import { isUnsupportedCapabilityError } from '@hilbras/app-core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { resetOmnicodeClientDeps, setOmnicodeClientDeps } from '../src/client/deps';
import { hostsStore } from '../src/stores/hosts';

async function rejection(run: () => Promise<unknown>): Promise<unknown> {
  return run().then(
    () => null,
    (error: unknown) => error,
  );
}

describe('remote hosts capability', () => {
  let api: {
    readonly listHosts: ReturnType<typeof vi.fn>;
    readonly listHostSshConfig: ReturnType<typeof vi.fn>;
    readonly putHost: ReturnType<typeof vi.fn>;
    readonly deleteHost: ReturnType<typeof vi.fn>;
    readonly connectHost: ReturnType<typeof vi.fn>;
    readonly testHost: ReturnType<typeof vi.fn>;
    readonly copyProvidersToHost: ReturnType<typeof vi.fn>;
  };

  beforeEach(() => {
    api = {
      listHosts: vi.fn().mockResolvedValue([]),
      listHostSshConfig: vi.fn().mockResolvedValue({ configPath: '', exists: false, hosts: [] }),
      putHost: vi.fn(),
      deleteHost: vi.fn(),
      connectHost: vi.fn(),
      testHost: vi.fn(),
      copyProvidersToHost: vi.fn(),
    };
    setOmnicodeClientDeps({
      api: () =>
        ({
          ...api,
          uiCapabilities: () => ({
            sessionTakeover: false,
            sessionRating: false,
            remoteHosts: false,
          }),
        }) as never,
      t: (key) => key,
    });
    hostsStore().applySnapshot([]);
  });

  afterEach(() => {
    resetOmnicodeClientDeps();
  });

  it('loads the empty local registry and advertises that hosts are unsupported', async () => {
    const list = await hostsStore().load();

    expect(list).toEqual([]);
    expect(hostsStore().supported).toBe(false);
    expect(hostsStore().hosts).toEqual([]);
  });

  it('rejects host mutations and connection work instead of faking success', async () => {
    const store = hostsStore();
    const operations: ReadonlyArray<readonly [string, () => Promise<unknown>]> = [
      ['putHost', () => store.save('host-1', { host: 'host-1' })],
      ['deleteHost', () => store.remove('host-1')],
      ['connectHost', () => store.connect('host-1')],
      ['testHost', () => store.test({ host: 'host-1' })],
      ['copyProvidersToHost', () => store.copyProviders('host-1')],
    ];

    for (const [operation, run] of operations) {
      const error = await rejection(run);
      expect(isUnsupportedCapabilityError(error)).toBe(true);
      expect(error).toMatchObject({ capability: 'remoteHosts', operation });
    }
    expect(api.putHost).not.toHaveBeenCalled();
    expect(api.deleteHost).not.toHaveBeenCalled();
    expect(api.connectHost).not.toHaveBeenCalled();
    expect(api.testHost).not.toHaveBeenCalled();
    expect(api.copyProvidersToHost).not.toHaveBeenCalled();
  });
});