import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import { DisposableStore } from '@hilbras/omnicode-base/di/lifecycle';
import { createServices, type TestInstantiationService } from '@hilbras/omnicode-base/di/test';
import { IBashParserService } from '#/app/bashParser/bashParser';
import { BashParserService } from '#/app/bashParser/bashParserService';
import {
  clearReadOnlyShellCache,
  classifyReadOnlyShell,
  isReadOnlyShellCall,
} from '#/tool/read-only-shell';

describe('read-only shell classification', () => {
  let disposables: DisposableStore;
  let ix: TestInstantiationService;
  let parser: IBashParserService;

  beforeEach(() => {
    clearReadOnlyShellCache();
    disposables = new DisposableStore();
    ix = createServices(disposables, {
      additionalServices: (reg) => {
        reg.define(IBashParserService, BashParserService);
      },
    });
    parser = ix.get(IBashParserService);
  });

  afterEach(() => {
    disposables.dispose();
    clearReadOnlyShellCache();
  });

  const bash = (command: string) => ({ name: 'Bash', args: { command } });

  it('accepts known read verbs and read-only git subcommands', () => {
    expect(isReadOnlyShellCall(bash('ls -la'), parser)).toBe(true);
    expect(isReadOnlyShellCall(bash('git status'), parser)).toBe(true);
    expect(isReadOnlyShellCall(bash('cat a.txt | grep x'), parser)).toBe(true);
  });

  it('rejects writes, redirects, and unknown verbs', () => {
    expect(isReadOnlyShellCall(bash('rm -rf build'), parser)).toBe(false);
    expect(isReadOnlyShellCall(bash('echo hi > out.txt'), parser)).toBe(false);
    expect(isReadOnlyShellCall(bash('git commit -m x'), parser)).toBe(false);
    expect(isReadOnlyShellCall(bash('./run.sh'), parser)).toBe(false);
  });

  it('rejects read-only verbs whose arguments can write files or spawn programs', () => {
    const commands = [
      'find . -delete',
      'find /tmp -exec rm -rf {} +',
      'find . -execdir rm {} +',
      'find . -ok rm {} +',
      'find . -okdir rm {} +',
      'find . -fls /tmp/out.txt',
      'find . -fprint /tmp/out.txt',
      'find . -fprint0 /tmp/out.bin',
      'find . -fprintf /tmp/out.txt %p',
      'sort -o /tmp/out.txt input.txt',
      'sort -o/tmp/out.txt input.txt',
      'sort --output /tmp/out.txt input.txt',
      'sort --output=/tmp/out.txt input.txt',
      'sort --compress-program gzip input.txt',
      'sort --compress-program=gzip input.txt',
      'uniq input.txt /tmp/out.txt',
      'uniq -f 2 input.txt /tmp/out.txt',
      'uniq --skip-fields=2 input.txt /tmp/out.txt',
      'tree -o /tmp/out',
      'tree --output=/tmp/out',
      'tree -ao /tmp/out',
      'file -C -m magic',
      'file --compile -m magic',
      'git -c core.fsmonitor=/tmp/evil.sh status',
      'git -ccore.fsmonitor=/tmp/evil.sh status',
      'git -C /tmp status',
      'git -C/tmp status',
      'git --config-env core.fsmonitor=EVIL status',
      'git --config-env=core.fsmonitor=EVIL status',
      'git --exec-path /tmp status',
      'git --exec-path=/tmp status',
      'git --git-dir /tmp/repo/.git status',
      'git --git-dir=/tmp/repo/.git status',
      'git --work-tree /tmp status',
      'git --work-tree=/tmp status',
      'git grep --open-files-in-pager foo',
      'git grep --open-files-in-pager="sh -c id" foo',
      'git grep -O foo',
      'git diff --output /tmp/out.patch',
      'git diff --output=/tmp/out.patch',
    ];
    for (const command of commands) {
      expect(isReadOnlyShellCall(bash(command), parser), command).toBe(false);
    }
  });

  it('accepts the safe forms of read-only verbs with arguments', () => {
    const commands = [
      'find . -name "*.ts"',
      'sort -n input.txt',
      'uniq -f 2 input.txt',
      'tree -a',
      'file -c -m magic',
      'file package.json',
      'git status --porcelain',
      'git log --oneline -5',
      'git --no-pager log --oneline -5',
      'git diff --stat',
      'git diff --output-indicator-new=+',
      'git grep -n foo',
    ];
    for (const command of commands) {
      expect(isReadOnlyShellCall(bash(command), parser), command).toBe(true);
    }
  });

  it('fails closed when the parser is missing or args are malformed', () => {
    expect(classifyReadOnlyShell({ name: 'Bash', args: { command: 'ls' } }, undefined)).toEqual({
      readOnly: false,
      reason: 'no-parser',
    });
    expect(classifyReadOnlyShell({ name: 'Bash', args: {} }, parser)).toEqual({
      readOnly: false,
      reason: 'parse-miss',
    });
    expect(classifyReadOnlyShell({ name: 'Bash', args: null }, parser)).toEqual({
      readOnly: false,
      reason: 'parse-miss',
    });
  });

  it('refuses non-shell tool names even with a shell-shaped payload', () => {
    expect(classifyReadOnlyShell({ name: 'Write', args: { command: 'ls' } }, parser)).toEqual({
      readOnly: false,
      reason: 'not-a-shell-tool',
    });
  });

  it('reports why a classified write was denied', () => {
    expect(classifyReadOnlyShell(bash('touch new.txt'), parser)).toEqual({
      readOnly: false,
      reason: 'classified-write',
    });
  });
});
