import { describe, expect, it } from 'vitest';

import { formatBytes, formatDuration } from '../src/lib/format';
import { formatDuration as formatElapsed } from '../src/vendor/app-core/src/lib/formatDuration';

describe('formatBytes', () => {
  it('formats byte-scale values', () => {
    expect(formatBytes(0)).toBe('0 B');
    expect(formatBytes(-1)).toBe('0 B');
    expect(formatBytes(512)).toBe('512 B');
    expect(formatBytes(1536)).toBe('1.5 KB');
  });

  it('formats megabyte and gigabyte values', () => {
    expect(formatBytes(3_400_000)).toBe('3.2 MB');
    expect(formatBytes(115_111_996)).toBe('109.8 MB');
    expect(formatBytes(2 * 1024 ** 3)).toBe('2.00 GB');
  });
});

describe('formatDuration', () => {
  it('formats seconds and minutes', () => {
    expect(formatDuration(0)).toBe('');
    expect(formatDuration(-5)).toBe('');
    expect(formatDuration(0.2)).toBe('1s');
    expect(formatDuration(45)).toBe('45s');
    expect(formatDuration(60)).toBe('1m');
    expect(formatDuration(90)).toBe('1m 30s');
    expect(formatDuration(3600)).toBe('60m');
  });
});

describe('formatElapsed (thinking timer)', () => {
  it('separates hour, minute and second parts with spaces', () => {
    expect(formatElapsed(45_000)).toBe('45s');
    expect(formatElapsed(90_000)).toBe('1m 30s');
    expect(formatElapsed(3_600_000)).toBe('1h');
    expect(formatElapsed(3_660_000)).toBe('1h 1m');
    expect(formatElapsed(3_661_000)).toBe('1h 1m 1s');
    expect(formatElapsed(3_605_000)).toBe('1h 5s');
  });
});
