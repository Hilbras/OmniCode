export interface ToolDisclosurePolicyInput {
  readonly toolUse: boolean;
  readonly dynamicallyLoadedTools: boolean;
  readonly flagEnabled: boolean;
  readonly hasDeferredTools: boolean;
}

export function toolDisclosureEnabled(input: ToolDisclosurePolicyInput): boolean {
  if (!input.toolUse) return false;
  if (input.hasDeferredTools) return true;
  return input.flagEnabled && input.dynamicallyLoadedTools;
}
