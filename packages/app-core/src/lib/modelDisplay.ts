// packages/app-core/src/lib/modelDisplay.ts

import type { AppModel } from '../api/types';
import { MANAGED_KIMI_CODE_PROVIDER_ID } from '../api/types';

/**
 * Map a bound model alias to its friendly display name, mirroring the composer
 * model pill (useOmnicodeWebClient's status line): an exact catalog id wins over a
 * bare model-name match (names can collide across providers), then
 * displayName → raw model name → the alias with any provider prefix stripped.
 * Returns undefined when there is nothing to show.
 */
export function modelDisplayName(
  alias: string | undefined,
  models: readonly AppModel[] | undefined,
): string | undefined {
  if (alias === undefined || alias.length === 0) return undefined;
  const matched = models?.find((m) => m.id === alias) ?? models?.find((m) => m.model === alias);
  return (
    matched?.displayName ||
    matched?.model ||
    (alias.includes('/') ? alias.split('/').pop()! : alias)
  );
}

/**
 * Display name for a provider id: the managed subscription provider gets its
 * localized label, anything else renders the id itself. Shared by the host
 * panel's copy summary and the composer's model menu.
 */
export function providerDisplayName(providerId: string, t: (key: string) => string): string {
  return providerId === MANAGED_KIMI_CODE_PROVIDER_ID ? t('providers.omnicodeSubscription') : providerId;
}

/**
 * Effort segment for a subagent surface: concrete levels (low/high/max/...)
 * are always shown; the boolean states carry no level information — 'off'
 * (no thinking) and 'on' (generic thinking) both return undefined.
 */
export function subagentEffortSuffix(effort: string | undefined): string | undefined {
  if (effort === undefined || effort.length === 0 || effort === 'off' || effort === 'on') {
    return undefined;
  }
  return effort;
}
