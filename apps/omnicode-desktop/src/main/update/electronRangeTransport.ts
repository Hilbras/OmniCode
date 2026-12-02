import { net, session, type IncomingMessage } from 'electron';

import {
  createParallelDownloader,
  type HttpExecutorLike,
  type ParallelDownloadConfig,
  type RangeResponse,
  type RangeTransport,
} from './parallelDownload';

const RANGE_SESSION_PREFIX = 'electron-updater-parallel';
const PARALLEL_ENV = 'OMNICODE_DESKTOP_UPDATE_PARALLEL';
const PARALLEL_CONNECTIONS = 8;

function headerValue(response: IncomingMessage, name: string): string | null {
  const value = response.headers[name.toLowerCase()];
  if (value === undefined) return null;
  return Array.isArray(value) ? value.join(', ') : value;
}

function deferred(): { promise: Promise<void>; resolve: () => void } {
  let resolve: () => void = () => {};
  const promise = new Promise<void>((complete) => {
    resolve = complete;
  });
  return { promise, resolve };
}

function bodyChunks(response: IncomingMessage): AsyncIterable<Uint8Array> {
  return {
    async *[Symbol.asyncIterator](): AsyncGenerator<Uint8Array> {
      const queue: Uint8Array[] = [];
      let ended = false;
      let failure: Error | null = null;
      let wake: (() => void) | null = null;
      response.on('data', (chunk: Uint8Array) => {
        queue.push(chunk);
        wake?.();
        wake = null;
      });
      response.on('end', () => {
        ended = true;
        wake?.();
        wake = null;
      });
      response.on('error', (error: Error) => {
        failure = error;
        wake?.();
        wake = null;
      });
      for (;;) {
        const chunk = queue.shift();
        if (chunk !== undefined) {
          yield chunk;
          continue;
        }
        if (failure !== null) {
          const error: Error = failure;
          throw error;
        }
        if (ended) return;
        const ticket = deferred();
        wake = ticket.resolve;
        await ticket.promise;
      }
    },
  };
}

function rangeSession(slot: number): Electron.Session {
  return session.fromPartition(`${RANGE_SESSION_PREFIX}-${slot}`, { cache: false });
}

export function createElectronRangeTransport(): RangeTransport {
  return {
    open(url, start, endInclusive, headers, signal, slot) {
      return new Promise<RangeResponse>((resolve, reject) => {
        if (signal.aborted) {
          reject(new Error('download cancelled'));
          return;
        }
        const request = net.request({
          method: 'GET',
          url,
          redirect: 'follow',
          session: rangeSession(slot),
        });
        for (const [name, value] of Object.entries(headers)) request.setHeader(name, value);
        request.setHeader('Range', `bytes=${start}-${endInclusive}`);

        let settled = false;
        const onAbort = (): void => {
          request.abort();
          if (!settled) {
            settled = true;
            reject(new Error('download cancelled'));
          }
        };
        signal.addEventListener('abort', onAbort, { once: true });

        request.on('error', (error: Error) => {
          signal.removeEventListener('abort', onAbort);
          if (settled) return;
          settled = true;
          reject(signal.aborted ? new Error('download cancelled') : error);
        });
        request.on('response', (response) => {
          if (settled) {
            response.on('data', () => {});
            return;
          }
          settled = true;
          resolve({
            status: response.statusCode,
            header: (name) => headerValue(response, name),
            body: bodyChunks(response),
            close: () => {
              signal.removeEventListener('abort', onAbort);
              request.abort();
            },
          });
        });
        request.end();
      });
    },
  };
}

export function installParallelDownload(
  target: { httpExecutor?: HttpExecutorLike },
  config: ParallelDownloadConfig = {},
): boolean {
  if (process.platform !== 'linux') return false;
  if (process.env[PARALLEL_ENV] === '0') return false;
  const base = target.httpExecutor;
  if (base === undefined) return false;
  target.httpExecutor = createParallelDownloader(base, createElectronRangeTransport(), {
    ...config,
    connections: config.connections ?? PARALLEL_CONNECTIONS,
  });
  return true;
}
