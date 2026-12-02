import { canonicalCommandTokens } from '../commandCanonicalization';

/**
 * Narrowest allow-rule suggestion for an approved command.
 *
 * Derivation follows the minimum-scope principle (the qwen
 * `extractCommandRules` reference): preserve the root command plus its known
 * subcommand, replace the arguments with a wildcard. In this tree's exec-policy
 * grammar the wildcard is the argv prefix itself — a rule with prefix
 * `["git","log"]` matches any `git log …` invocation — so the suggestion is the
 * leading command words and the preview is what an "always allow" will
 * actually persist.
 *
 * Fail-closed in two ways. Anything the canonicalizer refuses (shell
 * metacharacters, opaque commands) yields no suggestion, and the approval
 * falls back to the exact-command rule. So does a restricted root: a shell, a
 * destructive filesystem or permission command, a signal/process or
 * system-power command, or a wrapper that runs another command. A wildcard
 * under `rm`, `sudo`, or `env` would persist far more than the approved
 * invocation, so those roots never get one. A small table of value-taking
 * options keeps a root option from being mistaken for the subcommand
 * (`git -C /repo log` → `git log *`); that table only changes which word is
 * read as the subcommand, never how broad the prefix is. The subcommand table
 * is data, deliberately small: a missing root only makes the suggestion
 * narrower (root-only), never broader.
 */

interface SubcommandTables {
  readonly roots: Readonly<Record<string, ReadonlySet<string>>>;
  /** Second-level words: `docker compose <sub>`. */
  readonly nested: Readonly<Record<string, ReadonlySet<string>>>;
}

const KNOWN_SUBCOMMANDS: SubcommandTables = {
  roots: {
    git: new Set([
      'add', 'am', 'archive', 'bisect', 'blame', 'branch', 'bundle', 'cat-file',
      'checkout', 'cherry-pick', 'clean', 'clone', 'commit', 'config', 'describe',
      'diff', 'fetch', 'format-patch', 'gc', 'grep', 'init', 'log', 'ls-files',
      'ls-remote', 'merge', 'mv', 'notes', 'pull', 'push', 'range-diff', 'rebase',
      'reflog', 'remote', 'reset', 'restore', 'revert', 'rev-parse', 'rm',
      'shortlog', 'show', 'stash', 'status', 'submodule', 'switch', 'tag',
      'worktree',
    ]),
    npm: new Set([
      'access', 'audit', 'bugs', 'cache', 'ci', 'create', 'diff', 'dist-tag',
      'docs', 'doctor', 'exec', 'explain', 'explore', 'find-dupes', 'fund',
      'help', 'init', 'install', 'link', 'login', 'logout', 'ls', 'outdated',
      'owner', 'pack', 'ping', 'prefix', 'profile', 'prune', 'publish', 'rebuild',
      'repo', 'restart', 'root', 'run', 'run-script', 'search', 'shrinkwrap',
      'star', 'stars', 'start', 'stop', 'team', 'test', 'token', 'uninstall',
      'unpublish', 'update', 'version', 'view', 'whoami',
    ]),
    pnpm: new Set([
      'add', 'approve-builds', 'audit', 'build', 'catalog', 'config', 'deploy',
      'diff', 'dlx', 'env', 'exec', 'fetch', 'find', 'format', 'generate-lockfile',
      'help', 'import', 'init', 'install', 'link', 'list', 'login', 'logout',
      'ls', 'outdated', 'pack', 'patch', 'prune', 'publish', 'rebuild', 'remove',
      'repair', 'repo', 'restart', 'root', 'run', 'setup', 'store', 'test',
      'unlink', 'update', 'version', 'why',
    ]),
    yarn: new Set([
      'add', 'audit', 'autoclean', 'bin', 'cache', 'check', 'config', 'constraints',
      'create', 'dedupe', 'dlx', 'exec', 'explain', 'generate-lock-entry', 'help',
      'info', 'init', 'install', 'link', 'link-binaries', 'list', 'login',
      'logout', 'npm', 'outdated', 'pack', 'patch-commit', 'plugin', 'rebuild',
      'remove', 'run', 'set', 'solutions', 'test', 'unlink', 'unplug', 'up',
      'upgrade', 'version', 'why', 'workspace',
    ]),
    docker: new Set([
      'attach', 'build', 'commit', 'compose', 'container', 'context', 'cp',
      'create', 'diff', 'events', 'exec', 'export', 'history', 'image', 'images',
      'import', 'info', 'inspect', 'kill', 'load', 'login', 'logout', 'logs',
      'manifest', 'network', 'node', 'pause', 'plugin', 'port', 'ps', 'pull',
      'push', 'rename', 'restart', 'rm', 'rmi', 'run', 'save', 'search', 'secret',
      'service', 'stack', 'start', 'stats', 'stop', 'swarm', 'system', 'tag',
      'top', 'unpause', 'update', 'version', 'volume', 'wait',
    ]),
    cargo: new Set([
      'add', 'bench', 'build', 'check', 'clean', 'doc', 'fetch', 'fix', 'fmt',
      'generate-lockfile', 'init', 'install', 'login', 'logout', 'metadata',
      'new', 'owner', 'package', 'publish', 'report', 'run', 'rustc', 'rustdoc',
      'search', 'test', 'tree', 'uninstall', 'update', 'vendor', 'verify-project',
      'version', 'yank',
    ]),
    kubectl: new Set([
      'annotate', 'api-resources', 'api-versions', 'apply', 'attach', 'auth',
      'autoscale', 'certificate', 'cluster-info', 'completion', 'config',
      'cordon', 'cp', 'create', 'debug', 'delete', 'describe', 'diff', 'drain',
      'edit', 'events', 'exec', 'explain', 'expose', 'get', 'help', 'kustomize',
      'label', 'logs', 'options', 'patch', 'plugin', 'port-forward', 'proxy',
      'replace', 'rollout', 'run', 'scale', 'set', 'taint', 'top', 'uncordon',
      'version', 'wait',
    ]),
    gh: new Set([
      'browse', 'codespace', 'gist', 'issue', 'org', 'pr', 'project', 'release',
      'repo', 'run', 'search', 'secret', 'ssh-key', 'status', 'workflow',
    ]),
    go: new Set([
      'build', 'clean', 'doc', 'env', 'fix', 'fmt', 'generate', 'get', 'install',
      'list', 'mod', 'run', 'test', 'tool', 'version', 'vet', 'work',
    ]),
    pip: new Set([
      'cache', 'check', 'completion', 'config', 'debug', 'download', 'freeze',
      'hash', 'help', 'index', 'init', 'install', 'list', 'local', 'search',
      'show', 'uninstall', 'upgrade',
    ]),
    uv: new Set([
      'add', 'build', 'cache', 'clean', 'export', 'help', 'init', 'install',
      'lock', 'pip', 'publish', 'python', 'remove', 'run', 'self', 'sync',
      'tool', 'tree', 'uninstall', 'update', 'upgrade', 'venv', 'workspace',
    ]),
  },
  nested: {
    compose: new Set([
      'build', 'config', 'create', 'down', 'events', 'exec', 'images', 'kill',
      'logs', 'ls', 'pause', 'port', 'ps', 'pull', 'push', 'restart', 'rm',
      'run', 'start', 'stop', 'top', 'unpause', 'up', 'version',
    ]),
  },
};

/**
 * Roots whose argv suffix must never become a wildcard rule. Shells and the
 * wrapper set below run an arbitrary command taken from their arguments; the
 * destructive, signal/process, and system-power commands are listed because a
 * wildcard under them would authorize far more than the one approved
 * invocation. Matching is case-insensitive so `RM` cannot bypass it.
 */
const RESTRICTED_ROOTS: ReadonlySet<string> = new Set([
  'bash', 'dash', 'sh', 'zsh', 'cmd', 'powershell', 'pwsh',
  'rm', 'chmod', 'chown', 'dd', 'mount', 'umount',
  'kill', 'killall', 'killall5', 'pkill', 'skill',
  'shutdown', 'reboot', 'halt', 'poweroff',
]);

const WRAPPER_ROOTS: ReadonlySet<string> = new Set([
  'sudo', 'doas', 'env', 'command', 'exec', 'nohup', 'builtin', 'nice',
  'xargs', 'time', 'watch', 'setsid', 'stdbuf',
]);

/**
 * True for a root command that must not receive a wildcard allow rule. Shared
 * with the writer, which re-checks display-sourced suggestions.
 */
export function isRestrictedAllowRoot(root: string): boolean {
  const normalized = root.toLowerCase();
  return RESTRICTED_ROOTS.has(normalized) || WRAPPER_ROOTS.has(normalized);
}

/**
 * Root options that consume the following token as their value. Only the
 * walk to the subcommand uses this table: it stops `git -C /repo log` from
 * reading `/repo` as the subcommand. A flag written as `--flag=value` is
 * self-contained and needs no entry here, and an unlisted flag is assumed to
 * carry no separate value, which can only make the suggestion narrower.
 */
const VALUE_TAKING_FLAGS: Readonly<Record<string, ReadonlySet<string>>> = {
  git: new Set(['-C', '-c', '--git-dir', '--work-tree', '--namespace']),
  npm: new Set([
    '--registry', '--prefix', '--userconfig', '--cache', '--globalconfig',
    '--loglevel', '--proxy', '--https-proxy', '--workspace', '-w',
  ]),
  pnpm: new Set([
    '-C', '--dir', '--filter', '-F', '--config-dir', '--store-dir',
    '--virtual-store-dir', '--registry', '--reporter', '--userconfig',
  ]),
  yarn: new Set(['--cwd', '--cache-folder', '--mutex', '--registry', '--network-timeout', '--use-yarnrc']),
  docker: new Set([
    '-H', '--host', '--context', '-c', '--config', '-l', '--log-level',
    '--tlscacert', '--tlscert', '--tlskey',
  ]),
  cargo: new Set(['--manifest-path', '-Z', '--config', '--target-dir', '--color', '-j', '--jobs', '--profile']),
  kubectl: new Set([
    '--kubeconfig', '--context', '--namespace', '-n', '--cluster', '--user',
    '--server', '-v', '--request-timeout', '--as', '--as-group', '--token',
  ]),
  gh: new Set(['--repo', '-R', '--hostname']),
  go: new Set(['-C', '-o', '-mod', '-modfile', '-p', '-tags', '-ldflags', '-gcflags']),
  pip: new Set([
    '-r', '--requirement', '-i', '--index-url', '--extra-index-url', '-t',
    '--target', '--cache-dir', '--proxy', '--cert', '--client-cert',
    '--trusted-host', '--log', '-c', '--constraint',
  ]),
  uv: new Set([
    '--directory', '--project', '--cache-dir', '--config-file', '--color',
    '--python', '-p', '--index-url', '--extra-index-url',
  ]),
};

const NO_VALUE_FLAGS: ReadonlySet<string> = new Set();

export interface SuggestedAllowRule {
  /** The argv prefix an "always allow" persists. */
  readonly prefix: readonly string[];
  /** Preview form for approval UIs: `git log *`. */
  readonly display: string;
}

/** A token usable as a command word in a prefix rule: no flags, paths, or assignments. */
function isCommandWord(token: string): boolean {
  return /^[a-zA-Z][a-zA-Z0-9_-]*$/.test(token);
}

/** Own-property lookup so a command named like `constructor` cannot hit the prototype. */
function tableEntry<T>(table: Readonly<Record<string, T>>, key: string): T | undefined {
  return Object.hasOwn(table, key) ? table[key] : undefined;
}

export function suggestAllowRule(command: string): SuggestedAllowRule | undefined {
  const tokens = canonicalCommandTokens(command);
  if (tokens === undefined || tokens.length === 0) return undefined;
  const root = tokens[0]!;
  if (!isCommandWord(root) || isRestrictedAllowRoot(root)) return undefined;

  const prefix: string[] = [root];

  // Skip leading global flags (git --no-pager log), including an option and
  // its value (git -C /repo log), to find the subcommand.
  const valueFlags = tableEntry(VALUE_TAKING_FLAGS, root.toLowerCase()) ?? NO_VALUE_FLAGS;
  let index = 1;
  while (index < tokens.length && tokens[index]!.startsWith('-')) {
    const flag = tokens[index]!;
    const takesFollowingValue = !flag.includes('=') && valueFlags.has(flag);
    index += takesFollowingValue ? 2 : 1;
  }
  const subcommandRoot = tableEntry(KNOWN_SUBCOMMANDS.roots, root);
  const candidate = index < tokens.length ? tokens[index]!.toLowerCase() : undefined;
  if (subcommandRoot !== undefined && candidate !== undefined && subcommandRoot.has(candidate)) {
    prefix.push(tokens[index]!);
    if (root === 'docker' && candidate === 'compose' && index + 1 < tokens.length) {
      const nested = tokens[index + 1]!.toLowerCase();
      if (KNOWN_SUBCOMMANDS.nested['compose']?.has(nested)) {
        prefix.push(tokens[index + 1]!);
      }
    }
  }

  const display = prefix.join(' ') + (tokens.length > prefix.length ? ' *' : '');
  return { prefix, display };
}
