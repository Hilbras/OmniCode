#!/usr/bin/env node

import { readFileSync, readdirSync, statSync } from 'node:fs';
import { dirname, join, relative, resolve, sep } from 'node:path';

const PKG_ROOT = resolve(import.meta.dirname, '..');
const BASELINE_PATH = join(PKG_ROOT, 'scripts/import-boundary-baseline.json');
export const SRC_ROOT = join(PKG_ROOT, 'src');
const TEST_ROOT = join(PKG_ROOT, 'test');
const HUMAN_ROOT = join(SRC_ROOT, 'human');
const FEATURES_ROOT = join(SRC_ROOT, 'features');
const ADAPTER_ROOT = join(SRC_ROOT, 'llm-adapter');
const LOOP_MACHINE_ADAPTER_ROOT = join(SRC_ROOT, 'agent/loop/machine');
const SESSION_LIFECYCLE_ADAPTER_ROOT = join(SRC_ROOT, 'session/agentLifecycle');

const SELF_PACKAGE_PREFIX = '@hilbras/omnicode-engine/';
const KOSONG_PATH_RE = /(?:^|\/)kosong(?:\/|$)/;
const TRAIT_FILE_RE = /\/trait\.ts$/;
const FORMAT_LOWER_FILE_RE = /\/bases\/[^/]+\/(?:format|lower)\.ts$/;
const FORMAT_LOWER_MODULE_RE = /\/bases\/[^/]+\/(?:format|lower)$/;
const TRAIT_MODULE_RE = /\/trait$/;
const BASES_DIR_RE = /\/llm\/requester\/bases(?:\/|$)/;
const BASES_INTERNAL_MODULE_RE =
  /\/llm\/requester\/bases\/[^/]+\/(?:format|lower|patterns|reasoning-key)$/;
const TEST_DIR_RE = /\/test(?:\/|$)/;

const RULE = Object.freeze({
  kosongKernelDeleted: 'kosong-kernel-deleted',
  protocolBaseInternal: 'protocol-base-internal',
  humanEscapesKernel: 'human-escapes-kernel',
  formatTraitBoundary: 'format-trait-boundary',
  humanImplementationLeak: 'human-implementation-leak',
  featureDependency: 'feature-dependency',
});
const RULE_IDS = new Set(Object.values(RULE));

// Sibling feature edges are refused unless reviewed here. Shape:
// { <source feature>: { <target feature>: '<why this edge is intentional>' } }
export const FEATURE_DEPENDENCIES = Object.freeze({});

function violation(file, line, rule, specifier, message) {
  return { file, line, rule, specifier, message };
}

function toRelativePosix(absFile) {
  return relative(PKG_ROOT, absFile).split(sep).join('/');
}

function traitBoundaryViolation(absFile, targetAbs, specifier) {
  const message = `format and trait never import each other ('${specifier}') — both sides speak only the neutral wire/chunk types in the protocol's contract.ts`;
  if (TRAIT_FILE_RE.test(absFile) && FORMAT_LOWER_MODULE_RE.test(targetAbs)) {
    return message;
  }
  if (FORMAT_LOWER_FILE_RE.test(absFile) && TRAIT_MODULE_RE.test(targetAbs)) {
    return message;
  }
  return undefined;
}

function basesInternalViolation(absFile, targetAbs, specifier) {
  if (!BASES_INTERNAL_MODULE_RE.test(targetAbs)) return undefined;
  if (TRAIT_FILE_RE.test(absFile) && FORMAT_LOWER_MODULE_RE.test(targetAbs)) return undefined;
  if (BASES_DIR_RE.test(absFile) || TEST_DIR_RE.test(absFile)) return undefined;
  return `protocol format modules are internal to the requester pipeline ('${specifier}') — only llm/requester/bases code and tests may import format/lower/patterns; everyone else speaks contract/trait/requester`;
}

const HUMAN_VOCABULARY = new Set([
  'agent/origin',
  'llm/message',
  'llm/usage',
  'llm/capability',
  'llm/thinking',
  'llm/finish-reason',
  'llm/response-format',
  'llm/media/upload',
  'llm/media/image-formats',
  'llm/requester/requester',
  'llm/toolCallIdNormalizer',
  'llm-omnicode/trait',
  'interaction/interaction',
  'interaction/machine',
  'interaction/facade',
  'utils/watch',
  'xstate2',
]);

const V2_ONLY_FIRST_SEGMENTS = new Set([
  'llm-adapter',
  'app',
  'workspace',
  'features',
  'state',
  'wire',
  'persistence',
  'os',
  'mcpCore',
  'errors',
  'debug',
  'program',
  'runtime',
  '_base',
]);

function isInside(root, absPath) {
  const rel = relative(root, absPath);
  return rel !== '' && !rel.startsWith('..');
}

function humanSubpathOf(specifier) {
  if (specifier.startsWith('#human/')) return specifier.slice('#human/'.length);
  if (specifier.startsWith(`${SELF_PACKAGE_PREFIX}human/`)) {
    return specifier.slice(`${SELF_PACKAGE_PREFIX}human/`.length);
  }
  return undefined;
}

function stripTs(path) {
  return path.endsWith('.ts') ? path.slice(0, -'.ts'.length) : path;
}

function featureNameOf(absFile) {
  const stripped = stripTs(absFile);
  if (!isInside(FEATURES_ROOT, stripped)) return undefined;
  const [first, second] = relative(FEATURES_ROOT, stripped).split(sep);
  if (first === undefined || second === undefined) return undefined;
  return first;
}

function featureDependencyViolation(absFile, targetAbs, specifier, dependencies) {
  const sourceFeature = featureNameOf(absFile);
  const targetFeature = featureNameOf(targetAbs);
  if (sourceFeature === undefined || targetFeature === undefined) return undefined;
  if (sourceFeature === targetFeature) return undefined;
  const declared = dependencies?.[sourceFeature];
  if (declared !== undefined && Object.hasOwn(declared, targetFeature)) return undefined;
  return `features must not import sibling features ('${specifier}') — '${sourceFeature}' may not import '${targetFeature}'; if the edge is intentional, declare it in FEATURE_DEPENDENCIES['${sourceFeature}'] with a rationale in packages/engine/scripts/check-import-boundaries.mjs`;
}

function resolveIntraV2(specifier, fromFile) {
  if (specifier.startsWith('#human/')) {
    return join(HUMAN_ROOT, specifier.slice('#human/'.length));
  }
  if (specifier.startsWith('#/')) {
    if (isInside(HUMAN_ROOT, fromFile)) {
      return join(HUMAN_ROOT, specifier.slice(2));
    }
    return join(SRC_ROOT, specifier.slice(2));
  }
  if (specifier.startsWith(SELF_PACKAGE_PREFIX)) {
    return join(SRC_ROOT, specifier.slice(SELF_PACKAGE_PREFIX.length));
  }
  if (specifier.startsWith('.')) {
    return resolve(dirname(fromFile), specifier);
  }
  return undefined;
}

const IMPORT_RE =
  /(?:import|export)\s+(?:type\s+)?(?:[^'";]*?\s+from\s+)?['"]([^'"]+)['"]|(?:import|require)\s*\(\s*['"]([^'"]+)['"]\s*\)/g;

export function checkSource(source, absFile, dependencies = FEATURE_DEPENDENCIES) {
  const violations = [];
  const inSrc = !relative(SRC_ROOT, absFile).startsWith('..');
  const inHuman = isInside(HUMAN_ROOT, absFile);
  const inAdapter =
    isInside(ADAPTER_ROOT, absFile) ||
    isInside(LOOP_MACHINE_ADAPTER_ROOT, absFile) ||
    isInside(SESSION_LIFECYCLE_ADAPTER_ROOT, absFile);

  let match;
  IMPORT_RE.lastIndex = 0;
  while ((match = IMPORT_RE.exec(source)) !== null) {
    const specifier = match[1] ?? match[2];
    if (!specifier) continue;
    const line = source.slice(0, match.index).split('\n').length;

    if (KOSONG_PATH_RE.test(specifier)) {
      violations.push(
        violation(
          absFile,
          line,
          RULE.kosongKernelDeleted,
          specifier,
          `the kosong kernel is deleted (${specifier}) — request/provider code lives in #human/llm, the v2 compatibility boundary is #/llm-adapter`,
        ),
      );
      continue;
    }

    if (!inSrc) continue;

    const targetAbs = resolveIntraV2(specifier, absFile);
    if (targetAbs !== undefined) {
      const basesInternal = basesInternalViolation(absFile, stripTs(targetAbs), specifier);
      if (basesInternal !== undefined) {
        violations.push(
          violation(absFile, line, RULE.protocolBaseInternal, specifier, basesInternal),
        );
      }
      const featureDependency = featureDependencyViolation(
        absFile,
        stripTs(targetAbs),
        specifier,
        dependencies,
      );
      if (featureDependency !== undefined) {
        violations.push(
          violation(absFile, line, RULE.featureDependency, specifier, featureDependency),
        );
      }
    }

    if (inHuman) {
      if (specifier.startsWith('#/')) {
        const first = specifier.slice(2).split('/')[0];
        if (first !== undefined && V2_ONLY_FIRST_SEGMENTS.has(first)) {
          violations.push(
            violation(
              absFile,
              line,
              RULE.humanEscapesKernel,
              specifier,
              `human must not import outside its kernel ('${specifier}') — human is the pure LLM/agent kernel: it never imports llm-adapter or v2 domains`,
            ),
          );
          continue;
        }
      }
      if (targetAbs !== undefined && !isInside(HUMAN_ROOT, targetAbs)) {
        violations.push(
          violation(
            absFile,
            line,
            RULE.humanEscapesKernel,
            specifier,
            `human must not import outside its kernel ('${specifier}') — human is the pure LLM/agent kernel: it never imports llm-adapter or v2 domains`,
          ),
        );
      }
      if (targetAbs !== undefined) {
        const traitBoundary = traitBoundaryViolation(absFile, stripTs(targetAbs), specifier);
        if (traitBoundary !== undefined) {
          violations.push(
            violation(absFile, line, RULE.formatTraitBoundary, specifier, traitBoundary),
          );
        }
      }
      continue;
    }

    const humanSub = humanSubpathOf(specifier);
    if (humanSub !== undefined && !inAdapter && !HUMAN_VOCABULARY.has(stripTs(humanSub))) {
      violations.push(
        violation(
          absFile,
          line,
          RULE.humanImplementationLeak,
          specifier,
          `only llm-adapter, agent/loop/machine and session/agentLifecycle may import the human implementation ('${specifier}') — v2 code outside those adapter layers is limited to the vocabulary modules (${[...HUMAN_VOCABULARY].join(', ')})`,
        ),
      );
    }
  }

  return violations;
}

export function checkFile(absFile) {
  return checkSource(readFileSync(absFile, 'utf8'), absFile);
}

function walk(dir) {
  const out = [];
  for (const entry of readdirSync(dir)) {
    if (entry === 'node_modules' || entry === 'dist') continue;
    const abs = join(dir, entry);
    const st = statSync(abs);
    if (st.isDirectory()) out.push(...walk(abs));
    else if (abs.endsWith('.ts')) out.push(abs);
  }
  return out;
}

export function checkTree() {
  const files = [...walk(SRC_ROOT), ...walk(TEST_ROOT)];
  return {
    files: files.length,
    violations: files.flatMap((file) => checkFile(file)),
  };
}

function normalizeBaselineFile(file) {
  return file.replaceAll('\\', '/').replace(/^\.\//, '');
}

function baselineFile(index, file) {
  if (typeof file !== 'string') {
    throw new Error(`import-boundary-baseline.json entries[${index}].file must be a string`);
  }
  const normalized = normalizeBaselineFile(file);
  if (
    normalized === '' ||
    normalized.startsWith('/') ||
    normalized.split('/').some((segment) => segment === '..' || segment === '.')
  ) {
    throw new Error(
      `import-boundary-baseline.json entries[${index}].file must be a package-relative POSIX path: ${JSON.stringify(file)}`,
    );
  }
  return normalized;
}

export function loadBaseline() {
  let parsed;
  try {
    parsed = JSON.parse(readFileSync(BASELINE_PATH, 'utf8'));
  } catch (error) {
    const reason = error instanceof Error ? error.message : String(error);
    throw new Error(`cannot read scripts/import-boundary-baseline.json: ${reason}`);
  }
  if (parsed === null || typeof parsed !== 'object' || !Array.isArray(parsed.entries)) {
    throw new Error(
      'scripts/import-boundary-baseline.json must be an object with an "entries" array',
    );
  }
  return parsed.entries.map((entry, index) => {
    if (entry === null || typeof entry !== 'object') {
      throw new Error(`import-boundary-baseline.json entries[${index}] must be an object`);
    }
    const { file, rule, specifier, reason } = entry;
    if (typeof rule !== 'string' || !RULE_IDS.has(rule)) {
      throw new Error(
        `import-boundary-baseline.json entries[${index}].rule is not a known rule id: ${JSON.stringify(rule)}`,
      );
    }
    if (typeof specifier !== 'string') {
      throw new Error(
        `import-boundary-baseline.json entries[${index}].specifier must be a string`,
      );
    }
    if (typeof reason !== 'string' || reason.trim() === '') {
      throw new Error(`import-boundary-baseline.json entries[${index}].reason must be non-empty`);
    }
    return { file: baselineFile(index, file), rule, specifier, reason };
  });
}

export function partitionViolations(violations, baseline) {
  const pending = [...baseline];
  const baselined = [];
  const unexpected = [];
  for (const current of violations) {
    const file = toRelativePosix(current.file);
    const index = pending.findIndex(
      (entry) =>
        entry.file === file && entry.rule === current.rule && entry.specifier === current.specifier,
    );
    if (index === -1) {
      unexpected.push(current);
      continue;
    }
    pending.splice(index, 1);
    baselined.push(current);
  }
  return { baselined, unexpected, stale: pending };
}

function describeViolation(v) {
  return `${toRelativePosix(v.file)}:${v.line} [${v.rule}] ${v.message}`;
}

function main() {
  let baseline;
  try {
    baseline = loadBaseline();
  } catch (error) {
    console.error(
      `check-import-boundaries: ${error instanceof Error ? error.message : String(error)}`,
    );
    return 1;
  }

  const { files, violations } = checkTree();
  const { baselined, unexpected, stale } = partitionViolations(violations, baseline);

  if (unexpected.length === 0 && stale.length === 0) {
    console.log(`check-import-boundaries: OK (${files} files, ${baselined.length} baselined)`);
    return 0;
  }

  for (const current of unexpected) {
    console.error(describeViolation(current));
  }
  for (const entry of stale) {
    console.error(
      `check-import-boundaries: stale baseline entry ${entry.file} [${entry.rule}] '${entry.specifier}' — no matching violation; delete it from scripts/import-boundary-baseline.json`,
    );
  }
  const staleLabel = stale.length === 1 ? 'entry' : 'entries';
  console.error(
    `\ncheck-import-boundaries: ${unexpected.length} unexpected violation(s), ${stale.length} stale baseline ${staleLabel}`,
  );
  return 1;
}

const isMain = process.argv[1] && resolve(process.argv[1]) === import.meta.filename;
if (isMain) {
  process.exit(main());
}
