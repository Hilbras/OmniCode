import { userInfo } from 'node:os';

import { execFileText } from './environmentProbe';

export interface LoginShellPathDeps {
  readonly platform: string;
  readonly env: Record<string, string | undefined>;
  readonly userShell: () => string | undefined;
  readonly execFileText: (
    file: string,
    args: readonly string[],
    timeoutMs: number,
  ) => Promise<string | undefined>;
}

const LOGIN_SHELL_ENV_TIMEOUT_MS = 5_000;

const ENV_NAME_PATTERN = /^[A-Za-z_][A-Za-z0-9_]*$/;

const INHERITED_LOGIN_ENV_KEYS: ReadonlySet<string> = new Set([
  'KUBECONFIG',
  'KUBE_CONFIG_PATH',
  'KUBECTL_KUBECONFIG',
  'SSH_AUTH_SOCK',
  'AWS_PROFILE',
  'AWS_REGION',
  'AWS_DEFAULT_REGION',
  'AWS_SDK_LOAD_CONFIG',
  'GOOGLE_APPLICATION_CREDENTIALS',
  'LANG',
  'XDG_CONFIG_HOME',
  'XDG_DATA_HOME',
  'XDG_CACHE_HOME',
  'NPM_CONFIG_USERCONFIG',
  'NPM_CONFIG_PREFIX',
  'PNPM_HOME',
  'NVM_DIR',
  'NVM_CD_FLAGS',
  'VOLTA_HOME',
  'CARGO_HOME',
  'RUSTUP_HOME',
  'GOPATH',
  'GOROOT',
  'JAVA_HOME',
  'VIRTUAL_ENV',
  'CONDA_PREFIX',
  'PYENV_ROOT',
  'PYENV_VERSION',
  'GEM_HOME',
  'GEM_PATH',
]);

const INHERITED_LOGIN_ENV_PREFIXES: readonly string[] = ['LC_', 'FNM_'];

function isInheritedLoginEnvKey(key: string): boolean {
  if (INHERITED_LOGIN_ENV_KEYS.has(key)) return true;
  return INHERITED_LOGIN_ENV_PREFIXES.some((prefix) => key.startsWith(prefix));
}

export async function probeLoginShellEnv(
  deps: LoginShellPathDeps,
): Promise<Record<string, string> | undefined> {
  if (deps.platform === 'win32') return undefined;
  const envShell = deps.env['SHELL']?.trim();
  const shell = envShell === undefined || envShell.length === 0 ? deps.userShell() : envShell;
  if (shell === undefined || shell.length === 0) return undefined;

  const stdout = await deps.execFileText(shell, ['-l', '-c', '/usr/bin/env'], LOGIN_SHELL_ENV_TIMEOUT_MS);
  if (stdout === undefined) return undefined;

  const loginShellEnv: Record<string, string> = {};
  let found = false;
  for (const rawLine of stdout.split('\n')) {
    const line = rawLine.endsWith('\r') ? rawLine.slice(0, -1) : rawLine;
    const separator = line.indexOf('=');
    if (separator <= 0) continue;
    const key = line.slice(0, separator);
    if (!ENV_NAME_PATTERN.test(key)) continue;
    loginShellEnv[key] = line.slice(separator + 1);
    found = true;
  }
  return found ? loginShellEnv : undefined;
}

export async function probeLoginShellPath(deps: LoginShellPathDeps): Promise<string | undefined> {
  const loginShellEnv = await probeLoginShellEnv(deps);
  if (loginShellEnv === undefined) return undefined;
  const path = loginShellEnv['PATH']?.trim();
  if (path === undefined || path.length === 0) return undefined;
  return path;
}

export function mergeLoginShellPath(currentPath: string | undefined, loginShellPath: string): string {
  const current = currentPath ?? '';
  const seen = new Set(current.split(':').filter((entry) => entry.length > 0));
  const additions: string[] = [];
  for (const entry of loginShellPath.split(':')) {
    if (!entry.startsWith('/') || seen.has(entry)) continue;
    seen.add(entry);
    additions.push(entry);
  }
  if (additions.length === 0) return current;
  if (currentPath === undefined) return additions.join(':');
  return `${current}:${additions.join(':')}`;
}

export async function applyLoginShellPath(deps: LoginShellPathDeps): Promise<void> {
  const loginShellEnv = await probeLoginShellEnv(deps);
  if (loginShellEnv === undefined) return;

  const loginShellPath = loginShellEnv['PATH']?.trim();
  if (loginShellPath !== undefined && loginShellPath.length > 0) {
    const currentPath = deps.env['PATH'];
    const merged = mergeLoginShellPath(currentPath, loginShellPath);
    if (merged !== (currentPath ?? '')) deps.env['PATH'] = merged;
  }

  for (const [key, value] of Object.entries(loginShellEnv)) {
    if (key === 'PATH' || value.length === 0 || !isInheritedLoginEnvKey(key)) continue;
    deps.env[key] = value;
  }
}

function userShellFromNode(): string | undefined {
  try {
    const shell = userInfo().shell;
    return shell === null || shell.length === 0 ? undefined : shell;
  } catch {
    return undefined;
  }
}

let appliedLoginShellPath: Promise<void> | undefined;

export function applyLoginShellPathFromNode(): Promise<void> {
  if (process.env['OMNICODE_INHERIT_LOGIN_ENV'] === '0') return Promise.resolve();
  if (appliedLoginShellPath !== undefined) return appliedLoginShellPath;
  appliedLoginShellPath = applyLoginShellPath({
    platform: process.platform,
    env: process.env as Record<string, string | undefined>,
    userShell: userShellFromNode,
    execFileText,
  });
  return appliedLoginShellPath;
}
