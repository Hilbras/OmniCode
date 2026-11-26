import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { effectScope, ref, type EffectScope } from 'vue';
import {
  FOLDED_IDLE_PREVIEW_DELAY_MS,
  selectPreviewItems,
  useFoldedIdlePreview,
} from '../src/composables/useFoldedIdlePreview';

// The package test project is a Node environment with no DOM harness, so the
// hover interaction is covered at its extracted composable boundary: timers,
// gating, and dismissal are real Vue state transitions. The SFC only wires
// pointer/focus/Escape events to start/hide and renders the `aria-hidden`,
// pointer-events:none list.

interface GateInput {
  folded: boolean;
  idle: boolean;
  enabled: boolean;
}

const ELIGIBLE: GateInput = { folded: true, idle: true, enabled: true };

function createHarness(initial: GateInput = ELIGIBLE) {
  const gate = {
    folded: ref(initial.folded),
    idle: ref(initial.idle),
    enabled: ref(initial.enabled),
  };
  const scope: EffectScope = effectScope();
  const preview = scope.run(() => useFoldedIdlePreview(gate));
  if (!preview) throw new Error('effect scope did not run');
  return { gate, scope, ...preview };
}

describe('selectPreviewItems', () => {
  it('keeps only the latest four items in chronological order', () => {
    const items = ['one', 'two', 'three', 'four', 'five', 'six'];
    expect(selectPreviewItems(items)).toEqual(['three', 'four', 'five', 'six']);
  });

  it('returns the whole short list and nothing for a non-positive limit', () => {
    expect(selectPreviewItems(['a', 'b'])).toEqual(['a', 'b']);
    expect(selectPreviewItems(['a', 'b'], 0)).toEqual([]);
    expect(selectPreviewItems([], 4)).toEqual([]);
  });
});

describe('useFoldedIdlePreview', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('waits out the hover delay before showing', () => {
    const harness = createHarness();
    try {
      harness.start();
      expect(harness.visible.value).toBe(false);
      vi.advanceTimersByTime(FOLDED_IDLE_PREVIEW_DELAY_MS - 1);
      expect(harness.visible.value).toBe(false);
      vi.advanceTimersByTime(1);
      expect(harness.visible.value).toBe(true);
    } finally {
      harness.scope.stop();
    }
  });

  it('stays closed unless the run is folded, idle, and folding is enabled', () => {
    const closed: GateInput[] = [
      { ...ELIGIBLE, folded: false },
      { ...ELIGIBLE, idle: false },
      { ...ELIGIBLE, enabled: false },
    ];
    for (const gate of closed) {
      const harness = createHarness(gate);
      try {
        harness.start();
        vi.advanceTimersByTime(FOLDED_IDLE_PREVIEW_DELAY_MS);
        expect(harness.visible.value, JSON.stringify(gate)).toBe(false);
      } finally {
        harness.scope.stop();
      }
    }
  });

  it('hides on pointer leave or an explicit dismiss', () => {
    const harness = createHarness();
    try {
      harness.start();
      vi.advanceTimersByTime(FOLDED_IDLE_PREVIEW_DELAY_MS);
      expect(harness.visible.value).toBe(true);
      harness.hide();
      expect(harness.visible.value).toBe(false);
    } finally {
      harness.scope.stop();
    }
  });

  it('cancels a pending delay when dismissed before it opens', () => {
    const harness = createHarness();
    try {
      harness.start();
      harness.hide();
      vi.advanceTimersByTime(FOLDED_IDLE_PREVIEW_DELAY_MS);
      expect(harness.visible.value).toBe(false);
    } finally {
      harness.scope.stop();
    }
  });

  it('hides immediately when the row opens or the run restarts mid-hover', () => {
    const harness = createHarness();
    try {
      harness.start();
      vi.advanceTimersByTime(FOLDED_IDLE_PREVIEW_DELAY_MS);
      expect(harness.visible.value).toBe(true);
      harness.gate.folded.value = false;
      expect(harness.visible.value).toBe(false);

      harness.gate.folded.value = true;
      harness.start();
      vi.advanceTimersByTime(FOLDED_IDLE_PREVIEW_DELAY_MS);
      expect(harness.visible.value).toBe(true);
      harness.gate.idle.value = false;
      expect(harness.visible.value).toBe(false);
    } finally {
      harness.scope.stop();
    }
  });

  it('does not start when ineligible even if the gate opens inside the delay', () => {
    const harness = createHarness({ ...ELIGIBLE, idle: false });
    try {
      harness.start();
      harness.gate.idle.value = true;
      vi.advanceTimersByTime(FOLDED_IDLE_PREVIEW_DELAY_MS);
      expect(harness.visible.value).toBe(false);
    } finally {
      harness.scope.stop();
    }
  });

  it('clears a pending timer when its scope is disposed', () => {
    const harness = createHarness();
    harness.start();
    harness.scope.stop();
    vi.advanceTimersByTime(FOLDED_IDLE_PREVIEW_DELAY_MS);
    expect(harness.visible.value).toBe(false);
  });
});
