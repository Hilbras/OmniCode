import { describe, expect, it } from 'vitest';

import {
  isCanaryVersion,
  isPreviewVersion,
  releaseChannel,
  updateChannelFromVersion,
} from '../src/main/update/releaseChannel';

describe('releaseChannel', () => {
  it('classifies stable, canary, and preview versions', () => {
    expect(releaseChannel('1.4.0')).toBe('stable');
    expect(releaseChannel('1.4.0-canary.20261119064226-f90ccb1')).toBe('canary');
    expect(releaseChannel('1.4.0-preview.3')).toBe('preview');
    expect(isCanaryVersion('1.4.0-canary.1')).toBe(true);
    expect(isPreviewVersion('1.4.0-canary.1')).toBe(false);
  });

  it('maps versions to updater channel files', () => {
    expect(updateChannelFromVersion('1.4.0')).toBe('latest');
    expect(updateChannelFromVersion('1.4.0-canary.20261119064226-f90ccb1')).toBe('canary');
    expect(updateChannelFromVersion('1.4.0-preview.3')).toBeNull();
  });
});
