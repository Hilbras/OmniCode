// Providers, model catalog and default model from the typed contract (WEB-19).

import { defineStore } from 'pinia';
import type { DaemonClient } from '../api/daemon';
import type { models } from '../api/generated';

export type ProviderRow = models.ProviderView;
export type ModelRow = models.ModelRef;

interface ConfigState {
  providers: ProviderRow[];
  catalog?: models.ModelsCatalog;
  defaultModel?: string;
  managedProviders: boolean;
  error?: string;
}

export const useConfigStore = defineStore('config', {
  state: (): ConfigState => ({ providers: [], managedProviders: false }),
  getters: {
    configuredCount(state): number {
      return state.providers.filter((provider) => provider.configured).length;
    },
    models(state): ModelRow[] {
      return state.catalog?.providers.flatMap((provider) => provider.models) ?? [];
    },
    providerModels: (state) => {
      return (providerId: string): ModelRow[] =>
        state.catalog?.providers.find((provider) => provider.id === providerId)?.models ?? [];
    },
  },
  actions: {
    async refresh(client: DaemonClient) {
      try {
        const providers = await client.request<models.ProvidersResponse>(
          'GET',
          '/api/v1/providers',
        );
        const models = await client.request<models.ModelsCatalog>('GET', '/api/v1/models');
        this.providers = Array.isArray(providers?.providers) ? providers.providers : [];
        this.managedProviders = Boolean(providers?.managed);
        this.catalog = models && Array.isArray(models.providers) ? models : undefined;
        this.defaultModel = models?.default ?? undefined;
        this.error = undefined;
      } catch (error) {
        this.error = error instanceof Error ? error.message : String(error);
      }
    },
    async setDefaultModel(client: DaemonClient, alias: string) {
      await client.request('PUT', '/api/v1/config', { set: { model: { model: alias } } });
      this.defaultModel = alias || undefined;
      await this.refresh(client);
    },
    async addProvider(client: DaemonClient, body: models.ProviderBody) {
      await client.request('POST', '/api/v1/providers', body);
      await this.refresh(client);
    },
    async updateProvider(client: DaemonClient, id: string, patch: models.ProviderPatch) {
      await client.request('PATCH', `/api/v1/providers/${encodeURIComponent(id)}`, patch);
      await this.refresh(client);
    },
    async removeProvider(client: DaemonClient, id: string) {
      await client.request('DELETE', `/api/v1/providers/${encodeURIComponent(id)}`);
      await this.refresh(client);
    },
    async checkProvider(client: DaemonClient, id: string, model?: string) {
      return client.request<models.ProviderCheck>(
        'POST',
        `/api/v1/providers/${encodeURIComponent(id)}/check`,
        model ? { model } : {},
      );
    },
    async discoverProvider(client: DaemonClient, id: string) {
      return client.request<models.DiscoveredModels>(
        'POST',
        `/api/v1/providers/${encodeURIComponent(id)}/models`,
        { save: true },
      );
    },
    async refreshModels(client: DaemonClient) {
      return client.request<models.RefreshSummary>('POST', '/api/v1/models/refresh');
    },
  },
});
