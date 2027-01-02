// Administration routes installed on DaemonClient: config, providers/models,
// skills, tools, plugins, MCP, managed account and daemon session auth.

import type { DaemonClient } from './daemon';
import type { models } from './generated';

const enc = (value: string) => encodeURIComponent(value);

function query(params: Record<string, string | undefined>): string {
  const search = new URLSearchParams();
  for (const [key, value] of Object.entries(params)) {
    if (value !== undefined) search.set(key, value);
  }
  const text = search.toString();
  return text ? `?${text}` : '';
}

export interface ConfigPatchInput {
  set?: Record<string, unknown>;
  unset?: string[];
}

declare module './daemon' {
  interface DaemonClient {
    configGet(): Promise<models.ConfigResponse>;
    configPut(patch: ConfigPatchInput): Promise<models.ConfigResponse>;
    providersList(): Promise<models.ProvidersResponse>;
    providerAdd(body: models.ProviderBody): Promise<models.ProviderView>;
    providerUpdate(id: string, patch: models.ProviderPatch): Promise<models.ProviderView>;
    providerRemove(id: string): Promise<models.DeletedResponse>;
    providerCheck(id: string, model?: string): Promise<models.ProviderCheck>;
    providerKnownModels(id: string): Promise<models.DiscoveredModels>;
    providerDiscover(id: string, save?: boolean): Promise<models.DiscoveredModels>;
    modelsCatalog(): Promise<models.ModelsCatalog>;
    modelsRefresh(): Promise<models.RefreshSummary>;
    skillsList(cwd?: string): Promise<models.SkillsResponse>;
    skillDetail(name: string, cwd?: string): Promise<models.SkillDetail>;
    skillActivate(
      name: string,
      body: { cwd?: string; args?: string },
    ): Promise<models.SkillActivation>;
    toolsList(): Promise<models.ToolsResponse>;
    pluginsList(): Promise<models.PluginsResponse>;
    pluginInstall(sourceDir: string): Promise<models.PluginsResponse>;
    pluginEnable(id: string, enabled: boolean): Promise<models.PluginsResponse>;
    pluginRemove(id: string): Promise<models.PluginsResponse>;
    mcpList(): Promise<models.McpServersResponse>;
    mcpAdd(name: string, config: unknown): Promise<models.McpServersResponse>;
    mcpUpdate(name: string, patch: models.McpPatchBody): Promise<models.McpServersResponse>;
    mcpRemove(name: string): Promise<models.McpDeletedResponse>;
    mcpTest(name: string): Promise<models.McpTestResult>;
    mcpAuthStatus(name: string): Promise<models.McpAuthStatus>;
    mcpAuthStart(name: string): Promise<models.McpAuthStart>;
    mcpAuthRevoke(name: string): Promise<models.McpAuthStatus>;
    accountStatus(): Promise<models.AccountStatusResponse>;
    accountLogout(): Promise<models.AccountLogoutResponse>;
    accountLoginApiKey(apiKey: string): Promise<models.AccountStatusResponse>;
    accountDeviceStart(): Promise<models.AccountLoginView>;
    accountLoginStatus(loginId: string): Promise<models.AccountLoginView>;
    accountUserInfo(): Promise<models.AccountUserInfoResponse>;
    accountUsage(): Promise<models.AccountUsageResponse>;
    authLogout(): Promise<models.LogoutResponse>;
  }
}

export function installAdminRoutes(target: object): void {
  Object.assign(target, {
    configGet(this: DaemonClient): Promise<models.ConfigResponse> {
      return this.request('GET', '/api/v1/config');
    },
    configPut(this: DaemonClient, patch: ConfigPatchInput): Promise<models.ConfigResponse> {
      return this.request('PUT', '/api/v1/config', patch);
    },
    providersList(this: DaemonClient): Promise<models.ProvidersResponse> {
      return this.request('GET', '/api/v1/providers');
    },
    providerAdd(this: DaemonClient, body: models.ProviderBody): Promise<models.ProviderView> {
      return this.request('POST', '/api/v1/providers', body);
    },
    providerUpdate(
      this: DaemonClient,
      id: string,
      patch: models.ProviderPatch,
    ): Promise<models.ProviderView> {
      return this.request('PATCH', `/api/v1/providers/${enc(id)}`, patch);
    },
    providerRemove(this: DaemonClient, id: string): Promise<models.DeletedResponse> {
      return this.request('DELETE', `/api/v1/providers/${enc(id)}`);
    },
    providerCheck(this: DaemonClient, id: string, model?: string): Promise<models.ProviderCheck> {
      return this.request('POST', `/api/v1/providers/${enc(id)}/check`, model ? { model } : {});
    },
    providerKnownModels(this: DaemonClient, id: string): Promise<models.DiscoveredModels> {
      return this.request('GET', `/api/v1/providers/${enc(id)}/models`);
    },
    providerDiscover(
      this: DaemonClient,
      id: string,
      save = true,
    ): Promise<models.DiscoveredModels> {
      return this.request('POST', `/api/v1/providers/${enc(id)}/models`, { save });
    },
    modelsCatalog(this: DaemonClient): Promise<models.ModelsCatalog> {
      return this.request('GET', '/api/v1/models');
    },
    modelsRefresh(this: DaemonClient): Promise<models.RefreshSummary> {
      return this.request('POST', '/api/v1/models/refresh');
    },
    skillsList(this: DaemonClient, cwd?: string): Promise<models.SkillsResponse> {
      return this.request('GET', `/api/v1/skills${query({ cwd })}`);
    },
    skillDetail(this: DaemonClient, name: string, cwd?: string): Promise<models.SkillDetail> {
      return this.request('GET', `/api/v1/skills/${enc(name)}${query({ cwd })}`);
    },
    skillActivate(
      this: DaemonClient,
      name: string,
      body: { cwd?: string; args?: string },
    ): Promise<models.SkillActivation> {
      return this.request('POST', `/api/v1/skills/${enc(name)}/activate`, body);
    },
    toolsList(this: DaemonClient): Promise<models.ToolsResponse> {
      return this.request('GET', '/api/v1/tools');
    },
    pluginsList(this: DaemonClient): Promise<models.PluginsResponse> {
      return this.request('GET', '/api/v1/plugins');
    },
    pluginInstall(this: DaemonClient, sourceDir: string): Promise<models.PluginsResponse> {
      return this.request('POST', '/api/v1/plugins', { source_dir: sourceDir });
    },
    pluginEnable(
      this: DaemonClient,
      id: string,
      enabled: boolean,
    ): Promise<models.PluginsResponse> {
      return this.request('PATCH', `/api/v1/plugins/${enc(id)}`, { enabled });
    },
    pluginRemove(this: DaemonClient, id: string): Promise<models.PluginsResponse> {
      return this.request('DELETE', `/api/v1/plugins/${enc(id)}`);
    },
    mcpList(this: DaemonClient): Promise<models.McpServersResponse> {
      return this.request('GET', '/api/v2/mcp');
    },
    mcpAdd(this: DaemonClient, name: string, config: unknown): Promise<models.McpServersResponse> {
      return this.request('POST', '/api/v2/mcp', { name, config });
    },
    mcpUpdate(
      this: DaemonClient,
      name: string,
      patch: models.McpPatchBody,
    ): Promise<models.McpServersResponse> {
      return this.request('PATCH', `/api/v2/mcp/${enc(name)}`, patch);
    },
    mcpRemove(this: DaemonClient, name: string): Promise<models.McpDeletedResponse> {
      return this.request('DELETE', `/api/v2/mcp/${enc(name)}`);
    },
    mcpTest(this: DaemonClient, name: string): Promise<models.McpTestResult> {
      return this.request('POST', `/api/v2/mcp/${enc(name)}/test`);
    },
    mcpAuthStatus(this: DaemonClient, name: string): Promise<models.McpAuthStatus> {
      return this.request('GET', `/api/v2/mcp/${enc(name)}/auth`);
    },
    mcpAuthStart(this: DaemonClient, name: string): Promise<models.McpAuthStart> {
      return this.request('POST', `/api/v2/mcp/${enc(name)}/auth`);
    },
    mcpAuthRevoke(this: DaemonClient, name: string): Promise<models.McpAuthStatus> {
      return this.request('DELETE', `/api/v2/mcp/${enc(name)}/auth`);
    },
    accountStatus(this: DaemonClient): Promise<models.AccountStatusResponse> {
      return this.request('GET', '/api/v1/account');
    },
    accountLogout(this: DaemonClient): Promise<models.AccountLogoutResponse> {
      return this.request('POST', '/api/v1/account/logout');
    },
    accountLoginApiKey(this: DaemonClient, apiKey: string): Promise<models.AccountStatusResponse> {
      return this.request('POST', '/api/v1/account/login/api-key', { api_key: apiKey });
    },
    accountDeviceStart(this: DaemonClient): Promise<models.AccountLoginView> {
      return this.request('POST', '/api/v1/account/login/device');
    },
    accountLoginStatus(this: DaemonClient, loginId: string): Promise<models.AccountLoginView> {
      return this.request('GET', `/api/v1/account/login/${enc(loginId)}`);
    },
    accountUserInfo(this: DaemonClient): Promise<models.AccountUserInfoResponse> {
      return this.request('GET', '/api/v1/account/userinfo');
    },
    accountUsage(this: DaemonClient): Promise<models.AccountUsageResponse> {
      return this.request('GET', '/api/v1/account/usage');
    },
    authLogout(this: DaemonClient): Promise<models.LogoutResponse> {
      return this.request('POST', '/api/v1/auth/logout');
    },
  });
}
