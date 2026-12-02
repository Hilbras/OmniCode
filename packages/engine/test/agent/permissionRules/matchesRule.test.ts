import { describe, expect, it } from 'vitest';

import { matchPermissionRule, parsePattern } from '#/agent/permissionRules/matchesRule';
import type { PermissionRule } from '#/agent/permissionRules/permissionRules';
import { matchesCommandRule } from '#/tool/commandRuleMatch';
import type { ToolRuleDecision } from '#/tool/toolContract';

function rule(pattern: string): PermissionRule {
  return { decision: 'allow', scope: 'user', pattern };
}

describe('typed permission patterns', () => {
  it('parses command, path, domain, and literal specifiers', () => {
    expect(parsePattern('Bash(command:git status*)')).toMatchObject({
      toolName: 'Bash',
      argPattern: 'git status*',
      specifierKind: 'command',
    });
    expect(parsePattern('Edit(path:src/**)')).toMatchObject({
      toolName: 'Edit',
      argPattern: 'src/**',
      specifierKind: 'path',
    });
    expect(parsePattern('WebFetch(domain:example.com)')).toMatchObject({
      toolName: 'WebFetch',
      argPattern: 'example.com',
      specifierKind: 'domain',
    });
    expect(parsePattern('Bash(git status)')).toEqual({
      toolName: 'Bash',
      argPattern: 'git status',
    });
  });

  it('matches a command specifier against the Bash command', () => {
    const input = { rule: rule('Bash(command:git status*)'), toolName: 'Bash', execution: {} };
    expect(matchPermissionRule({ ...input, args: { command: 'git status --short' } })?.strategy).toBe(
      'specifier_command',
    );
    expect(matchPermissionRule({ ...input, args: { command: 'rm -rf /' } })).toBeUndefined();
  });

  it('matches a path specifier against declared file accesses', () => {
    const input = { rule: rule('Edit(path:src/**)'), toolName: 'Edit', execution: {} };
    expect(
      matchPermissionRule({
        ...input,
        accesses: [{ kind: 'file', operation: 'write', path: '/workspace/src/a.ts' }],
      })?.strategy,
    ).toBe('specifier_path');
    expect(
      matchPermissionRule({
        ...input,
        accesses: [{ kind: 'file', operation: 'write', path: '/workspace/docs/a.md' }],
      }),
    ).toBeUndefined();
  });

  it('matches path specifiers case-sensitively on posix and case-insensitively on win32', () => {
    const posixRule = rule('Write(path:/workspace/src/a.ts)');
    const fileAccess = (path: string) => [{ kind: 'file' as const, operation: 'write' as const, path }];
    expect(
      matchPermissionRule({
        rule: posixRule,
        toolName: 'Write',
        execution: {},
        accesses: fileAccess('/workspace/src/a.ts'),
      })?.strategy,
    ).toBe('specifier_path');
    expect(
      matchPermissionRule({
        rule: posixRule,
        toolName: 'Write',
        execution: {},
        accesses: fileAccess('/workspace/SRC/a.ts'),
      }),
    ).toBeUndefined();

    const win32Rule = rule('Write(path:C:\\ws\\src\\a.ts)');
    expect(
      matchPermissionRule({
        rule: win32Rule,
        toolName: 'Write',
        execution: {},
        accesses: fileAccess('C:\\ws\\SRC\\a.ts'),
      })?.strategy,
    ).toBe('specifier_path');
  });

  it('matches a domain specifier against URLs in the arguments', () => {
    const input = { rule: rule('WebFetch(domain:example.com)'), toolName: 'WebFetch', execution: {} };
    expect(matchPermissionRule({ ...input, args: { url: 'https://example.com/page' } })?.strategy).toBe(
      'specifier_domain',
    );
    expect(matchPermissionRule({ ...input, args: { url: 'https://evil.com/page' } })).toBeUndefined();
  });

  it('keeps the tool-specific matcher for unsuffixed patterns', () => {
    const decisions: string[] = [];
    const match = matchPermissionRule({
      rule: rule('Bash(git *)'),
      toolName: 'Bash',
      execution: {
        matchesRule: (value, decision) => {
          decisions.push(decision);
          return value === 'git *';
        },
      },
      args: { command: 'git status' },
    });
    expect(match?.strategy).toBe('matches_rule');
    expect(decisions).toEqual(['allow']);
  });

  it('forwards the rule decision to a command specifier matcher', () => {
    const seen: [string, string][] = [];
    const match = matchPermissionRule({
      rule: { decision: 'deny', scope: 'user', pattern: 'Bash(command:rm -rf*)' },
      toolName: 'Bash',
      execution: {
        matchesRule: (value, decision) => {
          seen.push([value, decision]);
          return decision === 'deny' && value === 'rm -rf*';
        },
      },
      args: { command: 'git status; rm -rf /' },
    });
    expect(match?.strategy).toBe('specifier_command');
    expect(seen).toEqual([['rm -rf*', 'deny']]);
  });

  it('applies the decision-aware command matcher to command specifiers', () => {
    const command = 'git status; rm -rf /';
    const execution = {
      matchesRule: (ruleArgs: string, decision: ToolRuleDecision) =>
        matchesCommandRule(ruleArgs, command, decision),
    };
    const deny: PermissionRule = { decision: 'deny', scope: 'user', pattern: 'Bash(command:rm -rf*)' };
    expect(
      matchPermissionRule({ rule: deny, toolName: 'Bash', execution, args: { command } }),
    ).toBeDefined();
    expect(
      matchPermissionRule({
        rule: rule('Bash(command:rm*)'),
        toolName: 'Bash',
        execution,
        args: { command },
      }),
    ).toBeUndefined();
  });

  it('applies a deny rule across the write-tool family', () => {
    const denyEdit: PermissionRule = { decision: 'deny', scope: 'user', pattern: 'Edit(path:secrets/**)' };
    const secrets = [{ kind: 'file' as const, operation: 'write' as const, path: '/workspace/secrets/key.ts' }];
    expect(
      matchPermissionRule({ rule: denyEdit, toolName: 'Write', execution: {}, accesses: secrets })?.strategy,
    ).toBe('specifier_path');
    expect(
      matchPermissionRule({
        rule: denyEdit,
        toolName: 'Write',
        execution: {},
        accesses: [{ kind: 'file', operation: 'write', path: '/workspace/src/a.ts' }],
      }),
    ).toBeUndefined();
    expect(
      matchPermissionRule({
        rule: { decision: 'deny', scope: 'user', pattern: 'Write' },
        toolName: 'Edit',
        execution: {},
      })?.strategy,
    ).toBe('tool_name_only');
  });

  it('keeps allow rules exact so an Edit allow does not grant Write', () => {
    expect(
      matchPermissionRule({
        rule: rule('Edit(path:secrets/**)'),
        toolName: 'Write',
        execution: {},
        accesses: [{ kind: 'file', operation: 'write', path: '/workspace/secrets/key.ts' }],
      }),
    ).toBeUndefined();
  });

  it('honours a wildcard tool and rejects a different tool', () => {
    const wildcard = rule('*(path:src/**)');
    const accesses = [{ kind: 'file' as const, operation: 'read' as const, path: '/ws/src/a.ts' }];
    expect(matchPermissionRule({ rule: wildcard, toolName: 'Read', execution: {}, accesses })).toBeDefined();
    const named = rule('Edit(path:src/**)');
    expect(matchPermissionRule({ rule: named, toolName: 'Read', execution: {}, accesses })).toBeUndefined();
  });
});
