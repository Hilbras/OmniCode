import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { resetOmnicodeClientDeps, setOmnicodeClientDeps } from '../src/client/deps';
import { enableSessionRating, sessionRatingStore } from '../src/stores/sessionRating';

describe('session rating capability', () => {
  let evaluateSessionRating: ReturnType<typeof vi.fn>;
  let reportSessionRating: ReturnType<typeof vi.fn>;

  beforeEach(() => {
    evaluateSessionRating = vi.fn().mockResolvedValue(null);
    reportSessionRating = vi.fn().mockResolvedValue(undefined);
    setOmnicodeClientDeps({
      api: () =>
        ({
          uiCapabilities: () => ({
            sessionTakeover: false,
            sessionRating: false,
            remoteHosts: false,
          }),
          evaluateSessionRating,
          reportSessionRating,
        }) as never,
      t: (key) => key,
    });
  });

  afterEach(() => {
    sessionRatingStore().$reset();
    resetOmnicodeClientDeps();
    vi.useRealTimers();
  });

  it('stays disabled and never evaluates or records on a daemon without ratings', () => {
    const binding = enableSessionRating();

    expect(sessionRatingStore().enabled).toBe(false);
    expect(binding.view('session-1')).toEqual({ phase: 'closed' });

    vi.useFakeTimers();
    sessionRatingStore().observeTurn('session-1', 'turn-1', false);
    sessionRatingStore().noteMainTurnEnded('session-1', 'turn-1', () => true);
    vi.advanceTimersByTime(60_000);

    expect(evaluateSessionRating).not.toHaveBeenCalled();
    expect(reportSessionRating).not.toHaveBeenCalled();
  });
});