import type { AppConfig } from '../api/types';

export type SecondaryModelConfig = NonNullable<AppConfig['secondaryModel']>;

/** Patch for the daemon's `secondaryModel` config section, whose shape is
    `{ model?, defaultEffort? }` — one pinned model plus its thinking effort.
    (kimi's multi-model `models` pool has no counterpart in this daemon.) */
export function buildSecondaryModelPatch(
  _current: AppConfig['secondaryModel'],
  choice: { model: string; effort?: string },
): SecondaryModelConfig {
  const patch: SecondaryModelConfig = { model: choice.model };
  if (choice.effort) patch.defaultEffort = choice.effort;
  return patch;
}