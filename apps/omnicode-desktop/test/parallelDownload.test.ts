import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, describe, expect, it, vi } from 'vitest';

import {
  createParallelDownloader,
  parseContentRange,
  type HttpExecutorLike,
  type RangeResponse,
  type RangeTransport,
} from '../src/main/update/parallelDownload';

interface Call {
  start: number;
  end: number;
}

interface FakeTransport extends RangeTransport {
  readonly calls: Call[];
  maxActive: number;
}

function payload(size: number): Uint8Array {
  const bytes = new Uint8Array(size);
  for (let index = 0; index < size; index += 1) bytes[index] = (index * 31 + 7) % 251;
  return bytes;
}

function response(status: number, headers: Record<string, string>, body: Uint8Array): RangeResponse {
  return {
    status,
    header: (name) => headers[name.toLowerCase()] ?? null,
    body: {
      async *[Symbol.asyncIterator](): AsyncGenerator<Uint8Array> {
        const step = 16 * 1024;
        for (let offset = 0; offset < body.byteLength; offset += step) {
          yield body.subarray(offset, Math.min(body.byteLength, offset + step));
        }
      },
    },
    close: () => {},
  };
}

function fakeTransport(
  data: Uint8Array,
  options: {
    ignoreRanges?: boolean;
    failOnce?: Set<number>;
    onOpen?: (call: Call, signal: AbortSignal) => void;
  } = {},
): FakeTransport {
  const calls: Call[] = [];
  const failed = new Set<number>();
  const transport: FakeTransport = {
    calls,
    maxActive: 0,
    async open(_url, start, endInclusive, _headers, signal) {
      const call = { start, end: endInclusive };
      calls.push(call);
      options.onOpen?.(call, signal);
      if (options.ignoreRanges === true) {
        return response(200, { 'content-length': String(data.byteLength) }, data);
      }
      if (options.failOnce?.has(start) === true && !failed.has(start)) {
        failed.add(start);
        throw new Error('synthetic range failure');
      }
      const slice = data.subarray(start, endInclusive + 1);
      return response(
        206,
        {
          'content-length': String(slice.byteLength),
          'content-range': `bytes ${start}-${endInclusive}/${data.byteLength}`,
        },
        slice,
      );
    },
  };
  return transport;
}

const dirs: string[] = [];

async function tempFile(): Promise<string> {
  const dir = await mkdtemp(join(tmpdir(), 'omnicode-parallel-download-'));
  dirs.push(dir);
  return join(dir, 'update.deb');
}

afterEach(async () => {
  await Promise.all(dirs.splice(0).map((dir) => rm(dir, { recursive: true, force: true })));
});

describe('parseContentRange', () => {
  it('parses a well-formed range', () => {
    expect(parseContentRange('bytes 0-1/4096')).toEqual({ start: 0, end: 1, total: 4096 });
  });

  it('rejects wildcard and malformed totals', () => {
    expect(parseContentRange('bytes 0-1/*')).toBeNull();
    expect(parseContentRange('bytes 4-2/4096')).toBeNull();
    expect(parseContentRange('bytes 0-4096/4096')).toBeNull();
    expect(parseContentRange(null)).toBeNull();
  });
});

describe('createParallelDownloader', () => {
  it('delegates non-download executor methods to the base executor', async () => {
    const request = vi.fn(async (): Promise<string> => 'ok');
    const downloadToBuffer = vi.fn(async (): Promise<Buffer> => Buffer.from('x'));
    const base = {
      download: vi.fn(async (): Promise<string> => 'base'),
      request,
      downloadToBuffer,
    } as unknown as HttpExecutorLike;
    const downloader = createParallelDownloader(base, fakeTransport(payload(1024)));
    const executor = downloader as unknown as {
      request: () => Promise<string>;
      downloadToBuffer: () => Promise<Buffer>;
    };

    await expect(executor.request()).resolves.toBe('ok');
    await expect(executor.downloadToBuffer()).resolves.toEqual(Buffer.from('x'));
  });

  it('downloads every byte across concurrent ranges', async () => {
    const data = payload(1024 * 1024);
    const transport = fakeTransport(data);
    const base = { download: vi.fn(async (): Promise<string> => 'base') };
    const downloader = createParallelDownloader(base, transport, {
      connections: 4,
      chunkBytes: 128 * 1024,
      minBytes: 0,
    });
    const destination = await tempFile();

    const progress: number[] = [];
    await downloader.download('https://example.test/update.deb', destination, {
      onProgress: (info) => progress.push(info.transferred),
    });

    const written = await readFile(destination);
    expect(written.equals(Buffer.from(data))).toBe(true);
    expect(base.download).not.toHaveBeenCalled();
    expect(transport.calls.length).toBeGreaterThan(1);
    expect(progress.length).toBeGreaterThan(0);
    expect(progress.at(-1)).toBe(data.byteLength);
  });

  it('falls back to the single-stream executor when the server ignores ranges', async () => {
    const data = payload(64 * 1024);
    const transport = fakeTransport(data, { ignoreRanges: true });
    const base: HttpExecutorLike = {
      download: vi.fn(async (_url, destination) => {
        await writeFile(destination, data);
        return destination;
      }),
    };
    const downloader = createParallelDownloader(base, transport, { minBytes: 0 });
    const destination = await tempFile();

    await expect(downloader.download('https://example.test/update.deb', destination, {})).resolves.toBe(
      destination,
    );
    expect(base.download).toHaveBeenCalledTimes(1);
    expect((await readFile(destination)).equals(Buffer.from(data))).toBe(true);
  });

  it('falls back when the update is smaller than the parallel threshold', async () => {
    const data = payload(32 * 1024);
    const transport = fakeTransport(data);
    const base = { download: vi.fn(async (): Promise<string> => 'base') };
    const downloader = createParallelDownloader(base, transport, { minBytes: 8 * 1024 * 1024 });
    const destination = await tempFile();

    await downloader.download('https://example.test/update.deb', destination, {});
    expect(base.download).toHaveBeenCalledTimes(1);
  });

  it('retries a failed range instead of restarting the whole file', async () => {
    const data = payload(256 * 1024);
    const transport = fakeTransport(data, { failOnce: new Set([64 * 1024]) });
    const base = { download: vi.fn(async (): Promise<string> => 'base') };
    const downloader = createParallelDownloader(base, transport, {
      connections: 2,
      chunkBytes: 64 * 1024,
      minBytes: 0,
      retries: 2,
      retryDelayMs: 0,
    });
    const destination = await tempFile();

    await downloader.download('https://example.test/update.deb', destination, {});
    expect((await readFile(destination)).equals(Buffer.from(data))).toBe(true);
    expect(base.download).not.toHaveBeenCalled();
  });

  it('rejects when a range answers with a mismatched content-range', async () => {
    const data = payload(128 * 1024);
    const transport: RangeTransport = {
      async open(_url, start, endInclusive) {
        return response(
          206,
          {
            'content-range': `bytes ${start}-${endInclusive}/${data.byteLength}`,
          },
          data.subarray(start, endInclusive + 1),
        );
      },
    };
    const miscoded: RangeTransport = {
      async open(url, start, endInclusive, headers, signal, slot) {
        const original = await transport.open(url, start, endInclusive, headers, signal, slot);
        if (start === 0) return original;
        return { ...original, header: () => `bytes ${start + 1}-${endInclusive}/${data.byteLength}` };
      },
    };
    const downloader = createParallelDownloader({ download: vi.fn() }, miscoded, {
      connections: 2,
      chunkBytes: 32 * 1024,
      minBytes: 0,
      retries: 1,
      retryDelayMs: 0,
    });
    const destination = await tempFile();

    await expect(downloader.download('https://example.test/update.deb', destination, {})).rejects.toThrow(
      /content-range/,
    );
  });

  it('stops outstanding ranges when the download is cancelled', async () => {
    const data = payload(128 * 1024);
    const opened: { resolve: (() => void) | null } = { resolve: null };
    const openedOnce = new Promise<void>((resolve) => {
      opened.resolve = resolve;
    });
    const transport: RangeTransport = {
      async open(_url, start, endInclusive, _headers, signal): Promise<RangeResponse> {
        if (start === 0 && endInclusive === 0) {
          return response(206, { 'content-range': `bytes 0-0/${data.byteLength}` }, data.subarray(0, 1));
        }
        const blocked = new Promise<void>((_resolve, reject) => {
          const fail = (): void => {
            reject(new Error('download cancelled'));
          };
          signal.addEventListener('abort', fail, { once: true });
          if (signal.aborted) fail();
        });
        opened.resolve?.();
        opened.resolve = null;
        return {
          status: 206,
          header: () => `bytes ${start}-${endInclusive}/${data.byteLength}`,
          body: {
            async *[Symbol.asyncIterator](): AsyncGenerator<Uint8Array> {
              await blocked;
              yield new Uint8Array(0);
            },
          },
          close: () => {},
        };
      },
    };
    const downloader = createParallelDownloader({ download: vi.fn() }, transport, {
      connections: 1,
      chunkBytes: 64 * 1024,
      minBytes: 0,
    });
    const destination = await tempFile();
    const handle: { cancel: (() => void) | null } = { cancel: null };
    const attempt = downloader.download('https://example.test/update.deb', destination, {
      cancellationToken: {
        onCancel: (listener) => {
          handle.cancel = listener;
        },
      },
    });

    await openedOnce;
    handle.cancel?.();
    await expect(attempt).rejects.toThrow(/cancelled/);
  });
});
