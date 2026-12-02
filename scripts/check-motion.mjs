#!/usr/bin/env node
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const file = resolve('apps/omnicode-web/src/motion.css');
const source = readFileSync(file, 'utf8');
const layoutPattern = /(?:^|[\s,])(width|height|top|left|right|bottom|margin(?:-[a-z]+)?|padding(?:-[a-z]+)?|inset)(?=[\s,]|$)/u;

const failures = [];
const lines = source.split('\n');
let declaration = null;
let startLine = 0;
lines.forEach((line, index) => {
  if (declaration === null) {
    const match = /\b(?:transition|animation)(?:-property)?\s*:\s*([^;]*)/u.exec(line);
    if (match === null) return;
    declaration = match[1];
    startLine = index + 1;
  } else {
    declaration += ` ${line.replace(/[;{].*$/u, '')}`;
  }
  if (!line.includes(';')) return;
  if (layoutPattern.test(declaration)) {
    failures.push(`${startLine}: animates a layout property: ${declaration.trim()}`);
  }
  declaration = null;
});

if (failures.length > 0) {
  for (const failure of failures) console.error(`motion guard: ${failure}`);
  process.exit(1);
}
console.log('motion guard: transitions use transform/opacity/color only');
