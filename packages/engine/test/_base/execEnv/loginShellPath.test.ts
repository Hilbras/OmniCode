import { chmod, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import {
  applyLoginShellPath,
  type LoginShellPathDeps,
  mergeLoginShellPath,
  probeLoginShellEnv,
  probeLoginShellPath,
} from '@hilbras/omnicode-base/execEnv/loginShellPath';

interface StubOpts {
  readonly platform?: string;
  readonly env?: Record<string, string | undefined>;
  readonly execFileResult?: string | undefined;
  readonly execFileText?: LoginShellPathDeps['execFileText'];
  readonly userShell?: string | undefined;
}

function stubDeps(opts: StubOpts): { deps: LoginShellPathDeps; calls: unknown[][] } {
  const calls: unknown[][] = [];
  return {
    calls,
    deps: {
      platform: opts.platform ?? 'darwin',
      env: opts.env ?? { SHELL: '/bin/zsh' },
      userShell: () => opts.userShell,
      execFileText:
        opts.execFileText ??
        (async (file, args, timeoutMs) => {
          calls.push([file, args, timeoutMs]);
          return opts.execFileResult;
        }),
    },
  };
}

describe('probeLoginShellPath', () => {
  it('runs $SHELL -l -c /usr/bin/env and returns its PATH', async () => {
    const { deps, calls } = stubDeps({
      execFileResult: 'HOME=/Users/u\nPATH=/opt/homebrew/bin:/usr/bin:/bin\nTERM=dumb\n',
    });
    await expect(probeLoginShellPath(deps)).resolves.toBe('/opt/homebrew/bin:/usr/bin:/bin');
    expect(calls).toEqual([['/bin/zsh', ['-l', '-c', '/usr/bin/env'], 5_000]]);
  });

  it('keeps the last PATH= line, ignoring profile noise printed earlier', async () => {
    const { deps } = stubDeps({
      execFileResult: 'PATH=/from-profile-echo\nsome profile banner\nPATH=/real/bin:/usr/bin\n',
    });
    await expect(probeLoginShellPath(deps)).resolves.toBe('/real/bin:/usr/bin');
  });

  it('returns undefined on Windows without spawning anything', async () => {
    const { deps, calls } = stubDeps({ platform: 'win32', execFileResult: 'PATH=/x' });
    await expect(probeLoginShellPath(deps)).resolves.toBeUndefined();
    expect(calls).toEqual([]);
  });

  it('falls back to the account login shell when SHELL is unset or blank', async () => {
    for (const env of [{}, { SHELL: '' }, { SHELL: '   ' }]) {
      const { deps, calls } = stubDeps({
        env,
        userShell: '/bin/zsh',
        execFileResult: 'PATH=/opt/homebrew/bin:/usr/bin\n',
      });
      await expect(probeLoginShellPath(deps)).resolves.toBe('/opt/homebrew/bin:/usr/bin');
      expect(calls).toEqual([['/bin/zsh', ['-l', '-c', '/usr/bin/env'], 5_000]]);
    }
  });

  it('returns undefined when SHELL is unset and no account shell is available', async () => {
    for (const env of [{}, { SHELL: '' }, { SHELL: '   ' }]) {
      const { deps, calls } = stubDeps({ env, execFileResult: 'PATH=/x' });
      await expect(probeLoginShellPath(deps)).resolves.toBeUndefined();
      expect(calls).toEqual([]);
    }
  });

  it('returns undefined when the shell fails or times out', async () => {
    const { deps } = stubDeps({ execFileResult: undefined });
    await expect(probeLoginShellPath(deps)).resolves.toBeUndefined();
  });

  it('returns undefined when the output has no PATH line', async () => {
    const { deps } = stubDeps({ execFileResult: 'HOME=/Users/u\nTERM=dumb\n' });
    await expect(probeLoginShellPath(deps)).resolves.toBeUndefined();
  });
});

describe('probeLoginShellEnv', () => {
  it('parses every valid KEY=VALUE line, keeping the last value per key', async () => {
    const { deps, calls } = stubDeps({
      execFileResult:
        'HOME=/Users/u\nsome profile banner\nKUBECONFIG=/first/kube\nPATH=/opt/bin:/usr/bin\nKUBECONFIG=/last/kube\n=orphan\n1BAD=x\nBAD-NAME=y\n',
    });
    await expect(probeLoginShellEnv(deps)).resolves.toEqual({
      HOME: '/Users/u',
      KUBECONFIG: '/last/kube',
      PATH: '/opt/bin:/usr/bin',
    });
    expect(calls).toEqual([['/bin/zsh', ['-l', '-c', '/usr/bin/env'], 5_000]]);
  });

  it('returns undefined when the shell fails or times out', async () => {
    const { deps } = stubDeps({ execFileResult: undefined });
    await expect(probeLoginShellEnv(deps)).resolves.toBeUndefined();
  });

  it('returns undefined on Windows without spawning anything', async () => {
    const { deps, calls } = stubDeps({ platform: 'win32', execFileResult: 'KUBECONFIG=/x' });
    await expect(probeLoginShellEnv(deps)).resolves.toBeUndefined();
    expect(calls).toEqual([]);
  });

  it('returns undefined when the output has no valid assignment', async () => {
    const { deps } = stubDeps({ execFileResult: 'banner\n=orphan\n1BAD=x\nBAD-NAME=y\n' });
    await expect(probeLoginShellEnv(deps)).resolves.toBeUndefined();
  });
});

describe('mergeLoginShellPath', () => {
  it('appends entries the current PATH lacks, keeping current priority', () => {
    expect(mergeLoginShellPath('/usr/bin:/bin', '/opt/homebrew/bin:/usr/bin:/extra')).toBe(
      '/usr/bin:/bin:/opt/homebrew/bin:/extra',
    );
  });

  it('returns the current PATH string verbatim when nothing is missing', () => {
    expect(mergeLoginShellPath('/a::/b:/a:', '/b:/a')).toBe('/a::/b:/a:');
  });

  it('preserves empty components (cwd lookup) in the current PATH while appending', () => {
    expect(mergeLoginShellPath(':/usr/bin', '/new')).toBe(':/usr/bin:/new');
    expect(mergeLoginShellPath('/usr/bin:', '/new')).toBe('/usr/bin::/new');
    expect(mergeLoginShellPath('/a::/b', '/c')).toBe('/a::/b:/c');
    expect(mergeLoginShellPath('', '/a')).toBe(':/a');
  });

  it('handles an unset current PATH', () => {
    expect(mergeLoginShellPath(undefined, '/a:/b')).toBe('/a:/b');
  });

  it('skips empty and duplicate login-shell entries', () => {
    expect(mergeLoginShellPath('/a', ':/b::/a:')).toBe('/a:/b');
  });

  it('skips relative login-shell entries', () => {
    expect(mergeLoginShellPath('/a', '.:bin:../x:/b')).toBe('/a:/b');
  });
});

describe('applyLoginShellPath', () => {
  it('merges the probed PATH into the env bag', async () => {
    const env: Record<string, string | undefined> = { SHELL: '/bin/zsh', PATH: '/usr/bin' };
    const { deps } = stubDeps({ env, execFileResult: 'PATH=/opt/homebrew/bin:/usr/bin\n' });
    await applyLoginShellPath(deps);
    expect(env['PATH']).toBe('/usr/bin:/opt/homebrew/bin');
  });

  it('leaves PATH untouched when the probe fails', async () => {
    const env: Record<string, string | undefined> = { SHELL: '/bin/zsh', PATH: '/usr/bin' };
    const { deps } = stubDeps({ env, execFileResult: undefined });
    await applyLoginShellPath(deps);
    expect(env['PATH']).toBe('/usr/bin');
  });

  it('does not set an unset PATH when the login shell contributes nothing', async () => {
    const env: Record<string, string | undefined> = { SHELL: '/bin/zsh' };
    const { deps } = stubDeps({ env, execFileResult: 'PATH=:::\n' });
    await applyLoginShellPath(deps);
    expect('PATH' in env).toBe(false);
  });

  it('applies allowlisted login-shell variables over inherited values', async () => {
    const env: Record<string, string | undefined> = {
      SHELL: '/bin/zsh',
      PATH: '/usr/bin',
      KUBECONFIG: '/launch/kube',
      SSH_AUTH_SOCK: '/launch/agent.sock',
      NVM_DIR: '/launch/nvm',
      HTTPS_PROXY: 'http://launch-proxy',
    };
    const { deps } = stubDeps({
      env,
      execFileResult: [
        'PATH=/opt/homebrew/bin:/usr/bin',
        'KUBECONFIG=/login/kube',
        'KUBE_CONFIG_PATH=/login/kubeconfig',
        'KUBECTL_KUBECONFIG=/login/kubectl',
        'SSH_AUTH_SOCK=/login/agent.sock',
        'AWS_PROFILE=login-profile',
        'AWS_REGION=eu-west-1',
        'AWS_DEFAULT_REGION=eu-central-1',
        'AWS_SDK_LOAD_CONFIG=1',
        'GOOGLE_APPLICATION_CREDENTIALS=/login/gcp.json',
        'LANG=en_US.UTF-8',
        'LC_ALL=en_US.UTF-8',
        'LC_CTYPE=UTF-8',
        'XDG_CONFIG_HOME=/login/config',
        'XDG_DATA_HOME=/login/data',
        'XDG_CACHE_HOME=/login/cache',
        'NPM_CONFIG_USERCONFIG=/login/npmrc',
        'NPM_CONFIG_PREFIX=/login/npm',
        'PNPM_HOME=/login/pnpm',
        'NVM_DIR=/login/nvm',
        'NVM_CD_FLAGS=-m',
        'FNM_DIR=/login/fnm',
        'FNM_LOGLEVEL=info',
        'VOLTA_HOME=/login/volta',
        'CARGO_HOME=/login/cargo',
        'RUSTUP_HOME=/login/rustup',
        'GOPATH=/login/go',
        'GOROOT=/login/go-sdk',
        'JAVA_HOME=/login/java',
        'VIRTUAL_ENV=/login/venv',
        'CONDA_PREFIX=/login/conda',
        'PYENV_ROOT=/login/pyenv',
        'PYENV_VERSION=3.12.1',
        'GEM_HOME=/login/gems',
        'GEM_PATH=/login/gems:/login/system-gems',
        'HTTPS_PROXY=http://login-proxy',
      ].join('\n'),
    });
    await applyLoginShellPath(deps);

    expect(env['PATH']).toBe('/usr/bin:/opt/homebrew/bin');
    expect(env['KUBECONFIG']).toBe('/login/kube');
    expect(env['SSH_AUTH_SOCK']).toBe('/login/agent.sock');
    expect(env['NVM_DIR']).toBe('/login/nvm');
    expect(env['LC_ALL']).toBe('en_US.UTF-8');
    expect(env['FNM_DIR']).toBe('/login/fnm');
    expect(env['PYENV_VERSION']).toBe('3.12.1');
    expect(env['GEM_PATH']).toBe('/login/gems:/login/system-gems');
    expect(env['HTTPS_PROXY']).toBe('http://launch-proxy');
  });

  it('does not copy denylisted or unlisted login-shell variables', async () => {
    const env: Record<string, string | undefined> = {
      SHELL: '/bin/zsh',
      PATH: '/usr/bin',
      AWS_SECRET_ACCESS_KEY: 'launch-secret',
      CUSTOM_SETTING: 'launch',
    };
    const { deps } = stubDeps({
      env,
      execFileResult: [
        'PATH=/opt/bin:/usr/bin',
        'LD_PRELOAD=/tmp/evil.so',
        'LD_LIBRARY_PATH=/tmp/evil-lib',
        'NODE_OPTIONS=--require /tmp/evil.js',
        'BASH_FUNC_foo%%=() { :; }',
        'HTTPS_PROXY=http://login-proxy',
        'https_proxy=http://login-proxy',
        'HTTP_PROXY=http://login-proxy',
        'ALL_PROXY=socks5://login-proxy',
        'NO_PROXY=.example.com',
        'AWS_SECRET_ACCESS_KEY=login-secret',
        'CUSTOM_SETTING=login',
        'LOGIN_ONLY_SETTING=1',
      ].join('\n'),
    });
    await applyLoginShellPath(deps);

    expect(env['PATH']).toBe('/usr/bin:/opt/bin');
    expect(env['LD_PRELOAD']).toBeUndefined();
    expect(env['LD_LIBRARY_PATH']).toBeUndefined();
    expect(env['NODE_OPTIONS']).toBeUndefined();
    expect(env['BASH_FUNC_foo%%']).toBeUndefined();
    expect(env['HTTPS_PROXY']).toBeUndefined();
    expect(env['https_proxy']).toBeUndefined();
    expect(env['HTTP_PROXY']).toBeUndefined();
    expect(env['ALL_PROXY']).toBeUndefined();
    expect(env['NO_PROXY']).toBeUndefined();
    expect(env['AWS_SECRET_ACCESS_KEY']).toBe('launch-secret');
    expect(env['CUSTOM_SETTING']).toBe('launch');
    expect(env['LOGIN_ONLY_SETTING']).toBeUndefined();
  });
});

describe.skipIf(process.platform === 'win32')('applyLoginShellPathFromNode', () => {
  let tempDir: string;
  let originalPath: string | undefined;
  let originalShell: string | undefined;
  let originalInheritLoginEnv: string | undefined;
  let originalKubeconfig: string | undefined;
  let originalSshAuthSock: string | undefined;
  let originalNvmDir: string | undefined;

  beforeEach(async () => {
    tempDir = await mkdtemp(join(tmpdir(), 'v2-login-path-'));
    originalPath = process.env['PATH'];
    originalShell = process.env['SHELL'];
    originalInheritLoginEnv = process.env['OMNICODE_INHERIT_LOGIN_ENV'];
    originalKubeconfig = process.env['KUBECONFIG'];
    originalSshAuthSock = process.env['SSH_AUTH_SOCK'];
    originalNvmDir = process.env['NVM_DIR'];
  });

  afterEach(async () => {
    restoreEnv('PATH', originalPath);
    restoreEnv('SHELL', originalShell);
    restoreEnv('OMNICODE_INHERIT_LOGIN_ENV', originalInheritLoginEnv);
    restoreEnv('KUBECONFIG', originalKubeconfig);
    restoreEnv('SSH_AUTH_SOCK', originalSshAuthSock);
    restoreEnv('NVM_DIR', originalNvmDir);
    await rm(tempDir, { recursive: true, force: true });
  });

  it('appends login-shell PATH entries missing from process.env.PATH', async () => {
    const extraDir = join(tempDir, 'login-only-bin');
    const stubShell = join(tempDir, 'stub-shell.sh');
    await writeFile(
      stubShell,
      `#!/bin/sh\necho "HOME=$HOME"\necho "PATH=${extraDir}:/usr/bin:/bin"\n`,
    );
    await chmod(stubShell, 0o755);
    process.env['SHELL'] = stubShell;

    vi.resetModules();
    const { applyLoginShellPathFromNode } = await import('@hilbras/omnicode-base/execEnv/loginShellPath');
    await applyLoginShellPathFromNode();

    const entries = (process.env['PATH'] ?? '').split(':');
    expect(entries).toContain(extraDir);
    expect(process.env['PATH']?.startsWith(originalPath ?? '')).toBe(true);
  });

  it('inherits only allowlisted login-shell variables', async () => {
    const stubShell = join(tempDir, 'stub-env-shell.sh');
    await writeFile(
      stubShell,
      [
        '#!/bin/sh',
        "echo 'KUBECONFIG=/login/kube'",
        "echo 'SSH_AUTH_SOCK=/login/agent.sock'",
        "echo 'NVM_DIR=/login/nvm'",
        "echo 'LD_PRELOAD=/login/evil.so'",
        "echo 'NODE_OPTIONS=--require /login/evil.js'",
        "echo 'HTTPS_PROXY=http://login-proxy'",
        "echo 'BASH_FUNC_foo%%=() { :; }'",
        '',
      ].join('\n'),
    );
    await chmod(stubShell, 0o755);
    process.env['SHELL'] = stubShell;
    process.env['KUBECONFIG'] = '/launch/kube';
    delete process.env['SSH_AUTH_SOCK'];
    delete process.env['NVM_DIR'];
    const beforeLdPreload = process.env['LD_PRELOAD'];
    const beforeNodeOptions = process.env['NODE_OPTIONS'];
    const beforeHttpsProxy = process.env['HTTPS_PROXY'];

    vi.resetModules();
    const { applyLoginShellPathFromNode } = await import('@hilbras/omnicode-base/execEnv/loginShellPath');
    await applyLoginShellPathFromNode();

    expect(process.env['KUBECONFIG']).toBe('/login/kube');
    expect(process.env['SSH_AUTH_SOCK']).toBe('/login/agent.sock');
    expect(process.env['NVM_DIR']).toBe('/login/nvm');
    expect(process.env['LD_PRELOAD']).toBe(beforeLdPreload);
    expect(process.env['NODE_OPTIONS']).toBe(beforeNodeOptions);
    expect(process.env['HTTPS_PROXY']).toBe(beforeHttpsProxy);
    expect(process.env['PATH']).toBe(originalPath);
  });

  it('skips the probe entirely when OMNICODE_INHERIT_LOGIN_ENV=0', async () => {
    const extraDir = join(tempDir, 'login-only-bin');
    const marker = join(tempDir, 'probe-ran');
    const stubShell = join(tempDir, 'stub-shell-opt-out.sh');
    await writeFile(
      stubShell,
      [
        '#!/bin/sh',
        `echo ran > '${marker}'`,
        `echo 'PATH=${extraDir}:/usr/bin:/bin'`,
        "echo 'KUBECONFIG=/login/kube'",
        '',
      ].join('\n'),
    );
    await chmod(stubShell, 0o755);
    process.env['SHELL'] = stubShell;
    process.env['OMNICODE_INHERIT_LOGIN_ENV'] = '0';
    process.env['KUBECONFIG'] = '/launch/kube';

    vi.resetModules();
    const { applyLoginShellPathFromNode } = await import('@hilbras/omnicode-base/execEnv/loginShellPath');
    await applyLoginShellPathFromNode();

    expect(process.env['PATH']).toBe(originalPath);
    expect(process.env['KUBECONFIG']).toBe('/launch/kube');
    await expect(readFile(marker, 'utf8')).rejects.toThrow();
  });
});

function restoreEnv(key: string, value: string | undefined): void {
  if (value === undefined) {
    delete process.env[key];
  } else {
    process.env[key] = value;
  }
}
