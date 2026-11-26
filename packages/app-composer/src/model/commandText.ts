import type { Node as PMNode } from 'prosemirror-model';
import type { SlashCommand, SourceMappedText } from '@hilbras/app-core/lib';
import { submitNormalizedText } from './inlineLinks';
import { docToText } from './documentCodec';
import { ATTACHMENT_LINK_BASE } from './wireCodec';

export function mayStartWithSlashCommand(text: string): boolean {
  const trimmed = text.trimStart();
  if (trimmed.startsWith('/')) return true;
  return trimmed.startsWith('[') && trimmed.includes(ATTACHMENT_LINK_BASE);
}

/**
 * Optional `argHint` carried by slash items (an i18n key or literal). The
 * app-core `SlashCommand` contract does not declare it, so read it through a
 * checked narrowing instead of widening the shared type.
 */
export function slashCommandArgHint(item: SlashCommand): string | undefined {
  if (!('argHint' in item) || typeof item.argHint !== 'string') return undefined;
  return item.argHint === '' ? undefined : item.argHint;
}

const textByDoc = new WeakMap<PMNode, string>();
const normalizedByDoc = new WeakMap<PMNode, SourceMappedText>();

export function docText(doc: PMNode): string {
  let text = textByDoc.get(doc);
  if (text === undefined) {
    text = docToText(doc);
    textByDoc.set(doc, text);
  }
  return text;
}

export function normalizedDocText(doc: PMNode): SourceMappedText {
  let normalized = normalizedByDoc.get(doc);
  if (normalized === undefined) {
    normalized = submitNormalizedText(docText(doc));
    normalizedByDoc.set(doc, normalized);
  }
  return normalized;
}
