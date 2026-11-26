import { createDecorator, type ServiceIdentifier } from '@hilbras/omnicode-base/di/instantiation';
import type { TextDecodeErrors } from '@hilbras/omnicode-base/execEnv/decodeText';

export interface HostFileStat {
  readonly isFile: boolean;
  readonly isDirectory: boolean;
  readonly isSymbolicLink?: boolean;
  readonly size: number;
  readonly mtimeMs?: number;
  readonly ino?: number;
}

export interface HostDirEntry {
  readonly name: string;
  readonly isFile: boolean;
  readonly isDirectory: boolean;
  readonly isSymbolicLink?: boolean;
}

export type HostSecureWriteMode = 'overwrite' | 'append';

export interface HostSecureWriteSuccess {
  readonly status: 'written';
}

export interface HostSecureWriteUnsupported {
  readonly status: 'unsupported';
  readonly capability: 'secure-write';
  readonly reason: string;
}

export type HostSecureWriteResult = HostSecureWriteSuccess | HostSecureWriteUnsupported;

export interface IHostFileSystem {
  readonly _serviceBrand: undefined;

  readText(
    path: string,
    options?: { encoding?: BufferEncoding; errors?: TextDecodeErrors },
  ): Promise<string>;
  writeText(path: string, data: string): Promise<void>;
  appendText(path: string, data: string): Promise<void>;
  readBytes(path: string, n?: number, offset?: number): Promise<Uint8Array>;
  writeBytes(path: string, data: Uint8Array): Promise<void>;
  readLines(
    path: string,
    options?: { encoding?: BufferEncoding; errors?: TextDecodeErrors },
  ): AsyncGenerator<string>;
  createExclusive(path: string, data: Uint8Array): Promise<boolean>;
  stat(path: string): Promise<HostFileStat>;
  lstat(path: string): Promise<HostFileStat>;
  readdir(path: string): Promise<readonly HostDirEntry[]>;
  mkdir(path: string, options?: { readonly recursive?: boolean }): Promise<void>;
  remove(path: string): Promise<void>;
  realpath(path: string): Promise<string>;

  /**
   * Race-safe text write capability. `path` must be the already-canonical
   * absolute target (the same path path-access approved), and the backend must
   * contain every component at open time: a canonical-path check before the
   * write, or `O_NOFOLLOW` on the final component alone, still lets an
   * ancestor directory be swapped for a symlink between resolution and open.
   *
   * A backend that cannot contain components reports `unsupported`; callers
   * must surface that result instead of falling back to `writeText` or
   * `appendText`. A backend that omits the method entirely keeps the legacy
   * `writeText`/`appendText` semantics (test doubles and client-owned file
   * systems such as ACP, where this process does not own the write).
   */
  secureWriteText?(
    path: string,
    data: string,
    mode: HostSecureWriteMode,
  ): Promise<HostSecureWriteResult>;
}

export const IHostFileSystem: ServiceIdentifier<IHostFileSystem> =
  createDecorator<IHostFileSystem>('hostFileSystem');
