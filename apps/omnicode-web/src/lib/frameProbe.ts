export interface FrameStats {
  label: string;
  frames: number;
  p50: number;
  p95: number;
  max: number;
  longTasks: number;
  longTaskMs: number;
}

interface ActiveProbe {
  label: string;
  deltas: number[];
  longTasks: number;
  longTaskMs: number;
  raf: number;
  observer: PerformanceObserver | null;
  last: number;
}

let active: ActiveProbe | null = null;

function percentile(values: number[], ratio: number): number {
  if (values.length === 0) return 0;
  const sorted = [...values].sort((a, b) => a - b);
  const index = Math.min(sorted.length - 1, Math.max(0, Math.round((sorted.length - 1) * ratio)));
  return sorted[index] ?? 0;
}

export function startFrameProbe(label: string): void {
  if (active !== null) stopFrameProbe();
  const probe: ActiveProbe = {
    label,
    deltas: [],
    longTasks: 0,
    longTaskMs: 0,
    raf: 0,
    observer: null,
    last: performance.now(),
  };
  active = probe;
  const tick = (now: number): void => {
    if (active !== probe) return;
    probe.deltas.push(Math.max(0, now - probe.last));
    probe.last = now;
    probe.raf = requestAnimationFrame(tick);
  };
  probe.raf = requestAnimationFrame(tick);
  if (typeof PerformanceObserver === 'function') {
    try {
      probe.observer = new PerformanceObserver((list) => {
        for (const entry of list.getEntries()) {
          probe.longTasks += 1;
          probe.longTaskMs += entry.duration;
        }
      });
      probe.observer.observe({ entryTypes: ['longtask'] });
    } catch {
      probe.observer = null;
    }
  }
}

export function stopFrameProbe(): FrameStats | null {
  const probe = active;
  if (probe === null) return null;
  active = null;
  cancelAnimationFrame(probe.raf);
  probe.observer?.disconnect();
  return {
    label: probe.label,
    frames: probe.deltas.length,
    p50: percentile(probe.deltas, 0.5),
    p95: percentile(probe.deltas, 0.95),
    max: probe.deltas.reduce((value, current) => Math.max(value, current), 0),
    longTasks: probe.longTasks,
    longTaskMs: probe.longTaskMs,
  };
}

export function installFrameProbe(): void {
  (window as { __omniFrameStats?: { start: typeof startFrameProbe; stop: typeof stopFrameProbe } })
    .__omniFrameStats = { start: startFrameProbe, stop: stopFrameProbe };
}
