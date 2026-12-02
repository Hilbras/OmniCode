// apps/omnicode-web/src/api/errors.ts
// DaemonApiError, DaemonNetworkError, and type guard.

import type { UiCapability } from './types';

export class DaemonApiError extends Error {
  /** The numeric envelope code. Undefined when the daemon answered with a
      non-envelope error (e.g. an old server's bare fastify 404). */
  readonly code: number | undefined;
  readonly requestId: string;
  readonly details: unknown;
  /** Epoch ms when the failure was surfaced. */
  readonly timestamp?: number;
  /** Round-trip time from request start to the error envelope, in ms. */
  readonly durationMs?: number;

  constructor(input: {
    code: number | undefined;
    msg: string;
    requestId: string;
    details?: unknown;
    timestamp?: number;
    durationMs?: number;
  }) {
    super(input.msg);
    this.name = 'DaemonApiError';
    this.code = input.code;
    this.requestId = input.requestId;
    this.details = input.details;
    this.timestamp = input.timestamp;
    this.durationMs = input.durationMs;
  }
}

export class DaemonNetworkError extends Error {
  override readonly cause: unknown;
  readonly method: string;
  readonly path: string;
  readonly url: string;
  readonly requestId: string;
  readonly phase: 'fetch' | 'parse';
  readonly timeoutMs: number;
  readonly status?: number;
  readonly statusText?: string;
  readonly contentType?: string;
  readonly bodyPreview?: string;
  /** Epoch ms when the failure was surfaced. */
  readonly timestamp?: number;
  /** Round-trip time from request start to failure, in ms. */
  readonly durationMs?: number;

  constructor(input: {
    message: string;
    cause: unknown;
    method: string;
    path: string;
    url: string;
    requestId: string;
    phase: 'fetch' | 'parse';
    timeoutMs: number;
    status?: number;
    statusText?: string;
    contentType?: string;
    bodyPreview?: string;
    timestamp?: number;
    durationMs?: number;
  }) {
    super(input.message);
    this.name = 'DaemonNetworkError';
    this.cause = input.cause;
    this.method = input.method;
    this.path = input.path;
    this.url = input.url;
    this.requestId = input.requestId;
    this.phase = input.phase;
    this.timeoutMs = input.timeoutMs;
    this.status = input.status;
    this.statusText = input.statusText;
    this.contentType = input.contentType;
    this.bodyPreview = input.bodyPreview;
    this.timestamp = input.timestamp;
    this.durationMs = input.durationMs;
  }
}

/** A host-side preview read was refused because the file exceeds the client
 *  size cap (fs:content streams the whole body; the renderer decodes it in
 *  full, so an unbounded read could OOM the app). Raised by
 *  readHostFileContent; the file preview maps it to a dedicated error state. */
export class FileTooLargeError extends Error {
  readonly size: number;
  readonly limit: number;

  constructor(input: { size: number; limit: number }) {
    super(`file too large to preview: ${input.size} bytes (limit ${input.limit})`);
    this.name = 'FileTooLargeError';
    this.size = input.size;
    this.limit = input.limit;
  }
}

/** A public method names an operation this daemon does not host. Distinct from
 *  a transport failure: retrying cannot succeed, and the UI should hide the
 *  action (see `OmnicodeWebApi.uiCapabilities()`). */
export class UnsupportedCapabilityError extends Error {
  readonly code = 'UNSUPPORTED_CAPABILITY' as const;
  readonly capability: UiCapability;
  readonly operation: string;

  constructor(capability: UiCapability, operation: string) {
    super(
      `[app-core] ${operation} requires the ${capability} capability, which this daemon does not host`,
    );
    this.name = 'UnsupportedCapabilityError';
    this.capability = capability;
    this.operation = operation;
  }
}

export function unsupportedCapability(
  capability: UiCapability,
  operation: string,
): UnsupportedCapabilityError {
  return new UnsupportedCapabilityError(capability, operation);
}

export function isUnsupportedCapabilityError(error: unknown): error is UnsupportedCapabilityError {
  return (
    error instanceof UnsupportedCapabilityError ||
    (typeof error === 'object' &&
      error !== null &&
      (error as { name?: unknown }).name === 'UnsupportedCapabilityError' &&
      (error as { code?: unknown }).code === 'UNSUPPORTED_CAPABILITY' &&
      typeof (error as { capability?: unknown }).capability === 'string')
  );
}

export function isDaemonApiError(error: unknown): error is DaemonApiError {
  return (
    error instanceof DaemonApiError ||
    (typeof error === 'object' &&
      error !== null &&
      (error as { name?: unknown }).name === 'DaemonApiError' &&
      typeof (error as { code?: unknown }).code === 'number')
  );
}

export function isDaemonNetworkError(error: unknown): error is DaemonNetworkError {
  return (
    error instanceof DaemonNetworkError ||
    (typeof error === 'object' &&
      error !== null &&
      (error as { name?: unknown }).name === 'DaemonNetworkError' &&
      typeof (error as { method?: unknown }).method === 'string' &&
      typeof (error as { path?: unknown }).path === 'string')
  );
}

/** The fetch was aborted by our own `AbortSignal.timeout` (cause is the
 *  `TimeoutError` DOMException), i.e. the daemon may still be working — as
 *  opposed to a genuine connect failure, where it is unreachable. The notice
 *  copy uses this to say "timed out" instead of "cannot connect". */
export function isDaemonTimeoutError(error: unknown): boolean {
  return (
    isDaemonNetworkError(error) &&
    typeof error.cause === 'object' &&
    error.cause !== null &&
    (error.cause as { name?: unknown }).name === 'TimeoutError'
  );
}

export function isFileTooLargeError(error: unknown): error is FileTooLargeError {
  return (
    error instanceof FileTooLargeError ||
    (typeof error === 'object' &&
      error !== null &&
      (error as { name?: unknown }).name === 'FileTooLargeError' &&
      typeof (error as { limit?: unknown }).limit === 'number')
  );
}

/** kap-server ErrorCode.FILE_TOO_LARGE: the session export archive exceeded
 * the server's cap (64 MiB for web hosts, 1 GiB when the request carries
 * `desktop: true`). The export UI maps this to an actionable message. */
export const SESSION_EXPORT_TOO_LARGE_CODE = 41301;

/** kap-server ErrorCode.PAGE_TOKEN_MISMATCH: the /api/v2/sessions opaque
 *  cursor no longer matches the first page's query conditions (or is
 *  corrupted / from an incompatible token version). Contract: discard the
 *  cursor and restart from the first page. */
export const V2_PAGE_TOKEN_MISMATCH_CODE = 40922;

export function isPageTokenMismatchError(error: unknown): boolean {
  return isDaemonApiError(error) && error.code === V2_PAGE_TOKEN_MISMATCH_CODE;
}

/** kap-server ErrorCode.SESSION_BUSY: another turn already holds the session.
 *  This daemon is single-writer, so "busy" is the only occupancy signal it
 *  reports — kimi's separate stale/occupied codes have no counterpart. */
export const SESSION_BUSY_CODE = 40901;

export function isSessionOccupiedError(error: unknown): boolean {
  return isDaemonApiError(error) && error.code === SESSION_BUSY_CODE;
}

/** Always false here: the daemon does not distinguish a stale session row from
    any other missing/archived one. Kept so ported call sites keep one branch. */
export function isSessionStaleError(error: unknown): boolean {
  return isDaemonApiError(error) && error.code === 40401;
}

/** The daemon reports busy-ness without naming the holding client. */
export function sessionOccupiedHolderClient(_error: unknown): string | undefined {
  return undefined;
}

export function sessionOccupiedHolderDisplayName(_error: unknown): string | undefined {
  return undefined;
}


/** `fs:*` validation failure (invalid path shape/name). */
export const FS_VALIDATION_FAILED_CODE = 40001;
/** `fs:*` target already exists (mkdir/create). */
export const FS_ALREADY_EXISTS_CODE = 40409;
/** `fs:*` target path does not exist. */
export const FS_PATH_NOT_FOUND_CODE = 40410;
/** `fs:*` permission denied. */
export const FS_PERMISSION_DENIED_CODE = 40411;
