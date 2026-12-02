import { open } from 'node:fs/promises';
import { setTimeout as delay } from 'node:timers/promises';

export interface DownloadProgressLike {
  total: number;
  delta: number;
  transferred: number;
  percent: number;
  bytesPerSecond: number;
}

export interface DownloadCancellationTokenLike {
  onCancel(listener: () => void): void;
}

export interface DownloadOptionsLike {
  headers?: Record<string, string> | undefined;
  cancellationToken?: DownloadCancellationTokenLike | undefined;
  onProgress?: ((progress: DownloadProgressLike) => void) | undefined;
}

export interface HttpExecutorLike {
  download(url: string, destination: string, options: DownloadOptionsLike): Promise<string>;
}

export interface RangeResponse {
  readonly status: number;
  header(name: string): string | null;
  readonly body: AsyncIterable<Uint8Array>;
  close(): void;
}

export interface RangeTransport {
  open(
    url: string,
    start: number,
    endInclusive: number,
    headers: Record<string, string>,
    signal: AbortSignal,
    slot: number,
  ): Promise<RangeResponse>;
}

export interface ParallelDownloadConfig {
  connections?: number;
  chunkBytes?: number;
  retries?: number;
  minBytes?: number;
  progressIntervalMs?: number;
  retryDelayMs?: number;
  now?: () => number;
  sleep?: (ms: number) => Promise<void>;
  log?: (message: string) => void;
}

export class RangeNotSupportedError extends Error {
  constructor() {
    super('server does not honour byte ranges');
    this.name = 'RangeNotSupportedError';
  }
}

export interface ContentRange {
  start: number;
  end: number;
  total: number;
}

const DEFAULT_CONNECTIONS = 8;
const DEFAULT_CHUNK_BYTES = 2 * 1024 * 1024;
const DEFAULT_RETRIES = 3;
const DEFAULT_MIN_BYTES = 8 * 1024 * 1024;
const DEFAULT_PROGRESS_INTERVAL_MS = 250;
const DEFAULT_RETRY_DELAY_MS = 250;

export function parseContentRange(value: string | null): ContentRange | null {
  if (value === null) return null;
  const match = /^bytes (\d+)-(\d+)\/(\d+)$/.exec(value.trim());
  if (match === null) return null;
  const start = Number(match[1]);
  const end = Number(match[2]);
  const total = Number(match[3]);
  if (!Number.isSafeInteger(start) || !Number.isSafeInteger(end) || !Number.isSafeInteger(total)) {
    return null;
  }
  if (start < 0 || end < start || total <= end) return null;
  return { start, end, total };
}

function abortError(): Error {
  const error = new Error('download cancelled');
  error.name = 'CancellationError';
  return error;
}

class ProgressReporter {
  private transferred = 0;
  private lastBytes = 0;
  private lastAt: number;
  private lastEmitAt: number;

  constructor(
    private readonly total: number,
    private readonly emit: (progress: DownloadProgressLike) => void,
    private readonly intervalMs: number,
    private readonly now: () => number,
  ) {
    this.lastAt = now();
    this.lastEmitAt = this.lastAt;
  }

  add(delta: number): void {
    this.transferred += delta;
    if (this.now() - this.lastEmitAt < this.intervalMs) return;
    this.flush();
  }

  flush(): void {
    const at = this.now();
    const elapsedSeconds = Math.max((at - this.lastAt) / 1000, 0.001);
    const delta = this.transferred - this.lastBytes;
    this.lastAt = at;
    this.lastEmitAt = at;
    this.lastBytes = this.transferred;
    this.emit({
      total: this.total,
      delta,
      transferred: this.transferred,
      percent: this.total === 0 ? 100 : Math.min(100, (this.transferred / this.total) * 100),
      bytesPerSecond: Math.max(0, Math.round(delta / elapsedSeconds)),
    });
  }
}

function buildWorkers(total: number, connections: number): Array<{ start: number; end: number }> {
  const count = Math.max(1, Math.min(connections, total));
  const size = Math.ceil(total / count);
  const workers: Array<{ start: number; end: number }> = [];
  for (let index = 0; index < count; index += 1) {
    const start = index * size;
    if (start >= total) break;
    workers.push({ start, end: Math.min(total - 1, start + size - 1) });
  }
  return workers;
}

async function drain(response: RangeResponse): Promise<void> {
  try {
    for await (const chunk of response.body) {
      void chunk;
    }
  } finally {
    response.close();
  }
}

export function createParallelDownloader(
  base: HttpExecutorLike,
  transport: RangeTransport,
  config: ParallelDownloadConfig = {},
): HttpExecutorLike {
  const connections = config.connections ?? DEFAULT_CONNECTIONS;
  const chunkBytes = config.chunkBytes ?? DEFAULT_CHUNK_BYTES;
  const retries = config.retries ?? DEFAULT_RETRIES;
  const minBytes = config.minBytes ?? DEFAULT_MIN_BYTES;
  const progressIntervalMs = config.progressIntervalMs ?? DEFAULT_PROGRESS_INTERVAL_MS;
  const retryDelayMs = config.retryDelayMs ?? DEFAULT_RETRY_DELAY_MS;
  const now = config.now ?? (() => Number(process.hrtime.bigint() / 1_000_000n));
  const sleep = config.sleep ?? ((ms: number) => delay(ms));
  const log = config.log ?? (() => {});

  const download: HttpExecutorLike['download'] = async (url, destination, options) => {
      const headers = options.headers ?? {};
      const controller = new AbortController();
      options.cancellationToken?.onCancel(() => {
        controller.abort();
      });

      let probe: RangeResponse;
      try {
        probe = await transport.open(url, 0, 0, headers, controller.signal, 0);
      } catch (error) {
        log(`range probe failed, falling back to single stream: ${String(error)}`);
        return base.download(url, destination, options);
      }

      if (probe.status !== 206) {
        probe.close();
        log(`server ignored range probe (status ${probe.status}), using single stream`);
        return base.download(url, destination, options);
      }

      const probeRange = parseContentRange(probe.header('content-range'));
      try {
        await drain(probe);
      } catch (error) {
        log(`range probe body failed, using single stream: ${String(error)}`);
        return base.download(url, destination, options);
      }
      if (probeRange === null) {
        log('range probe returned no usable content-range, using single stream');
        return base.download(url, destination, options);
      }

      const total = probeRange.total;
      if (total < minBytes) {
        log(`update is ${total} bytes, below parallel threshold, using single stream`);
        return base.download(url, destination, options);
      }

      const reporter =
        options.onProgress === undefined
          ? null
          : new ProgressReporter(total, options.onProgress, progressIntervalMs, now);

      const handle = await open(destination, 'w');
      try {
        await handle.truncate(total);
        const workers = buildWorkers(total, connections);

        const writeChunk = async (start: number, end: number, slot: number): Promise<void> => {
          let attempt = 0;
          for (;;) {
            let written = 0;
            let response: RangeResponse | null = null;
            try {
              response = await transport.open(url, start, end, headers, controller.signal, slot);
              if (response.status === 200) throw new RangeNotSupportedError();
              if (response.status !== 206) {
                throw new Error(`range ${start}-${end} answered with status ${response.status}`);
              }
              const range = parseContentRange(response.header('content-range'));
              if (range === null || range.start !== start || range.end !== end) {
                throw new Error(`range ${start}-${end} answered with content-range ${String(response.header('content-range'))}`);
              }
              let position = start;
              for await (const chunk of response.body) {
                if (controller.signal.aborted) throw abortError();
                if (chunk.byteLength === 0) continue;
                const room = end + 1 - position;
                if (chunk.byteLength > room) throw new Error(`range ${start}-${end} overflowed`);
                await handle.write(chunk, 0, chunk.byteLength, position);
                position += chunk.byteLength;
                written += chunk.byteLength;
                reporter?.add(chunk.byteLength);
              }
              if (position !== end + 1) {
                throw new Error(`range ${start}-${end} ended at ${position}`);
              }
              response.close();
              return;
            } catch (error) {
              response?.close();
              reporter?.add(-written);
              if (controller.signal.aborted) throw abortError();
              if (error instanceof RangeNotSupportedError) throw error;
              const failure = error instanceof Error ? error : new Error(String(error));
              attempt += 1;
              if (attempt > retries) throw failure;
              log(`range ${start}-${end} failed (${failure.message}), retry ${attempt}/${retries}`);
              await sleep(retryDelayMs * attempt);
            }
          }
        };

        const runWorker = async (worker: { start: number; end: number }, slot: number): Promise<void> => {
          let start = worker.start;
          while (start <= worker.end) {
            if (controller.signal.aborted) throw abortError();
            const end = Math.min(start + chunkBytes - 1, worker.end);
            await writeChunk(start, end, slot);
            start = end + 1;
          }
        };

        await Promise.all(workers.map((worker, slot) => runWorker(worker, slot)));
        reporter?.flush();
        await handle.close();
        return destination;
      } catch (error) {
        await handle.close().catch(() => {});
        if (error instanceof RangeNotSupportedError) {
          log('server stopped honouring ranges mid-download, using single stream');
          return base.download(url, destination, options);
        }
        throw error;
      }
  };

  return new Proxy(base, {
    get(target, property, receiver) {
      if (property === 'download') return download;
      const value: unknown = Reflect.get(target, property, receiver);
      return typeof value === 'function' ? value.bind(target) : value;
    },
  }) as HttpExecutorLike;
}
