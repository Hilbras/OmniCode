import { afterEach, describe, expect, it, vi } from 'vitest';

import type { ExecutableToolResult, ToolExecution } from '@hilbras/omnicode-engine/tool/toolContract';
import { matchPermissionRule } from '@hilbras/omnicode-engine/agent/permissionRules/matchesRule';
import type { PermissionRule } from '@hilbras/omnicode-engine/agent/permissionRules/permissionRules';

import { applyPatch, parsePatch, type PatchFileAdapter } from '#/patch/applyPatch';
import { ApplyPatchTool } from '#/patch/patchTool';
import { PatchStreamParser } from '#/patch/patchStream';
import { makeTestRuntime } from '../helpers/testRuntime';

function executable(execution: ToolExecution): Extract<ToolExecution, { execute: unknown }> {
  if (!('execute' in execution)) throw new Error('expected an executable tool result');
  return execution;
}

function output(result: ExecutableToolResult): string {
  return typeof result.output === 'string' ? result.output : JSON.stringify(result.output);
}

class MemoryFs implements PatchFileAdapter {
  readonly files = new Map<string, string>();
  async readFile(path: string): Promise<string | undefined> { return this.files.get(path); }
  async writeFile(path: string, content: string): Promise<void> { this.files.set(path, content); }
  async deleteFile(path: string): Promise<void> { this.files.delete(path); }
}

describe('applyPatch', () => {
  it('parses and applies add, update, and delete operations', async () => {
    const fs = new MemoryFs();
    fs.files.set('a.txt', 'one\ntwo\nthree\n');
    fs.files.set('old.txt', 'bye\n');
    const result = await applyPatch(
      `*** Begin Patch
*** Add File: new.txt
+hello
+world
*** Update File: a.txt
@@
 one
-two
+deux
 three
*** Delete File: old.txt
*** End Patch`,
      fs,
    );
    expect(result).toMatchObject({ added: 1, updated: 1, deleted: 1 });
    expect(fs.files.get('new.txt')).toBe('hello\nworld\n');
    expect(fs.files.get('a.txt')).toBe('one\ndeux\nthree\n');
    expect(fs.files.has('old.txt')).toBe(false);
  });

  it('rolls back all files when one hunk fails', async () => {
    const fs = new MemoryFs();
    fs.files.set('a.txt', 'one\n');
    fs.files.set('b.txt', 'other\n');
    await expect(
      applyPatch(
        `*** Begin Patch
*** Update File: a.txt
@@
-one
+ONE
*** Update File: b.txt
@@
-missing
+whatever
*** End Patch`,
        fs,
      ),
    ).rejects.toThrow('did not match');
    expect(fs.files.get('a.txt')).toBe('one\n');
    expect(fs.files.get('b.txt')).toBe('other\n');
  });

  it('rejects malformed patches before applying', () => {
    expect(() => parsePatch('not a patch')).toThrow('must start');
    expect(() => parsePatch('*** Begin Patch\n*** Add File: x\nbad\n*** End Patch')).toThrow('must start with +');
  });
});

describe('PatchStreamParser', () => {
  const PATCH = `*** Begin Patch
*** Add File: new.txt
+hello
+world
*** Update File: a.txt
@@
 one
-two
+deux
 three
*** Move to: moved.txt
*** Delete File: old.txt
*** End Patch
`;

  it('yields the same operations as the whole-string parser at any chunking', () => {
    const expected = parsePatch(PATCH);
    for (const size of [1, 2, 3, 7]) {
      const parser = new PatchStreamParser();
      for (let index = 0; index < PATCH.length; index += size) {
        parser.push(PATCH.slice(index, index + size));
      }
      expect(parser.finish()).toEqual(expected);
      expect(parser.done).toBe(true);
    }
  });

  it('exposes completed operations before the patch ends', () => {
    const parser = new PatchStreamParser();
    parser.push('*** Begin Patch\n*** Add File: a.txt\n+x\n');
    expect(parser.operations()).toEqual([]);
    parser.push('*** Update File: a.txt\n');
    expect(parser.operations()).toEqual([{ kind: 'add', path: 'a.txt', content: 'x\n' }]);
  });

  it('keeps a CRLF split across chunks as one line break', () => {
    const parser = new PatchStreamParser();
    parser.push('*** Begin Patch\r');
    parser.push('\n*** Add File: a.txt\r');
    parser.push('\n+x\r\n*** End Patch');
    expect(parser.finish()).toEqual([{ kind: 'add', path: 'a.txt', content: 'x\n' }]);
  });

  it('throws on a malformed complete line and on a missing terminator', () => {
    const malformed = new PatchStreamParser();
    malformed.push('*** Begin Patch\n*** Add File: a.txt\n');
    expect(() => malformed.push('bad\n')).toThrow('must start with +');

    const unterminated = new PatchStreamParser();
    unterminated.push('*** Begin Patch\n*** Delete File: a.txt\n');
    expect(() => unterminated.finish()).toThrow('missing *** End Patch');
  });

  it('rejects duplicate targets once the patch closes', () => {
    const parser = new PatchStreamParser();
    parser.push('*** Begin Patch\n*** Add File: a.txt\n+x\n');
    expect(() => parser.push('*** Delete File: a.txt\n*** End Patch\n')).toThrow('more than once');
  });

  it('treats a trailing bare CR exactly like the whole-string grammar', () => {
    // Base keeps the CR in the final line, but that line cannot be content:
    // with no following *** End Patch both parsers reject the patch.
    expect(() => parsePatch('*** Begin Patch\n*** Add File: a.txt\n+x\r')).toThrow(
      'patch is missing *** End Patch',
    );

    const parser = new PatchStreamParser();
    parser.push('*** Begin Patch\n*** Add File: a.txt\n+x');
    parser.push('\r');
    expect(() => parser.finish()).toThrow('patch is missing *** End Patch');
  });

  it('matches the whole-string parse when *** End Patch is followed by a bare CR', () => {
    const whole = parsePatch('*** Begin Patch\n*** Add File: a.txt\n+x\n*** End Patch\r');
    expect(whole).toEqual([{ kind: 'add', path: 'a.txt', content: 'x\n' }]);

    const parser = new PatchStreamParser();
    parser.push('*** Begin Patch\n*** Add File: a.txt\n+x\n*** End Patch');
    parser.push('\r');
    expect(parser.finish()).toEqual(whole);
  });

  it('keeps a bare CR that sits inside a content line', () => {
    expect(parsePatch('*** Begin Patch\n*** Add File: a.txt\n+x\rX\n*** End Patch')).toEqual([
      { kind: 'add', path: 'a.txt', content: 'x\rX\n' },
    ]);
  });
});

describe('ApplyPatchTool sandbox write grants', () => {
  afterEach(() => {
    vi.unstubAllEnvs();
  });

  it('refuses a patch whose target is outside the sandbox write allowlist', async () => {
    vi.stubEnv('OMNICODE_SANDBOX_WRITE_ROOTS', '/workspace/out');
    const tr = makeTestRuntime({ workDir: '/workspace' });
    const tool = new ApplyPatchTool(tr.runtimeService, tr.workspaceCtx);
    const execution = executable(
      tool.resolveExecution({ patch: '*** Begin Patch\n*** Add File: src/new.ts\n+content\n*** End Patch' }),
    );
    const result = await execution.execute(tr.context);
    expect(result.isError).toBe(true);
    expect(output(result)).toContain('sandbox policy denies a write target');
    expect(output(result)).toContain('src/new.ts');
  });

  it('lets a patch through when every target holds a write grant', async () => {
    vi.stubEnv('OMNICODE_SANDBOX_WRITE_ROOTS', '/workspace/src');
    const tr = makeTestRuntime({ workDir: '/workspace' });
    const tool = new ApplyPatchTool(tr.runtimeService, tr.workspaceCtx);
    const execution = executable(
      tool.resolveExecution({ patch: '*** Begin Patch\n*** Add File: src/new.ts\n+content\n*** End Patch' }),
    );
    const result = await execution.execute(tr.context);
    expect(output(result)).not.toContain('sandbox policy denies');
    expect(output(result)).not.toContain('write allowlist');
  });

  it('matches a session approval rule for the same patch targets only', () => {
    const tr = makeTestRuntime({ workDir: '/workspace' });
    const tool = new ApplyPatchTool(tr.runtimeService, tr.workspaceCtx);
    const same = executable(
      tool.resolveExecution({ patch: '*** Begin Patch\n*** Add File: src/new.ts\n+content\n*** End Patch' }),
    );
    const rule: PermissionRule = { decision: 'allow', scope: 'user', pattern: same.approvalRule };

    expect(
      matchPermissionRule({
        rule,
        toolName: 'ApplyPatch',
        execution: same,
        args: { patch: '*** Begin Patch\n*** Add File: src/new.ts\n+content\n*** End Patch' },
      })?.strategy,
    ).toBe('matches_rule');

    const other = executable(
      tool.resolveExecution({ patch: '*** Begin Patch\n*** Add File: src/other.ts\n+content\n*** End Patch' }),
    );
    expect(
      matchPermissionRule({
        rule,
        toolName: 'ApplyPatch',
        execution: other,
        args: { patch: '*** Begin Patch\n*** Add File: src/other.ts\n+content\n*** End Patch' },
      }),
    ).toBeUndefined();
  });
});
