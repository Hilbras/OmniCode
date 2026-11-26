import { DaemonApiError } from '@hilbras/app-core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { resetOmnicodeClientDeps, setOmnicodeClientDeps } from '../src/client/deps';
import { retryWhileOccupied, sessionTakeoverSupported } from '../src/client/sessionOccupancy';
import { useConfirmDialog } from '../src/composables/useConfirmDialog';
import { noopProductTracker, setProductTracker } from '../src/contracts';
import { sessionsStore } from '../src/stores/sessions';
import { warningsStore } from '../src/stores/warnings';

function busyError(): DaemonApiError {
  return new DaemonApiError({ code: 40901, msg: 'session is busy', requestId: 'req-busy' });
}

async function waitForConfirmDialog(): Promise<void> {
  for (let tick = 0; tick < 100 && useConfirmDialog().current.value === null; tick += 1) {
    await Promise.resolve();
  }
}

describe('session occupancy', () => {
  let takeoverSessionLock: ReturnType<typeof vi.fn>;

  beforeEach(() => {
    takeoverSessionLock = vi.fn();
    setOmnicodeClientDeps({
      api: () =>
        ({
          uiCapabilities: () => ({
            sessionTakeover: false,
            sessionRating: false,
            remoteHosts: false,
          }),
          takeoverSessionLock,
        }) as never,
      t: (key) => key,
    });
    setProductTracker(noopProductTracker);
    sessionsStore().setSessions([]);
    sessionsStore().setActiveSessionId('session-1');
    warningsStore().resetWarnings();
  });

  afterEach(() => {
    useConfirmDialog().settle(false);
    warningsStore().resetWarnings();
    resetOmnicodeClientDeps();
  });

  it('reports that takeover is unsupported', () => {
    expect(sessionTakeoverSupported()).toBe(false);
  });

  it('never claims a takeover changed ownership on this daemon', async () => {
    const busy = busyError();
    const run = vi.fn().mockRejectedValueOnce(busy).mockRejectedValueOnce(busy);
    const pending = retryWhileOccupied('session-1', run);

    await waitForConfirmDialog();
    useConfirmDialog().settle(true);

    await expect(pending).rejects.toBe(busy);
    expect(takeoverSessionLock).not.toHaveBeenCalled();
    expect(warningsStore().warnings).toHaveLength(1);
    const warning = warningsStore().warnings[0];
    expect(warning?.title).toBe('warnings.operationFailedTitle');
    expect(
      warning?.details?.some((detail) => String(detail.value).includes('takeoverSessionLock')),
    ).toBe(true);
  });
});