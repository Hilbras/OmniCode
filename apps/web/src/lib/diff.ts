// Small diff helper (WEB-11/WEB-15) built on the `diff` package: line-level
// hunks with additions, deletions and context, capped for huge files.

import { diffLines } from 'diff';

export interface DiffLine {
  kind: 'add' | 'del' | 'ctx' | 'hunk';
  text: string;
}

export function computeDiff(before: string, after: string, maxLines = 800): DiffLine[] {
  const normalize = (value: string) => {
    if (!value) return '';
    return value.endsWith('\n') ? value : `${value}\n`;
  };
  const parts = diffLines(normalize(before ?? ''), normalize(after ?? ''));
  const out: DiffLine[] = [];
  for (const part of parts) {
    const lines = part.value.replace(/\n$/, '').split('\n');
    for (const line of lines) {
      if (part.added) out.push({ kind: 'add', text: line });
      else if (part.removed) out.push({ kind: 'del', text: line });
      else out.push({ kind: 'ctx', text: line });
      if (out.length >= maxLines) {
        out.push({ kind: 'hunk', text: `… diff truncated at ${maxLines} lines` });
        return out;
      }
    }
  }
  return out;
}

/** Parse a unified patch/pseudo-diff string into display lines. */
export function parsePatch(patch: string, maxLines = 800): DiffLine[] {
  const out: DiffLine[] = [];
  for (const raw of patch.split('\n')) {
    if (out.length >= maxLines) {
      out.push({ kind: 'hunk', text: `… diff truncated at ${maxLines} lines` });
      break;
    }
    if (raw.startsWith('+') && !raw.startsWith('+++'))
      out.push({ kind: 'add', text: raw.slice(1) });
    else if (raw.startsWith('-') && !raw.startsWith('---'))
      out.push({ kind: 'del', text: raw.slice(1) });
    else if (raw.startsWith('@@')) out.push({ kind: 'hunk', text: raw });
    else out.push({ kind: 'ctx', text: raw.replace(/^ /, '') });
  }
  return out;
}
