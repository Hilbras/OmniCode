import picomatch from 'picomatch';

import { canonicalCommandTokens } from '#/agent/permissionPolicy/commandCanonicalization';
import type { ToolRuleDecision } from './toolContract';

const LINE_BREAK = /[\r\n]/u;
const SHELL_METACHARACTER = /[;&|()<>`$\r\n]+/u;
const WHITESPACE = /\s+/u;
const QUOTE_AT_START = /^['"]/u;
const QUOTE_AT_END = /['"]$/u;
const ENV_ASSIGNMENT = /^[A-Za-z_][A-Za-z0-9_]*=/u;
const WRAPPER_COMMANDS = new Set(['sudo', 'env', 'command', 'nohup', 'time', 'nice']);
const WRAPPER_VALUE_FLAGS = new Set([
  '-n',
  '-u',
  '-g',
  '-p',
  '-C',
  '-U',
  '-r',
  '-t',
  '--adjustment',
  '--user',
  '--group',
]);

export function matchesCommandRule(
  ruleArgs: string,
  command: string,
  decision: ToolRuleDecision = 'allow',
): boolean {
  if (ruleArgs.length === 0) return true;
  const candidates = decision === 'allow' ? allowCandidates(command) : strictCandidates(command);
  return matchesAnyCandidate(ruleArgs, candidates);
}

function allowCandidates(command: string): string[] {
  if (LINE_BREAK.test(command)) return [];
  const tokens = canonicalCommandTokens(command);
  if (tokens === undefined || tokens.length === 0) return [];
  return unique([command.trim(), tokens.join(' ')]);
}

function strictCandidates(command: string): string[] {
  const candidates = new Set<string>();
  addInvocationVariants(command, candidates);
  for (const segment of command.split(SHELL_METACHARACTER)) {
    const stripped = stripQuoteCharacters(segment);
    if (stripped.length === 0) continue;
    candidates.add(stripped);
    addInvocationVariants(stripped, candidates);
  }
  return Array.from(candidates);
}

function addInvocationVariants(subject: string, candidates: Set<string>): void {
  const trimmed = subject.trim();
  if (trimmed.length === 0) return;
  candidates.add(trimmed);
  const tokens = canonicalCommandTokens(trimmed) ?? naiveTokens(trimmed);
  if (tokens === undefined || tokens.length === 0) return;
  let current = tokens;
  for (let depth = 0; depth < 4; depth += 1) {
    addTokenVariants(current, candidates);
    const stripped = stripWrapperPrefix(current);
    if (stripped === undefined) break;
    current = stripped;
  }
}

function addTokenVariants(tokens: readonly string[], candidates: Set<string>): void {
  candidates.add(tokens.join(' '));
  const executable = tokens[0];
  if (executable === undefined) return;
  const basename = executableBasename(executable);
  if (basename === executable) return;
  candidates.add([basename, ...tokens.slice(1)].join(' '));
}

function stripWrapperPrefix(tokens: readonly string[]): string[] | undefined {
  const executable = tokens[0];
  if (executable === undefined || !WRAPPER_COMMANDS.has(executableBasename(executable))) {
    return undefined;
  }
  let index = 1;
  while (index < tokens.length) {
    const token = tokens[index]!;
    if (ENV_ASSIGNMENT.test(token)) {
      index += 1;
      continue;
    }
    if (token.startsWith('-')) {
      index += 1;
      if (WRAPPER_VALUE_FLAGS.has(token) && index < tokens.length) index += 1;
      continue;
    }
    break;
  }
  return index < tokens.length ? tokens.slice(index) : undefined;
}

function executableBasename(token: string): string {
  const index = Math.max(token.lastIndexOf('/'), token.lastIndexOf('\\'));
  return index === -1 ? token : token.slice(index + 1);
}

function naiveTokens(subject: string): string[] {
  const trimmed = subject.trim();
  return trimmed.length === 0 ? [] : trimmed.split(WHITESPACE);
}

function stripQuoteCharacters(subject: string): string {
  let result = subject.trim();
  while (result.length > 0 && QUOTE_AT_START.test(result)) result = result.slice(1).trimStart();
  while (result.length > 0 && QUOTE_AT_END.test(result)) result = result.slice(0, -1).trimEnd();
  return result;
}

function unique(values: readonly string[]): string[] {
  return Array.from(new Set(values));
}

function matchesAnyCandidate(ruleArgs: string, candidates: readonly string[]): boolean {
  const negated = ruleArgs.startsWith('!');
  const pattern = negated ? ruleArgs.slice(1) : ruleArgs;
  const hit = candidates.some((candidate) => matchCommandGlob(candidate, pattern));
  return negated ? !hit : hit;
}

function matchCommandGlob(value: string, pattern: string): boolean {
  const normalizedValue = value.startsWith('./') ? value.slice(2) : value;
  const normalizedPattern = pattern.startsWith('./') ? pattern.slice(2) : pattern;
  return picomatch.isMatch(normalizedValue, normalizedPattern, { bash: true });
}
