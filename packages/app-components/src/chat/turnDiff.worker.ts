import { buildDiffLines } from '@hilbras/app-core/client';
import type { DiffViewLine } from '@hilbras/app-core/client/types';

export type TurnDiffUnavailable = { reason: 'size_limit' };

export interface TurnDiffResult {
  lines: DiffViewLine[] | null;
  unavailable?: TurnDiffUnavailable;
}

export function computeTurnDiff(before: string, after: string): TurnDiffResult {
  const lines = buildDiffLines(before, after);
  return lines === null ? { lines: null, unavailable: { reason: 'size_limit' } } : { lines };
}

if (typeof self !== 'undefined') {
  self.onmessage = (event: MessageEvent<{ before: string; after: string }>) => {
    self.postMessage(computeTurnDiff(event.data.before, event.data.after) satisfies TurnDiffResult);
  };
}
