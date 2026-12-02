import { describe, expect, it } from 'vitest';

import { formatBytes, formatDuration } from '../src/lib/format';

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
