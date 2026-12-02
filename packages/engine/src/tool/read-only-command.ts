import type { BashSyntaxNode, IBashParserService } from '#/app/bashParser/bashParser';
import type { ToolAccesses, ToolResourceAccess } from '#/tool/toolContract';

/** Tools whose execution cannot observe or mutate workspace state beyond reads. */
export const READ_ONLY_TOOL_NAMES: ReadonlySet<string> = new Set<string>([
  'Read',
  'Grep',
  'Glob',
  'ReadMediaFile',
  'TaskList',
  'TaskOutput',
  'CronList',
  'Lsp',
  'WorktreeList',
  'TaskBoardList',
  'TeamList',
  'memory_search',
]);

export const READ_ONLY_BASH_COMMANDS: ReadonlySet<string> = new Set<string>([
  'ls',
  'cat',
  'grep',
  'find',
  'pwd',
  'which',
  'head',
  'tail',
  'wc',
  'stat',
  'file',
  'du',
  'df',
  'tree',
  'sort',
  'uniq',
  'cut',
  'tr',
  'echo',
  'printf',
  'git',
]);

const LAUNCH_WRAPPERS = new Set<string>(['env', 'command', 'exec', 'nohup', 'builtin', 'nice']);
const PRIVILEGE_WRAPPERS = new Set<string>(['sudo', 'doas']);
const LAUNCH_VALUE_OPTIONS = new Set<string>([
  '-u',
  '--unset',
  '-C',
  '--chdir',
  '-S',
  '--split-string',
  '-a',
  '-n',
  '--adjustment',
]);
const PRIVILEGE_VALUE_OPTIONS = new Set<string>(['-u', '--user', '-g', '--group']);

const READ_ONLY_GIT_SUBCOMMANDS = new Set<string>([
  'status',
  'diff',
  'log',
  'show',
  'rev-parse',
  'ls-files',
  'blame',
  'grep',
  'describe',
]);

export function isReadOnlyToolName(name: string): boolean {
  return READ_ONLY_TOOL_NAMES.has(name);
}

function isReadOperation(access: ToolResourceAccess): boolean {
  return access.kind === 'file' && (access.operation === 'read' || access.operation === 'search');
}

/**
 * True when a call cannot mutate anything the scheduler serializes: either the
 * tool is a known read-only tool, or every declared access is a plain read or
 * search. Tools that declare no accesses are classified by name only, so an
 * unknown tool is never treated as safe to overlap.
 */
export function isReadOnlyToolCall(name: string, accesses: ToolAccesses): boolean {
  if (isReadOnlyToolName(name)) return true;
  return accesses.length > 0 && accesses.every(isReadOperation);
}

function bashCommandText(args: unknown): string | undefined {
  if (typeof args !== 'object' || args === null) return undefined;
  const command = (args as { readonly command?: unknown }).command;
  return typeof command === 'string' ? command : undefined;
}

function commandName(node: BashSyntaxNode): string | undefined {
  const nameNode = node.children.find((child) => child.type === 'command_name');
  const nameWord = nameNode?.children.find((child) => child.isNamed);
  return nameWord?.text.replace(/^['"]|['"]$/g, '');
}

function normalizeCommandName(name: string): string {
  return name.split(/[\\/]/).pop()?.toLowerCase() ?? name.toLowerCase();
}

function dropLeadingOptions(args: readonly string[], valueOptions: ReadonlySet<string>): readonly string[] {
  let i = 0;
  while (i < args.length) {
    const arg = args[i]!;
    if (arg === '--') {
      i += 1;
      break;
    }
    if (!arg.startsWith('-')) break;
    if (valueOptions.has(arg) && i + 1 < args.length) {
      i += 2;
      continue;
    }
    const valueOption = [...valueOptions].find((option) => arg.startsWith(`${option}=`));
    if (valueOption) {
      i += 1;
      continue;
    }
    i += 1;
  }
  return args.slice(i);
}

function collectCommandNodes(node: BashSyntaxNode, out: BashSyntaxNode[]): void {
  if (node.type === 'command') out.push(node);
  for (const child of node.children) collectCommandNodes(child, out);
}

function invocationFromCommand(command: BashSyntaxNode): { name: string; args: string[] } | undefined {
  const nameIndex = command.children.findIndex((child) => child.type === 'command_name');
  const rawName = commandName(command);
  if (rawName === undefined || rawName.length === 0) return undefined;

  const args: string[] = [];
  for (const child of command.children.slice(nameIndex + 1)) {
    if (child.type === 'variable_assignment' || child.type === 'file_redirect' || child.type === 'heredoc_redirect') continue;
    const value = typeof child.text === 'string' ? child.text.trim() : '';
    if (value.length > 0) args.push(value);
  }

  let name = normalizeCommandName(rawName);
  let rest = args;
  if (PRIVILEGE_WRAPPERS.has(name)) {
    rest = [...dropLeadingOptions(rest, PRIVILEGE_VALUE_OPTIONS)];
    const inner = rest[0];
    if (inner === undefined) return undefined;
    return { name: normalizeCommandName(inner), args: rest.slice(1) };
  }
  if (name === 'env') {
    let i = 0;
    while (i < rest.length && /^[A-Za-z_][A-Za-z0-9_]*=/.test(rest[i]!)) i += 1;
    rest = rest.slice(i);
    if (rest.length === 0) return undefined;
    name = normalizeCommandName(rest[0]!);
    rest = rest.slice(1);
  }
  if (LAUNCH_WRAPPERS.has(name)) {
    if (name === 'command') {
      for (const arg of rest) {
        if (arg === '--') break;
        if (arg === '-') continue;
        if (!arg.startsWith('-')) break;
        if (/[vV]/.test(arg)) return { name: 'command', args: rest };
      }
    }
    rest = [...dropLeadingOptions(rest, LAUNCH_VALUE_OPTIONS)];
    const inner = rest[0];
    if (inner === undefined) return undefined;
    return { name: normalizeCommandName(inner), args: rest.slice(1) };
  }
  return { name, args: rest };
}

const FIND_WRITE_PREDICATE_PREFIXES = ['-exec', '-ok', '-fls', '-fprint'] as const;

function isReadOnlyFindInvocation(args: readonly string[]): boolean {
  return !args.some(
    (arg) => arg === '-delete' || FIND_WRITE_PREDICATE_PREFIXES.some((prefix) => arg.startsWith(prefix)),
  );
}

const SORT_WRITE_OPTIONS = ['--output', '--compress-program'] as const;

function isReadOnlySortInvocation(args: readonly string[]): boolean {
  return !args.some(
    (arg) =>
      (arg.startsWith('-o') && !arg.startsWith('--')) ||
      SORT_WRITE_OPTIONS.some((option) => arg === option || arg.startsWith(`${option}=`)),
  );
}

const UNIQ_VALUE_OPTIONS = new Set<string>([
  '-f',
  '--skip-fields',
  '-s',
  '--skip-chars',
  '-w',
  '--check-chars',
]);

function isReadOnlyUniqInvocation(args: readonly string[]): boolean {
  let operands = 0;
  let optionsEnded = false;
  for (let i = 0; i < args.length; i += 1) {
    const arg = args[i]!;
    if (!optionsEnded && arg === '--') {
      optionsEnded = true;
      continue;
    }
    if (!optionsEnded && arg.startsWith('-') && arg !== '-') {
      if (!UNIQ_VALUE_OPTIONS.has(arg)) continue;
      if (i + 1 >= args.length) return false;
      i += 1;
      continue;
    }
    operands += 1;
  }
  return operands < 2;
}

function isShortOptionClusterContaining(arg: string, letter: string): boolean {
  return arg.startsWith('-') && !arg.startsWith('--') && arg.includes(letter);
}

function isReadOnlyTreeInvocation(args: readonly string[]): boolean {
  return !args.some(
    (arg) => arg === '--output' || arg.startsWith('--output=') || isShortOptionClusterContaining(arg, 'o'),
  );
}

function isReadOnlyFileInvocation(args: readonly string[]): boolean {
  return !args.some((arg) => arg === '--compile' || isShortOptionClusterContaining(arg, 'C'));
}

const GIT_GLOBAL_FLAGS = new Set<string>(['--no-pager', '--no-ext-diff']);
const GIT_GLOBAL_DENIED_SHORT_OPTIONS = ['-c', '-C'] as const;
const GIT_GLOBAL_DENIED_LONG_OPTIONS = new Set<string>([
  '--config-env',
  '--exec-path',
  '--git-dir',
  '--work-tree',
]);

function isDeniedGitGlobalOption(arg: string): boolean {
  if (GIT_GLOBAL_DENIED_SHORT_OPTIONS.some((option) => arg.startsWith(option))) return true;
  for (const option of GIT_GLOBAL_DENIED_LONG_OPTIONS) {
    if (arg === option || arg.startsWith(`${option}=`)) return true;
  }
  return false;
}

function isDeniedGitSubcommandOption(subcommand: string, arg: string): boolean {
  if (arg === '--output' || arg.startsWith('--output=')) return true;
  if (arg === '--open-files-in-pager' || arg.startsWith('--open-files-in-pager=')) return true;
  return subcommand === 'grep' && arg.startsWith('-O');
}

function isReadOnlyGitInvocation(args: readonly string[]): boolean {
  let i = 0;
  while (i < args.length) {
    const arg = args[i]!;
    if (arg === '--') {
      i += 1;
      break;
    }
    if (!arg.startsWith('-')) break;
    if (isDeniedGitGlobalOption(arg)) return false;
    if (!GIT_GLOBAL_FLAGS.has(arg)) return false;
    i += 1;
  }
  const subcommand = args[i];
  if (subcommand === undefined) return true;
  if (!READ_ONLY_GIT_SUBCOMMANDS.has(subcommand)) return false;
  return !args.slice(i + 1).some((arg) => isDeniedGitSubcommandOption(subcommand, arg));
}

/**
 * Verbs that read only while their arguments cannot write an output file or
 * spawn a program; a bare verb-name check is not enough for them.
 */
function isReadOnlyInvocation(name: string, args: readonly string[]): boolean {
  if (name === 'find') return isReadOnlyFindInvocation(args);
  if (name === 'sort') return isReadOnlySortInvocation(args);
  if (name === 'uniq') return isReadOnlyUniqInvocation(args);
  if (name === 'tree') return isReadOnlyTreeInvocation(args);
  if (name === 'file') return isReadOnlyFileInvocation(args);
  if (name === 'git') return isReadOnlyGitInvocation(args);
  return true;
}

/**
 * Classifies a `Bash` call by parsing it and requiring every command in the
 * pipeline to be a known read-only verb with no redirection. Parse failures,
 * oversized scripts, and redirects all fail closed.
 */
export function isReadOnlyBashCommand(args: unknown, parser: IBashParserService): boolean {
  const command = bashCommandText(args);
  if (command === undefined) return false;

  const parsed = parser.parse(command, { timeoutMs: 500, maxNodes: 10_000 });
  if (!parsed.ok || parsed.hasError) return false;

  const commands: BashSyntaxNode[] = [];
  collectCommandNodes(parsed.root, commands);
  if (commands.length === 0) return false;

  let hasRedirect = false;
  const visit = (node: BashSyntaxNode): void => {
    if (node.type.toLowerCase().includes('redirect')) hasRedirect = true;
    for (const child of node.children) visit(child);
  };
  visit(parsed.root);
  if (hasRedirect) return false;
  return commands.every((commandNode) => {
    const invocation = invocationFromCommand(commandNode);
    if (invocation === undefined) return false;
    if (invocation.name === 'command' && invocation.args.some((arg) => arg === '-v' || arg === '-V' || arg === '--version')) {
      return true;
    }
    if (!READ_ONLY_BASH_COMMANDS.has(invocation.name)) return false;
    return isReadOnlyInvocation(invocation.name, invocation.args);
  });
}
