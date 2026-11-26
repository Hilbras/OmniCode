import { onScopeDispose, ref, type Ref } from 'vue';
import { TABLE_WIDE_CLASS } from '@hilbras/app-markdown/lib/tableWide';

export interface WideTableToc {
  tocHidden: Ref<boolean>;
  syncWideTable: (root: ParentNode | null | undefined) => void;
}

export const WIDE_TABLE_MIN_WIDTH = 760;

// app-markdown owns the wide-table layout classes but exports no transition
// duration; the restore delay follows the design system's base motion token
// (`--duration-base: 160ms`) so the TOC returns with the layout transition.
const TABLE_WIDTH_TRANSITION_MS = 160;

export function isWideTableLayoutActive(expanded: boolean, containerWidth: number): boolean {
  return expanded && containerWidth >= WIDE_TABLE_MIN_WIDTH;
}

export function useWideTableToc(): WideTableToc {
  const tocHidden = ref(false);
  let restoreTimer: ReturnType<typeof setTimeout> | undefined;

  function cancelRestore(): void {
    if (restoreTimer === undefined) return;
    clearTimeout(restoreTimer);
    restoreTimer = undefined;
  }

  function syncWideTable(root: ParentNode | null | undefined): void {
    if (root?.querySelector(`.${TABLE_WIDE_CLASS}`)) {
      cancelRestore();
      tocHidden.value = true;
      return;
    }
    if (!tocHidden.value || restoreTimer !== undefined) return;
    restoreTimer = setTimeout(() => {
      restoreTimer = undefined;
      tocHidden.value = false;
    }, TABLE_WIDTH_TRANSITION_MS);
  }

  onScopeDispose(cancelRestore);

  return { tocHidden, syncWideTable };
}
