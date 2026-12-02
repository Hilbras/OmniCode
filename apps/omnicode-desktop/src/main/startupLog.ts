import { app } from 'electron';

const startedAt = performance.now();

export function startupMark(stage: string, detail?: string): void {
  const elapsed = Math.round(performance.now() - startedAt);
  const suffix = detail === undefined || detail === '' ? '' : ` ${detail}`;
  process.stdout?.write?.(`[startup] ${stage} ${elapsed}ms${suffix}\n`);
}

export function startupMemory(stage: string): void {
  try {
    const rows = app.getAppMetrics().map((metric) => {
      const label = metric.name === undefined ? metric.type : `${metric.type}:${metric.name}`;
      return `${label}=${Math.round(metric.memory.workingSetSize / 1024)}MB`;
    });
    process.stdout?.write?.(`[startup] memory ${stage} ${rows.join(' ')}\n`);
  } catch {
    process.stdout?.write?.(`[startup] memory ${stage} unavailable\n`);
  }
}
