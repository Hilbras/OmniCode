import { constants as fsConstants, createReadStream, existsSync } from 'node:fs';
import { isAbsolute, sep } from 'node:path';
import {
  appendFile,
  lstat,
  open,
  readFile,
  readdir,
  mkdir,
  realpath as nodeRealpath,
  rm,
  stat as nodeStat,
  writeFile,
  type FileHandle,
} from 'node:fs/promises';

import { ScopeActivation, registerScopedService } from '@hilbras/omnicode-base/di/scope';
import {
  decodeTextWithErrors,
  readUtf8Lines,
  type TextDecodeErrors,
} from '@hilbras/omnicode-base/execEnv/decodeText';
import { codePointAt } from '@hilbras/omnicode-base/text/code-point';
import { LifecycleScope } from '#/app/scopes';
import {
  type HostDirEntry,
  type HostFileStat,
  type HostSecureWriteMode,
  type HostSecureWriteResult,
  IHostFileSystem,
} from '#/os/interface/hostFileSystem';
import { HostFsError, OsFsErrors, toHostFsError } from '#/os/interface/hostFsErrors';

const READ_CHUNK_SIZE = 64 * 1024;

function isUtf8Encoding(encoding: BufferEncoding): boolean {
  return encoding === 'utf-8' || encoding === 'utf8';
}

function* splitLinesKeepingTerminator(text: string): Generator<string> {
  if (text.length === 0) return;
  let start = 0;
  for (let i = 0; i < text.length; i += 1) {
    if (codePointAt(text, i) === 0x0a) {
      yield text.slice(start, i + 1);
      start = i + 1;
    }
  }
  if (start < text.length) {
    yield text.slice(start);
  }
}

/**
 * A canonical-path check before the write and `O_NOFOLLOW` on the final
 * component are each insufficient on their own: an ancestor directory can be
 * replaced with a symlink after path resolution and before the open. The
 * Linux implementation below walks from `/` and opens every component relative
 * to the previous directory handle, so a swapped component is rejected instead
 * of followed. Other platforms have no equivalent primitive in this runtime and
 * report the capability as unsupported.
 */
export function secureWriteUnsupportedReason(
  platform: NodeJS.Platform = process.platform,
): string | undefined {
  if (platform !== 'linux') {
    return `race-safe secure writes use Linux directory handles and are unavailable on ${platform}`;
  }
  if (
    typeof fsConstants.O_NOFOLLOW !== 'number' ||
    typeof fsConstants.O_DIRECTORY !== 'number'
  ) {
    return 'this Node.js build does not expose O_NOFOLLOW and O_DIRECTORY';
  }
  if (!existsSync('/proc/self/fd')) {
    return 'this Linux host does not expose /proc/self/fd for directory-handle writes';
  }
  return undefined;
}

function secureWriteFlags(mode: HostSecureWriteMode): number {
  const base = fsConstants.O_WRONLY | fsConstants.O_CREAT;
  return mode === 'append' ? base | fsConstants.O_APPEND : base | fsConstants.O_TRUNC;
}

function isContainmentErrno(error: unknown): boolean {
  if (error === null || typeof error !== 'object' || !('code' in error)) return false;
  const code = (error as { code: unknown }).code;
  return code === 'ELOOP' || code === 'ENOTDIR';
}

function unsafePathError(
  path: string,
  op: HostSecureWriteMode,
  reason: string,
  cause?: unknown,
): HostFsError {
  return new HostFsError(OsFsErrors.codes.OS_FS_UNSAFE_PATH, `secure ${op} refused: ${reason}`, {
    details: { path, op },
    cause,
  });
}

async function openContainedFile(
  path: string,
  mode: HostSecureWriteMode,
  flags: number,
): Promise<FileHandle> {
  const components = path.split(sep).filter((part) => part.length > 0);
  const leaf = components.pop();
  if (
    leaf === undefined ||
    leaf === '.' ||
    leaf === '..' ||
    components.some((part) => part === '.' || part === '..')
  ) {
    throw unsafePathError(path, mode, 'the target path is not a normalized file path');
  }
  let directory = await open(sep, fsConstants.O_RDONLY | fsConstants.O_DIRECTORY);
  try {
    for (const component of components) {
      const next = await open(
        `/proc/self/fd/${String(directory.fd)}/${component}`,
        fsConstants.O_RDONLY | fsConstants.O_DIRECTORY | fsConstants.O_NOFOLLOW,
      );
      await directory.close();
      directory = next;
    }
    return await open(
      `/proc/self/fd/${String(directory.fd)}/${leaf}`,
      flags | fsConstants.O_NOFOLLOW,
      0o666,
    );
  } finally {
    await directory.close();
  }
}

export class HostFileSystem implements IHostFileSystem {
  declare readonly _serviceBrand: undefined;

  async readText(
    path: string,
    options?: { encoding?: BufferEncoding; errors?: TextDecodeErrors },
  ): Promise<string> {
    try {
      if (options === undefined) {
        return await readFile(path, 'utf8');
      }
      const encoding = options.encoding ?? 'utf-8';
      const errors = options.errors ?? 'strict';
      return decodeTextWithErrors(await readFile(path), encoding, errors);
    } catch (error) {
      throw toHostFsError(error, { path, op: 'read' });
    }
  }

  async writeText(path: string, data: string): Promise<void> {
    try {
      await writeFile(path, data, 'utf8');
    } catch (error) {
      throw toHostFsError(error, { path, op: 'write' });
    }
  }

  async appendText(path: string, data: string): Promise<void> {
    try {
      await appendFile(path, data, 'utf8');
    } catch (error) {
      throw toHostFsError(error, { path, op: 'append' });
    }
  }

  async secureWriteText(
    path: string,
    data: string,
    mode: HostSecureWriteMode,
  ): Promise<HostSecureWriteResult> {
    const unsupported = secureWriteUnsupportedReason();
    if (unsupported !== undefined) {
      return { status: 'unsupported', capability: 'secure-write', reason: unsupported };
    }
    if (!isAbsolute(path)) {
      throw unsafePathError(path, mode, 'the target path must be absolute');
    }
    let handle: FileHandle;
    try {
      handle = await openContainedFile(path, mode, secureWriteFlags(mode));
    } catch (error) {
      if (isContainmentErrno(error)) {
        throw unsafePathError(
          path,
          mode,
          'a path component is a symbolic link or is not a directory',
          error,
        );
      }
      throw toHostFsError(error, { path, op: mode === 'append' ? 'append' : 'write' });
    }
    try {
      await handle.writeFile(data, 'utf8');
    } catch (error) {
      throw toHostFsError(error, { path, op: mode === 'append' ? 'append' : 'write' });
    } finally {
      await handle.close();
    }
    return { status: 'written' };
  }

  async readBytes(path: string, n?: number, offset = 0): Promise<Uint8Array> {
    try {
      if (n === undefined && offset === 0) {
        const buf = await readFile(path);
        return new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
      }
      const fh = await open(path, 'r');
      try {
        const length = n ?? Math.max(0, (await fh.stat()).size - offset);
        const buf = Buffer.alloc(length);
        const { bytesRead } = await fh.read(buf, 0, length, offset);
        return buf.subarray(0, bytesRead);
      } finally {
        await fh.close();
      }
    } catch (error) {
      throw toHostFsError(error, { path, op: 'read' });
    }
  }

  async writeBytes(path: string, data: Uint8Array): Promise<void> {
    try {
      await writeFile(path, data);
    } catch (error) {
      throw toHostFsError(error, { path, op: 'write' });
    }
  }

  async *readLines(
    path: string,
    options?: { encoding?: BufferEncoding; errors?: TextDecodeErrors },
  ): AsyncGenerator<string> {
    try {
      const encoding = options?.encoding ?? 'utf-8';
      const errors = options?.errors ?? 'strict';

      if (!isUtf8Encoding(encoding)) {
        const content = decodeTextWithErrors(await readFile(path), encoding, errors);
        yield* splitLinesKeepingTerminator(content);
        return;
      }

      yield* readUtf8Lines(createReadStream(path, { highWaterMark: READ_CHUNK_SIZE }), errors);
    } catch (error) {
      throw toHostFsError(error, { path, op: 'read' });
    }
  }

  async createExclusive(path: string, data: Uint8Array): Promise<boolean> {
    try {
      const fh = await open(path, 'wx');
      try {
        await fh.writeFile(data);
        await fh.sync();
      } finally {
        await fh.close();
      }
      return true;
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === 'EEXIST') return false;
      throw toHostFsError(error, { path, op: 'create' });
    }
  }

  async stat(path: string): Promise<HostFileStat> {
    try {
      const s = await nodeStat(path);
      return {
        isFile: s.isFile(),
        isDirectory: s.isDirectory(),
        isSymbolicLink: s.isSymbolicLink(),
        size: s.size,
        mtimeMs: s.mtimeMs,
        ino: s.ino,
      };
    } catch (error) {
      throw toHostFsError(error, { path, op: 'stat' });
    }
  }

  async lstat(path: string): Promise<HostFileStat> {
    try {
      const s = await lstat(path);
      return {
        isFile: s.isFile(),
        isDirectory: s.isDirectory(),
        isSymbolicLink: s.isSymbolicLink(),
        size: s.size,
        mtimeMs: s.mtimeMs,
        ino: s.ino,
      };
    } catch (error) {
      throw toHostFsError(error, { path, op: 'lstat' });
    }
  }

  async readdir(path: string): Promise<readonly HostDirEntry[]> {
    try {
      const entries = await readdir(path, { withFileTypes: true });
      return entries.map((d) => ({
        name: d.name,
        isFile: d.isFile(),
        isDirectory: d.isDirectory(),
        isSymbolicLink: d.isSymbolicLink(),
      }));
    } catch (error) {
      throw toHostFsError(error, { path, op: 'readdir' });
    }
  }

  async mkdir(path: string, options?: { readonly recursive?: boolean }): Promise<void> {
    try {
      await mkdir(path, { recursive: options?.recursive ?? false });
    } catch (error) {
      throw toHostFsError(error, { path, op: 'mkdir' });
    }
  }

  async remove(path: string): Promise<void> {
    try {
      await rm(path, { recursive: true, force: true });
    } catch (error) {
      throw toHostFsError(error, { path, op: 'remove' });
    }
  }

  async realpath(path: string): Promise<string> {
    try {
      return await nodeRealpath(path);
    } catch (error) {
      throw toHostFsError(error, { path, op: 'realpath' });
    }
  }
}

registerScopedService(
  LifecycleScope.App,
  IHostFileSystem,
  HostFileSystem,
  ScopeActivation.OnScopeCreated,
  'hostFs',
);
