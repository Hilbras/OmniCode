// Daemon-durable UI client state (`/gui/state`) with a localStorage cache.
// Only non-secret layout/preference keys live here under the `web.` namespace.

import type { DaemonClient } from '../api/daemon';

const PREFIX = 'web.';

function cacheKey(key: string): string {
  return `omnicode.gui.${key}`;
}

export function readCachedState<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(cacheKey(key));
    return raw ? (JSON.parse(raw) as T) : fallback;
  } catch {
    return fallback;
  }
}

export function writeCachedState<T>(key: string, value: T): void {
  try {
    localStorage.setItem(cacheKey(key), JSON.stringify(value));
  } catch {
    /* storage may be unavailable */
  }
}

/** Fetch one persisted key, falling back to the cache when offline/unset. */
export async function loadGuiState<T>(client: DaemonClient, key: string, fallback: T): Promise<T> {
  try {
    const response = await client.request<{ key: string; value: T }>(
      'GET',
      `/api/v1/gui/state/${encodeURIComponent(PREFIX + key)}`,
    );
    writeCachedState(key, response.value);
    return response.value ?? fallback;
  } catch {
    return readCachedState(key, fallback);
  }
}

/** Persist one key on the daemon (best-effort) and in the local cache. */
export async function saveGuiState<T>(client: DaemonClient, key: string, value: T): Promise<void> {
  writeCachedState(key, value);
  try {
    await client.request('PUT', `/api/v1/gui/state/${encodeURIComponent(PREFIX + key)}`, { value });
  } catch {
    /* the local cache still holds the preference */
  }
}
