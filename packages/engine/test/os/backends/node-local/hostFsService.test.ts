import { mkdir, mkdtemp, readFile, rename, rm, symlink, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'pathe';

import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import {
  HostFileSystem,
  secureWriteUnsupportedReason,
} from '#/os/backends/node-local/hostFsService';

let dir: string;
let fs: HostFileSystem;

beforeEach(async () => {
  dir = await mkdtemp(join(tmpdir(), 'omnicode-hostfs-'));
  fs = new HostFileSystem();
});

afterEach(async () => {
  await rm(dir, { recursive: true, force: true });
});

describe('HostFileSystem stat / lstat', () => {
  it('stat follows a symlink to a regular file while lstat stats the link', async () => {
    const target = join(dir, 'target.txt');
    await writeFile(target, 'hello', 'utf-8');
    const link = join(dir, 'link.txt');
    await symlink(target, link);

    const st = await fs.stat(link);
    expect(st.isFile).toBe(true);
    expect(st.isSymbolicLink).not.toBe(true);

    const lst = await fs.lstat(link);
    expect(lst.isSymbolicLink).toBe(true);
    expect(lst.isFile).toBe(false);
  });

  it('stat follows a symlink to a directory', async () => {
    const target = join(dir, 'subdir');
    await mkdir(target);
    const link = join(dir, 'dirlink');
    await symlink(target, link);

    expect((await fs.stat(link)).isDirectory).toBe(true);
    expect((await fs.lstat(link)).isDirectory).toBe(false);
  });

  it('stat rejects a dangling symlink while lstat still stats the link', async () => {
    const link = join(dir, 'dangling');
    await symlink(join(dir, 'missing'), link);

    await expect(fs.stat(link)).rejects.toThrow();
    expect((await fs.lstat(link)).isSymbolicLink).toBe(true);
  });
});

describe('HostFileSystem streamed UTF-8 lines', () => {
  it('preserves Unicode across chunks, CRLF, and a BOM after the first line', async () => {
    const path = join(dir, 'unicode.txt');
    const first = 'a'.repeat(65_531) + '🙂é\r\n';
    const second = '\uFEFFsecond\n';
    await writeFile(path, '\uFEFF' + first + second + 'last');
    const lines: string[] = [];
    for await (const line of fs.readLines(path)) lines.push(line);
    expect(lines).toEqual([first, second, 'last']);
  });

  it('rejects malformed UTF-8 rather than replacing bytes in strict mode', async () => {
    const path = join(dir, 'invalid.txt');
    await writeFile(path, Buffer.from([0x61, 0x0a, 0xc3]));
    const read = async () => {
      for await (const _line of fs.readLines(path, { errors: 'strict' })) {}
    };
    await expect(read()).rejects.toThrow();
  });
});

describe('HostFileSystem secureWriteText capability', () => {
  it('names the unsupported platforms and accepts Linux', () => {
    expect(secureWriteUnsupportedReason('darwin')).toContain('darwin');
    expect(secureWriteUnsupportedReason('win32')).toContain('win32');
    expect(secureWriteUnsupportedReason('linux')).toBeUndefined();
  });

  it('returns the typed unsupported result when the platform cannot contain writes', async () => {
    const platform = process.platform;
    if (platform === 'linux') {
      expect(await fs.secureWriteText(join(dir, 'ok.txt'), 'x', 'overwrite')).toEqual({
        status: 'written',
      });
      return;
    }
    expect(await fs.secureWriteText(join(dir, 'nope.txt'), 'x', 'overwrite')).toEqual({
      status: 'unsupported',
      capability: 'secure-write',
      reason: expect.stringContaining(platform),
    });
  });

  describe.runIf(process.platform === 'linux')('component containment', () => {
    it('writes new files and overwrites existing ones', async () => {
      const fresh = join(dir, 'fresh.txt');
      expect(await fs.secureWriteText(fresh, 'hello', 'overwrite')).toEqual({ status: 'written' });
      expect(await readFile(fresh, 'utf8')).toBe('hello');

      expect(await fs.secureWriteText(fresh, 'replaced', 'overwrite')).toEqual({
        status: 'written',
      });
      expect(await readFile(fresh, 'utf8')).toBe('replaced');
    });

    it('appends at the end without truncating', async () => {
      const path = join(dir, 'append.txt');
      await writeFile(path, 'head', 'utf8');
      const fresh = join(dir, 'append-fresh.txt');

      expect(await fs.secureWriteText(path, '+tail', 'append')).toEqual({ status: 'written' });
      expect(await fs.secureWriteText(fresh, 'first', 'append')).toEqual({ status: 'written' });

      expect(await readFile(path, 'utf8')).toBe('head+tail');
      expect(await readFile(fresh, 'utf8')).toBe('first');
    });

    it('refuses a final component that became a symlink', async () => {
      const outside = join(dir, 'outside.txt');
      const target = join(dir, 'target.txt');
      await writeFile(outside, 'outside', 'utf8');
      await symlink(outside, target);

      await expect(fs.secureWriteText(target, 'payload', 'overwrite')).rejects.toMatchObject({
        code: 'os.fs.unsafe_path',
      });
      expect(await readFile(outside, 'utf8')).toBe('outside');
    });

    it('refuses a parent directory that became a symlink', async () => {
      const parent = join(dir, 'parent');
      const held = join(dir, 'held-parent');
      const outsideDir = join(dir, 'outside-dir');
      const outsideTarget = join(outsideDir, 'target.txt');
      await mkdir(parent);
      await mkdir(outsideDir);
      await writeFile(join(parent, 'target.txt'), 'inside', 'utf8');
      await writeFile(outsideTarget, 'outside', 'utf8');

      await rename(parent, held);
      await symlink(outsideDir, parent);

      await expect(
        fs.secureWriteText(join(parent, 'target.txt'), 'payload', 'append'),
      ).rejects.toMatchObject({ code: 'os.fs.unsafe_path' });
      expect(await readFile(outsideTarget, 'utf8')).toBe('outside');
    });

    it('refuses a relative path instead of resolving it implicitly', async () => {
      await expect(fs.secureWriteText('relative.txt', 'x', 'overwrite')).rejects.toMatchObject({
        code: 'os.fs.unsafe_path',
      });
    });

    it('reports a missing parent through the existing not-found code', async () => {
      await expect(
        fs.secureWriteText(join(dir, 'missing', 'file.txt'), 'x', 'overwrite'),
      ).rejects.toMatchObject({ code: 'os.fs.not_found' });
    });
  });
});
