const COMPUTER_USE_TOOL_NAME = /^mcp__(?:omnicode-cu|plugin-omnicode-cu_mac|plugin-omnicode-cu-win_win)__(.+)$/;

export function computerUseToolName(name: string): string | undefined {
  return COMPUTER_USE_TOOL_NAME.exec(name)?.[1];
}
