import { describe, expect, it } from 'vitest';

import {
  UNCOVERED_ROLLOUT_DELAY_SECONDS,
  isUpdateRolloutEligible,
  rolloutBucket,
  rolloutDelayForBucket,
} from '../src/main/update/updateRollout';

const ROLLOUT = [
  { percent: 30, delaySeconds: 0 },
  { percent: 30, delaySeconds: 43_200 },
  { percent: 40, delaySeconds: 86_400 },
] as const;

describe('rolloutBucket', () => {
  it('is stable per device and version', () => {
    expect(rolloutBucket('device-a', '1.0.0')).toBe(65);
    expect(rolloutBucket('device-b', '1.0.0')).toBe(76);
    expect(rolloutBucket('fixed-device', '2.0.0')).toBe(26);
    expect(rolloutBucket('device-a', '1.0.1')).toBe(79);
  });
});

describe('rolloutDelayForBucket', () => {
  it('maps buckets to the first matching batch delay', () => {
    expect(rolloutDelayForBucket(ROLLOUT, 0)).toBe(0);
    expect(rolloutDelayForBucket(ROLLOUT, 29)).toBe(0);
    expect(rolloutDelayForBucket(ROLLOUT, 30)).toBe(43_200);
    expect(rolloutDelayForBucket(ROLLOUT, 59)).toBe(43_200);
    expect(rolloutDelayForBucket(ROLLOUT, 60)).toBe(86_400);
    expect(rolloutDelayForBucket(ROLLOUT, 99)).toBe(86_400);
  });

  it('delays uncovered buckets by a day', () => {
    expect(rolloutDelayForBucket([{ percent: 30, delaySeconds: 0 }], 99)).toBe(
      UNCOVERED_ROLLOUT_DELAY_SECONDS,
    );
    expect(rolloutDelayForBucket([{ percent: 100, delaySeconds: 999_999 }], 50)).toBe(999_999);
    expect(rolloutDelayForBucket([], 99)).toBe(0);
  });
});

describe('isUpdateRolloutEligible', () => {
  const publishedAt = '2026-06-12T00:00:00.000Z';
  const publishedAtMs = Date.parse(publishedAt);

  it('waits for the bucket delay after publication', () => {
    const info = {
      version: '2.0.0',
      publishedAt,
      rollout: [{ percent: 100, delaySeconds: 86_400 }],
    };
    expect(isUpdateRolloutEligible(info, 'fixed-device', new Date(publishedAtMs + 86_399_000))).toBe(
      false,
    );
    expect(isUpdateRolloutEligible(info, 'fixed-device', new Date(publishedAtMs + 86_400_000))).toBe(
      true,
    );
  });

  it('fails open for missing or malformed metadata', () => {
    const now = new Date(publishedAtMs);
    expect(isUpdateRolloutEligible({ version: '2.0.0' }, 'device-a', now)).toBe(true);
    expect(
      isUpdateRolloutEligible({ version: '2.0.0', publishedAt, rollout: null }, 'device-a', now),
    ).toBe(true);
    expect(
      isUpdateRolloutEligible(
        { version: '2.0.0', publishedAt, rollout: [{ percent: 101, delaySeconds: 0 }] },
        'device-a',
        now,
      ),
    ).toBe(true);
    expect(
      isUpdateRolloutEligible(
        { version: '2.0.0', publishedAt: 'invalid', rollout: [] },
        'device-a',
        now,
      ),
    ).toBe(true);
  });
});
