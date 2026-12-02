import { LifecycleScope } from '#/app/scopes';

import { ScopeActivation, registerScopedService } from '@hilbras/omnicode-base/di/scope';
import { Service } from '@hilbras/omnicode-base/di/service';

import { IAgentScopeContext } from '#/agent/scopeContext/scopeContext';
import { IAgentStateService } from '#/agent/state/agentState';
import { IConfigService } from '#/app/config/config';
import { IEventDispatcher } from '#/state/eventDispatcher';
import { PERMISSION_SECTION, type PermissionConfig } from './configSection';
import {
  IAgentPermissionRulesService,
  type PermissionApprovalResultRecord,
  type PermissionRule,
} from './permissionRules';
import {
  PermissionRecordApprovalResult,
  PermissionRulesAdd,
  permissionRulesKey,
} from './permissionRulesOps';

export class AgentPermissionRulesService extends Service implements IAgentPermissionRulesService {
  declare readonly _serviceBrand: undefined;

  constructor(
    @IEventDispatcher private readonly dispatcher: IEventDispatcher,
    @IConfigService private readonly configService: IConfigService,
    @IAgentScopeContext private readonly scopeContext: IAgentScopeContext,
    @IAgentStateService private readonly agentState: IAgentStateService,
  ) {
    super();
    this.agentState.contributeState(permissionRulesKey);
    this._register(
      this.dispatcher.hooks.onDidRestore.register('permission-rules', async (_ctx, next) => {
        this.seedConfiguredRules();
        await next();
      }),
    );
  }

  get rules(): readonly PermissionRule[] {
    return [...this.agentState.get(permissionRulesKey).rules];
  }

  get sessionApprovalRulePatterns(): readonly string[] {
    return [...this.agentState.get(permissionRulesKey).sessionApprovalRulePatterns];
  }

  addRules(rules: readonly PermissionRule[]): void {
    if (rules.length === 0) return;
    void this.dispatcher.dispatch(
      new PermissionRulesAdd({ agentId: this.scopeContext.agentId, rules: [...rules] }),
    );
  }

  recordApprovalResult(record: PermissionApprovalResultRecord): void {
    void this.dispatcher.dispatch(
      new PermissionRecordApprovalResult({
        ...record,
        agentId: this.scopeContext.agentId,
      }),
    );
  }

  private seedConfiguredRules(): void {
    const configured = this.configService.get<PermissionConfig | undefined>(
      PERMISSION_SECTION,
    )?.rules;
    if (configured === undefined || configured.length === 0) return;
    const seen = new Set(this.rules.map(permissionRuleKey));
    const missing: PermissionRule[] = [];
    for (const rule of configured) {
      const key = permissionRuleKey(rule);
      if (seen.has(key)) continue;
      seen.add(key);
      missing.push(rule);
    }
    this.addRules(missing);
  }
}

function permissionRuleKey(rule: PermissionRule): string {
  return `${rule.decision}\u0000${rule.scope}\u0000${rule.pattern}`;
}

registerScopedService(
  LifecycleScope.Agent,
  IAgentPermissionRulesService,
  AgentPermissionRulesService,
  ScopeActivation.OnScopeCreated,
  'permissionRules',
);
