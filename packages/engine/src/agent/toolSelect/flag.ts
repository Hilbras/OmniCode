import { type FlagDefinitionInput, registerFlagDefinition } from '#/app/flag/flagRegistry';

export const TOOL_SELECT_FLAG_ID = 'tool-select';
export const TOOL_SELECT_FLAG_ENV = 'OMNICODE_EXPERIMENTAL_TOOL_SELECT';

export const toolSelectFlag: FlagDefinitionInput = {
  id: TOOL_SELECT_FLAG_ID,
  title: 'Tool select (progressive tool disclosure)',
  description:
    'Keep MCP tool schemas out of the immutable top-level tools[]; the model loads them on demand via the select_tools tool. Per-server `deferred: true` enables this independently for models without the dynamic-tool capability; the flag enables it for every capable model.',
  env: TOOL_SELECT_FLAG_ENV,
  default: false,
  surface: 'core',
};

registerFlagDefinition(toolSelectFlag);
