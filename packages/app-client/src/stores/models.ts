// Models domain store (P10).
//
// Truth source for the lazy-loaded model/provider caches, the starred-model
// list (persisted), session/workspace-scoped slash skills, and the new-session
// "draft" model pick. The heavy actions that orchestrate daemon calls and
// facade callbacks (setModel / activateSkill / provider CRUD / OAuth / …) stay
// in client/useModelProviderState.ts — they read and write this store, exactly
// like the workspace-state module does with the sessions store.

import { computed, ref } from 'vue';
import { defineStore } from 'pinia';
import type { AppCatalogProvider, AppModel, AppProvider, AppSkill, ReadRequestOptions } from '@hilbras/app-core/api';
import { PROVIDER_PRESETS, safeGetString, safeSetString, STORAGE_KEYS } from '@hilbras/app-core/lib';
import { getDeviceApi, getOmnicodeWebApi } from '../client/deps';
import { resolveChatModel } from '../lib/chatGate';
import { clientPinia } from './pinia';

const STARRED_MODELS_STORAGE_KEY = STORAGE_KEYS.starredModels;

function loadStarredModelsFromStorage(): string[] {
  try {
    const raw = safeGetString(STARRED_MODELS_STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (Array.isArray(parsed) && parsed.every((item) => typeof item === 'string')) {
      return parsed as string[];
    }
  } catch {
    // ignore (localStorage not available or malformed)
  }
  return [];
}

function saveStarredModelsToStorage(v: string[]): void {
  try {
    safeSetString(STARRED_MODELS_STORAGE_KEY, JSON.stringify(v));
  } catch {
    // ignore
  }
}

export const useModelsStore = defineStore('omnicode.models', () => {
  // Models + Providers reactive state (lazy-loaded, cached)
  const models = ref<AppModel[]>([]);
  const starredModelIds = ref<string[]>(loadStarredModelsFromStorage());
  const providers = ref<AppProvider[]>([]);

  // Session-scoped skills (slash-invocable). Loaded lazily per session; the active
  // session's list feeds the composer's `/` menu.
  const skillsBySession = ref<Record<string, AppSkill[]>>({});
  // Workspace-scoped skills, used to populate the `/` menu before a session exists
  // (onboarding composer). Keyed by workspace id; loaded once per workspace.
  const skillsByWorkspace = ref<Record<string, AppSkill[]>>({});
  // Scopes whose skill fetch has FINISHED, success or failure. Kept apart from
  // the data maps on purpose: a failed fetch leaves no data key, so the lazy
  // load triggers (which guard on data-key presence) RETRY on the next
  // session/workspace switch — while skillsLoaded can still tell a stale
  // skill pill the wait is over (degrade) instead of leaving it focusable
  // forever.
  const skillsFetchedBySession = ref<Record<string, true>>({});
  const skillsFetchedByWorkspace = ref<Record<string, true>>({});
  // Scopes with a skill fetch CURRENTLY in flight. Two overlapping loads for
  // the same scope (e.g. back-to-back selectSession flows) would race their
  // `finally` blocks — an older flight writing the finished marker while the
  // newer one is still fetching (skillsLoaded goes true on an empty list).
  // Dedupe instead: one in-flight request per scope, so its `finally` is the
  // only writer of the marker.
  const skillsFetchInflightSession = new Set<string>();
  const skillsFetchInflightWorkspace = new Set<string>();

  // Model picked while in the "new session draft" state (onboarding composer —
  // no backend session exists yet, so POST /profile has nothing to target).
  // Applied and cleared when the first prompt creates the session.
  const draftModel = ref<string | null>(null);

  // Global default model from /config, and whether the auth check reported the
  // model catalog ready. The chat gate reads both through resolveSendModel.
  const defaultModel = ref<string | null>(null);
  const modelsReady = ref(false);

  // Multi-host models: the per-host catalog and default, plus the host whose
  // catalog the picker is currently showing. Undefined host = the local one.
  const activeHostId = ref<string | undefined>(undefined);
  const modelsByHost = ref<Record<string, AppModel[]>>({});
  const defaultModelByHost = ref<Record<string, string | null>>({});
  const activeModels = computed<AppModel[]>(() =>
    activeHostId.value === undefined ? models.value : modelsByHost.value[activeHostId.value] ?? [],
  );
  const activeDefaultModel = computed<string | null>(() =>
    activeHostId.value === undefined
      ? defaultModel.value
      : defaultModelByHost.value[activeHostId.value] ?? null,
  );

  // Provider catalog (lazy) — only the presets the picker offers are kept.
  const catalogProviders = ref<AppCatalogProvider[]>([]);
  const catalogState = ref<'idle' | 'loading' | 'ready' | 'error'>('idle');
  const PRESET_CATALOG_IDS = new Set(
    PROVIDER_PRESETS.flatMap((preset) => [preset.catalogId, ...(preset.catalogIds ?? [])]),
  );

  const hasModels = computed<boolean>(() => models.value.length > 0);

  async function loadCatalogProviders(): Promise<void> {
    if (catalogState.value === 'loading') return;
    catalogState.value = 'loading';
    try {
      const items = await getOmnicodeWebApi().listCatalogProviders();
      catalogProviders.value = items.filter((entry) => PRESET_CATALOG_IDS.has(entry.id));
      catalogState.value = 'ready';
    } catch {
      catalogState.value = 'error';
    }
  }

  /** Resolve the model a prompt should be sent with: the session's own valid
   *  pick, then the draft pick (new-session composer only), then the default. */
  function resolveSendModel(
    sessionModel?: string | null,
    opts?: { includeDraft?: boolean },
  ): string | null {
    return resolveChatModel(
      sessionModel,
      opts?.includeDraft === true ? draftModel.value : null,
      activeDefaultModel.value,
      activeModels.value,
    );
  }

  function setActiveHost(hostId: string | undefined): void {
    activeHostId.value = hostId;
  }

  async function loadHostCatalog(hostId: string): Promise<void> {
    const api = getDeviceApi(hostId);
    const [list, config] = await Promise.all([api.listModels(), api.getConfig()]);
    modelsByHost.value = { ...modelsByHost.value, [hostId]: list };
    defaultModelByHost.value = { ...defaultModelByHost.value, [hostId]: config.defaultModel ?? null };
  }

  function setHostDefaultModel(hostId: string, id: string | null): void {
    defaultModelByHost.value = { ...defaultModelByHost.value, [hostId]: id };
  }

  /** Drop one or more hosts' cached catalogs (host removal). */
  function removeHosts(hostIds: readonly string[]): void {
    if (hostIds.length === 0) return;
    const removed = new Set(hostIds);
    if (activeHostId.value !== undefined && removed.has(activeHostId.value)) {
      activeHostId.value = undefined;
    }
    let modelsChanged = false;
    const nextModels = { ...modelsByHost.value };
    let defaultsChanged = false;
    const nextDefaults = { ...defaultModelByHost.value };
    for (const hostId of removed) {
      if (Object.prototype.hasOwnProperty.call(nextModels, hostId)) {
        delete nextModels[hostId];
        modelsChanged = true;
      }
      if (Object.prototype.hasOwnProperty.call(nextDefaults, hostId)) {
        delete nextDefaults[hostId];
        defaultsChanged = true;
      }
    }
    if (modelsChanged) modelsByHost.value = nextModels;
    if (defaultsChanged) defaultModelByHost.value = nextDefaults;
  }

  function setDefaultModel(id: string | null): void {
    defaultModel.value = id;
  }

  function setModelsReady(ready: boolean): void {
    modelsReady.value = ready;
  }

  function setModels(next: AppModel[]): void {
    models.value = next;
  }

  function setProviders(next: AppProvider[]): void {
    providers.value = next;
  }

  function setDraftModel(id: string | null): void {
    draftModel.value = id;
  }

  function setSkillsForSession(sessionId: string, list: AppSkill[]): void {
    skillsBySession.value = { ...skillsBySession.value, [sessionId]: list };
  }

  function setSkillsForWorkspace(workspaceId: string, list: AppSkill[]): void {
    skillsByWorkspace.value = { ...skillsByWorkspace.value, [workspaceId]: list };
  }

  /** Toggle whether a model is starred (favorited) in the model picker. */
  function toggleStarModel(modelId: string): void {
    const set = new Set(starredModelIds.value);
    if (set.has(modelId)) {
      set.delete(modelId);
    } else {
      set.add(modelId);
    }
    starredModelIds.value = Array.from(set);
    saveStarredModelsToStorage(starredModelIds.value);
  }

  async function loadSkillsForSession(
    sessionId: string,
    options?: ReadRequestOptions,
  ): Promise<void> {
    if (options?.signal?.aborted) return;
    if (skillsFetchInflightSession.has(sessionId)) return;
    skillsFetchInflightSession.add(sessionId);
    // A (re)fetch begins: back to "loading". Without the reset, a retry after
    // a failure would keep the finished marker true for its whole flight, and
    // a stale skill pill focused in that window would degrade on the strength
    // of the PREVIOUS failure (and nothing re-runs its decoration on success).
    const fetching = { ...skillsFetchedBySession.value };
    delete fetching[sessionId];
    skillsFetchedBySession.value = fetching;
    try {
      const list = await getOmnicodeWebApi().listSkills(sessionId);
      if (options?.signal?.aborted) return;
      setSkillsForSession(sessionId, list);
    } catch {
      // Skills are side data; an older daemon without /skills just yields no
      // slash-skills, the built-in commands still work. The data key stays
      // absent so the next session switch RETRIES the fetch (the failure may
      // be a daemon still starting, a dropped connection, …).
    } finally {
      skillsFetchInflightSession.delete(sessionId);
      skillsFetchedBySession.value = { ...skillsFetchedBySession.value, [sessionId]: true };
    }
  }

  async function loadSkillsForWorkspace(
    workspaceId: string,
    options?: ReadRequestOptions,
  ): Promise<void> {
    if (options?.signal?.aborted) return;
    if (skillsFetchInflightWorkspace.has(workspaceId)) return;
    skillsFetchInflightWorkspace.add(workspaceId);
    // Back to "loading" for the flight — same retry-reset reason as
    // loadSkillsForSession above.
    const fetching = { ...skillsFetchedByWorkspace.value };
    delete fetching[workspaceId];
    skillsFetchedByWorkspace.value = fetching;
    try {
      const list = await getOmnicodeWebApi().listSkillsForWorkspace(workspaceId);
      if (options?.signal?.aborted) return;
      setSkillsForWorkspace(workspaceId, list);
    } catch {
      // Side data; an older daemon without /workspaces/{id}/skills just yields
      // no slash-skills for the onboarding composer. The data key stays absent
      // so the next workspace switch retries, same as loadSkillsForSession.
    } finally {
      skillsFetchInflightWorkspace.delete(workspaceId);
      skillsFetchedByWorkspace.value = { ...skillsFetchedByWorkspace.value, [workspaceId]: true };
    }
  }

  return {
    models,
    starredModelIds,
    providers,
    draftModel,
    defaultModel,
    modelsReady,
    hasModels,
    activeHostId,
    activeModels,
    activeDefaultModel,
    catalogProviders,
    catalogState,
    skillsBySession,
    skillsByWorkspace,
    skillsFetchedBySession,
    skillsFetchedByWorkspace,
    setModels,
    setProviders,
    setDraftModel,
    setDefaultModel,
    setModelsReady,
    setActiveHost,
    loadHostCatalog,
    setHostDefaultModel,
    removeHosts,
    resolveSendModel,
    loadCatalogProviders,
    setSkillsForSession,
    setSkillsForWorkspace,
    toggleStarModel,
    loadSkillsForSession,
    loadSkillsForWorkspace,
  };
});

/** Module-level-safe accessor: resolves the store against the package-held
 *  pinia instance, so import-time singleton code (the client composables) can
 *  call it before any app has installed the pinia plugin. */
export function modelsStore() {
  return useModelsStore(clientPinia);
}
