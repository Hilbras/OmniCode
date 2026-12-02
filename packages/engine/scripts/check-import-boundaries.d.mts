export type ImportBoundaryRule =
  | 'kosong-kernel-deleted'
  | 'protocol-base-internal'
  | 'human-escapes-kernel'
  | 'format-trait-boundary'
  | 'human-implementation-leak'
  | 'feature-dependency';

export interface Violation {
  file: string;
  line: number;
  rule: ImportBoundaryRule;
  specifier: string;
  message: string;
}

export interface BaselineEntry {
  file: string;
  rule: ImportBoundaryRule;
  specifier: string;
  reason: string;
}

export const SRC_ROOT: string;

export type FeatureDependencies = Readonly<
  Record<string, Readonly<Record<string, string>>>
>;

export const FEATURE_DEPENDENCIES: FeatureDependencies;

export function checkSource(
  source: string,
  absFile: string,
  dependencies?: FeatureDependencies,
): Violation[];
export function checkFile(absFile: string): Violation[];
export function checkTree(): { files: number; violations: Violation[] };
export function loadBaseline(): BaselineEntry[];
export function partitionViolations(
  violations: Violation[],
  baseline: BaselineEntry[],
): { baselined: Violation[]; unexpected: Violation[]; stale: BaselineEntry[] };
