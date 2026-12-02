import { describe, expect, it } from 'vitest';

import { defaultBounds, parseWindowState, restoreBounds } from '../src/main/windowState';

const WORK_AREA = { x: 0, y: 0, width: 1920, height: 1080 };

describe('parseWindowState', () => {
  it('accepts stored bounds and the maximized flag', () => {
    expect(
      parseWindowState({ bounds: { x: 10, y: 20, width: 1000, height: 700 }, maximized: true }),
    ).toEqual({ bounds: { x: 10, y: 20, width: 1000, height: 700 }, maximized: true });
  });

  it('drops malformed bounds but keeps the flag', () => {
    expect(parseWindowState({ bounds: { width: -1, height: 4 }, maximized: true })).toEqual({
      maximized: true,
    });
    expect(parseWindowState('nope')).toEqual({ maximized: false });
    expect(parseWindowState(null)).toEqual({ maximized: false });
  });
});

describe('restoreBounds', () => {
  it('centers a default window inside the work area', () => {
    const bounds = defaultBounds(WORK_AREA);
    expect(bounds.width).toBeLessThanOrEqual(WORK_AREA.width);
    expect(bounds.height).toBeLessThanOrEqual(WORK_AREA.height);
    expect(bounds.x).toBeGreaterThanOrEqual(0);
    expect(bounds.y).toBeGreaterThanOrEqual(0);
  });

  it('keeps an on-screen stored window and clamps it to the work area', () => {
    expect(restoreBounds({ x: 100, y: 100, width: 900, height: 600 }, WORK_AREA)).toEqual({
      x: 100,
      y: 100,
      width: 900,
      height: 600,
    });
    const clamped = restoreBounds({ x: 100, y: 100, width: 4000, height: 4000 }, WORK_AREA);
    expect(clamped.width).toBe(WORK_AREA.width);
    expect(clamped.height).toBe(WORK_AREA.height);
  });

  it('recenters a window that no longer intersects the display', () => {
    const offscreen = restoreBounds({ x: 5000, y: 5000, width: 900, height: 600 }, WORK_AREA);
    expect(offscreen).toEqual(defaultBounds(WORK_AREA));
  });
});
