/** Per-request usage and timing shapes the request-debug rows render. The
    conversation reducer that used to own these types is not part of the
    transcript-projector architecture, so the two shapes live with their only
    consumer. */
export interface RequestUsage {
  readonly input_other: number;
  readonly output: number;
  readonly input_cache_read: number;
  readonly input_cache_creation: number;
}

export interface RequestDebugTiming {
  readonly stream_ms?: number;
}

export interface RequestDebug {
  readonly finish_reason?: string;
  readonly usage?: RequestUsage;
  readonly timing?: RequestDebugTiming;
}

const MIN_STREAM_MS_FOR_TPS = 50;

export function requestInputTotal(usage: RequestUsage): number {
  return usage.input_other + usage.input_cache_read + usage.input_cache_creation;
}

export function requestCacheHitRate(usage: RequestUsage): number | undefined {
  const total = requestInputTotal(usage);
  return total <= 0 ? undefined : Math.round((usage.input_cache_read / total) * 100);
}

export function requestTps(debug: RequestDebug): number | undefined {
  const streamMs = debug.timing?.stream_ms;
  const output = debug.usage?.output;
  if (streamMs === undefined || streamMs < MIN_STREAM_MS_FOR_TPS || output === undefined || output <= 0) return undefined;
  return output / (streamMs / 1000);
}

export function formatStepMs(ms: number): string {
  if (ms < 1000) return `${Math.round(ms)}ms`;
  return `${(ms / 1000).toFixed(1)}s`;
}