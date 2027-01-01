// Providers/models from the daemon (spec 0026 R5, read-only for 0026a).
//
// NOTE: the daemon's `/api/v1/providers` and `/api/v1/models` responses are
// not yet typed in the generated contract (their OpenAPI schema is a generic
// JSON object), so these local interfaces mirror the wire shape. When the
// daemon types those routes, delete these and import from `./generated`.

import { defineStore } from 'pinia';
import type { DaemonClient } from '../api/daemon';

export interface ProviderRow {
  id: string;
  label: string;
  base_url: string;
  wire: string;
  auth: string;
  models: string[];
  preset: boolean;
  configured: boolean;
  has_key: boolean;
  denied: boolean;
}

export interface ModelRow {
  id: string;
  alias: string;
}

interface ConfigState {
  providers: ProviderRow[];
  defaultModel?: string;
  error?: string;
}

export const useConfigStore = defineStore('config', {
  state: (): ConfigState => ({ providers: [] }),
  getters: {
    configuredCount(state): number {
      return state.providers.filter((provider) => provider.configured).length;
    },
  },
  actions: {
    async refresh(client: DaemonClient) {
      try {
        const providers = await client.request<{ providers: ProviderRow[] }>(
          'GET',
          '/api/v1/providers',
        );
        const models = await client.request<{ default: string | null }>('GET', '/api/v1/models');
        this.providers = providers.providers;
        this.defaultModel = models.default ?? undefined;
        this.error = undefined;
      } catch (error) {
        this.error = error instanceof Error ? error.message : String(error);
      }
    },
  },
});
