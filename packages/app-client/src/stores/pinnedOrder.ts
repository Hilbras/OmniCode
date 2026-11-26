import { ref } from 'vue';
import { defineStore } from 'pinia';
import {
  insertPinnedOrderKey,
  loadPinnedOrder,
  moveInOrder,
  reconcilePinnedOrder,
  savePinnedOrder,
  savePinnedSessions,
  savePinnedWorkspaces,
  splitPinnedOrder,
  type DropPosition,
  type PinnedInsertTarget,
} from '@hilbras/app-core/lib';
import { clientPinia } from './pinia';

/** The workspace/session pinned-id lists the combined order feeds. The
 *  workspaces store owns them (and imports this store), so callers pass them
 *  in instead of this store importing the workspaces store back — that edge
 *  closed an import cycle. */
export interface PinnedOrderSubLists {
  workspaceIds: readonly string[];
  sessionIds: readonly string[];
  setWorkspaceIds(ids: string[]): void;
  setSessionIds(ids: string[]): void;
}

function arraysEqual(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((item, idx) => item === b[idx]);
}

export const usePinnedOrderStore = defineStore('omnicode.pinnedOrder', () => {
  const pinnedOrder = ref<string[]>(loadPinnedOrder());

  function commitOrder(
    nextOrder: string[],
    subLists?: PinnedOrderSubLists,
  ): void {
    if (!arraysEqual(pinnedOrder.value, nextOrder)) {
      pinnedOrder.value = nextOrder;
      savePinnedOrder(nextOrder);
    }
    if (subLists !== undefined) {
      const { workspaceIds, sessionIds } = splitPinnedOrder(nextOrder);
      if (!arraysEqual(subLists.workspaceIds, workspaceIds)) {
        subLists.setWorkspaceIds(workspaceIds);
        savePinnedWorkspaces(workspaceIds);
      }
      if (!arraysEqual(subLists.sessionIds, sessionIds)) {
        subLists.setSessionIds(sessionIds);
        savePinnedSessions(sessionIds);
      }
    }
  }

  function placeKey(key: string, target: PinnedInsertTarget | undefined, subLists: PinnedOrderSubLists): void {
    const base = reconcilePinnedOrder(
      pinnedOrder.value,
      subLists.workspaceIds,
      subLists.sessionIds,
    );
    const next = insertPinnedOrderKey(base, key, target);
    commitOrder(next, subLists);
  }

  function removeKeys(keys: Iterable<string>): void {
    const stale = new Set(keys);
    if (stale.size === 0) return;
    const next = pinnedOrder.value.filter((existing) => !stale.has(existing));
    if (next.length === pinnedOrder.value.length) return;
    pinnedOrder.value = next;
    savePinnedOrder(next);
  }

  function reorder(
    fromKey: string,
    toKey: string,
    position: DropPosition,
    subLists: PinnedOrderSubLists,
  ): void {
    const base = reconcilePinnedOrder(
      pinnedOrder.value,
      subLists.workspaceIds,
      subLists.sessionIds,
    );
    const next = moveInOrder(base, fromKey, toKey, position);
    if (next === base) return;
    commitOrder(next, subLists);
  }

  return {
    pinnedOrder,
    placeKey,
    removeKeys,
    reorder,
  };
});

export function pinnedOrderStore() {
  return usePinnedOrderStore(clientPinia);
}
