import { computed, onScopeDispose, readonly, ref, watch, type Ref } from 'vue';

export const FOLDED_IDLE_PREVIEW_DELAY_MS = 400;
export const FOLDED_IDLE_PREVIEW_LIMIT = 4;

export interface FoldedIdlePreviewGate {
  /** The run body is folded (the settled summary row is showing). */
  folded: Ref<boolean>;
  /** The run has settled; a streaming run keeps its body open instead. */
  idle: Ref<boolean>;
  /** The activity-run folding switch is on and the row is not inspector-pinned. */
  enabled: Ref<boolean>;
}

export interface FoldedIdlePreviewOptions {
  delayMs?: number;
}

export interface FoldedIdlePreview {
  /** Decorative preview visibility; never an interaction target. */
  readonly visible: Readonly<Ref<boolean>>;
  /** Begin the hover delay. No-op unless the gate is currently eligible. */
  start: () => void;
  /** Cancel a pending delay and hide immediately. */
  hide: () => void;
  eligible: Readonly<Ref<boolean>>;
}

/** Latest `limit` items in chronological order, for the folded hover peek. */
export function selectPreviewItems<T>(items: readonly T[], limit = FOLDED_IDLE_PREVIEW_LIMIT): T[] {
  if (limit <= 0 || items.length === 0) return [];
  return items.slice(-limit);
}

/**
 * Hover preview for a folded, idle activity run. The preview is deliberate:
 * it waits out `delayMs`, only runs while every gate is open, and is torn down
 * the moment the gate closes (row opens, run restarts, folding is disabled) so
 * a stale card can never outlive the state it describes. `hide()` is also the
 * explicit dismiss path for focus and Escape.
 */
export function useFoldedIdlePreview(
  gate: FoldedIdlePreviewGate,
  options: FoldedIdlePreviewOptions = {},
): FoldedIdlePreview {
  const delayMs = options.delayMs ?? FOLDED_IDLE_PREVIEW_DELAY_MS;
  const visible = ref(false);
  let timer: ReturnType<typeof setTimeout> | undefined;

  const eligible = computed(() => gate.enabled.value && gate.folded.value && gate.idle.value);

  function clearTimer(): void {
    if (timer !== undefined) {
      clearTimeout(timer);
      timer = undefined;
    }
  }

  function hide(): void {
    clearTimer();
    visible.value = false;
  }

  function start(): void {
    if (!eligible.value) return;
    clearTimer();
    timer = setTimeout(() => {
      timer = undefined;
      if (eligible.value) visible.value = true;
    }, delayMs);
  }

  watch(
    eligible,
    (open) => {
      if (!open) hide();
    },
    { flush: 'sync' },
  );

  onScopeDispose(hide);

  return { visible: readonly(visible), start, hide, eligible };
}
