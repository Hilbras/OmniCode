import type { PermissionPolicy, PermissionPolicyResult } from '#/agent/permissionPolicy/types';
import { matchPermissionRule } from '#/agent/permissionRules/matchesRule';
import { IAgentPermissionRulesService } from '#/agent/permissionRules/permissionRules';
import type { ResolvedToolExecutionHookContext } from '#/agent/toolExecutor/toolHooks';

// RequestPermissions decides which rules the session may add. Replaying a
// session approval for it would auto-approve every later call and its unseen
// grants, so each call must reach the approval prompt again.
const SESSION_APPROVAL_EXEMPT_TOOLS = new Set(['RequestPermissions']);

export class SessionApprovalHistoryPermissionPolicyService implements PermissionPolicy {
  readonly name = 'session-approval-history';

  constructor(
    @IAgentPermissionRulesService private readonly rulesService: IAgentPermissionRulesService,
  ) {}

  evaluate(context: ResolvedToolExecutionHookContext): PermissionPolicyResult | undefined {
    if (SESSION_APPROVAL_EXEMPT_TOOLS.has(context.toolCall.name)) return undefined;
    for (const pattern of this.rulesService.sessionApprovalRulePatterns) {
      const match = matchPermissionRule({
        rule: {
          decision: 'allow',
          scope: 'session-runtime',
          pattern,
          reason: 'approve for session',
        },
        toolName: context.toolCall.name,
        execution: context.execution,
      });
      if (match !== undefined) {
        return {
          kind: 'approve',
          reason: {
            has_rule_args: match.hasRuleArgs,
            match_strategy: match.strategy,
          },
        };
      }
    }
    for (const rule of this.rulesService.rules) {
      if (rule.scope !== 'session-runtime' || rule.decision !== 'allow') continue;
      const match = matchPermissionRule({
        rule,
        toolName: context.toolCall.name,
        execution: context.execution,
        args: context.args,
        accesses: context.execution.accesses,
      });
      if (match !== undefined) {
        return {
          kind: 'approve',
          reason: {
            has_rule_args: match.hasRuleArgs,
            match_strategy: match.strategy,
          },
        };
      }
    }
    return undefined;
  }
}
