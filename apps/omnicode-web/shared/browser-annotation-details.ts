import { parseBrowserCapture, type BrowserCapture } from '@vendor/app-core/browser-reference';

export const ANNOTATION_DETAIL_LABELS = ['annotation', 'classes', 'geometry', 'semantics', 'data', 'source', 'pageTitle', 'url', 'capturedAt', 'viewport', 'width', 'height', 'zoom', 'pixelRatio', 'size', 'position', 'copy', 'insert', 'more', 'less', 'items', 'item', 'base', 'interaction', 'responsive', 'theme', 'truncated', 'copied', 'copyFailed'] as const;

export type AnnotationDetailLabel = (typeof ANNOTATION_DETAIL_LABELS)[number];

export type BrowserAnnotationDetails = {
  capture: BrowserCapture;
  locale: string;
  labels: Record<AnnotationDetailLabel, string>;
};

const LOCALE_PATTERN = /^[a-zA-Z-]{2,32}$/u;
const MAX_LABEL_LENGTH = 256;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

export function parseBrowserAnnotationDetails(value: unknown): BrowserAnnotationDetails | null {
  if (!isRecord(value)) return null;
  const { capture, labels, locale } = value;
  if (typeof locale !== 'string' || !LOCALE_PATTERN.test(locale)) return null;
  const parsedCapture = parseBrowserCapture(capture);
  if (parsedCapture === null) return null;
  if (!isRecord(labels)) return null;
  const parsedLabels = {} as Record<AnnotationDetailLabel, string>;
  for (const label of ANNOTATION_DETAIL_LABELS) {
    const text = labels[label];
    if (typeof text !== 'string' || text.length > MAX_LABEL_LENGTH) return null;
    parsedLabels[label] = text;
  }
  try {
    Intl.getCanonicalLocales(locale);
  } catch {
    return null;
  }
  return { capture: parsedCapture, locale, labels: parsedLabels };
}
