#!/usr/bin/env node
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { join, relative } from 'node:path';

const ROOT = process.cwd();

const RULES = [
  {
    from: 'packages/app-core',
    forbidden: ['app-client', 'app-components', 'app-composer', 'app-ui', 'app-markdown'],
    manifests: ['dependencies', 'peerDependencies', 'optionalDependencies'],
  },
  {
    from: 'packages/app-client',
    forbidden: ['app-components'],
    manifests: ['dependencies', 'peerDependencies', 'optionalDependencies'],
  },
  {
    from: 'packages/app-composer',
    forbidden: ['app-client'],
    manifests: ['dependencies', 'devDependencies', 'peerDependencies', 'optionalDependencies'],
  },
];

function sourceFiles(dir) {
  if (!existsSync(dir)) return [];
  const out = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) {
      out.push(...sourceFiles(path));
    } else if (/\.(?:[cm]?[jt]sx?|vue)$/.test(entry.name) && !entry.name.endsWith('.d.ts')) {
      out.push(path);
    }
  }
  return out;
}

function importedSpecifiers(text) {
  const specifiers = [];
  const patterns = [
    /(?:import|export)\s+(?:type\s+)?(?:[^'"]*?\s+from\s+)?['"]([^'"]+)['"]/g,
    /import\(\s*['"]([^'"]+)['"]\s*\)/g,
  ];
  for (const pattern of patterns) {
    for (const match of text.matchAll(pattern)) specifiers.push(match[1]);
  }
  return specifiers;
}

const failures = [];

for (const rule of RULES) {
  const fromDir = join(ROOT, rule.from);
  if (!existsSync(join(fromDir, 'package.json'))) {
    failures.push(`${rule.from}: package.json is missing`);
    continue;
  }
  const manifest = JSON.parse(readFileSync(join(fromDir, 'package.json'), 'utf8'));
  const fromName = manifest.name;
  for (const field of rule.manifests) {
    for (const dependency of Object.keys(manifest[field] ?? {})) {
      for (const forbidden of rule.forbidden) {
        if (dependency === `@hilbras/${forbidden}`) {
          failures.push(`${rule.from}/package.json: ${field} must not depend on ${dependency}`);
        }
      }
    }
  }

  for (const file of sourceFiles(join(fromDir, 'src'))) {
    const text = readFileSync(file, 'utf8');
    for (const specifier of importedSpecifiers(text)) {
      for (const forbidden of rule.forbidden) {
        if (specifier === `@hilbras/${forbidden}` || specifier.startsWith(`@hilbras/${forbidden}/`)) {
          failures.push(`${relative(ROOT, file)}: ${fromName} must not import ${specifier}`);
        }
      }
      if (specifier.startsWith('apps/')) {
        failures.push(`${relative(ROOT, file)}: ${fromName} must not import ${specifier}`);
      }
    }
  }
}

if (failures.length > 0) {
  console.error('app layering check: FAILED');
  for (const failure of failures) console.error(`- ${failure}`);
  process.exit(1);
}

console.log(`app layering check: OK (${RULES.length} package rules)`);
