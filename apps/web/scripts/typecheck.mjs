// vue-tsc is hoisted to the root workspace, where TypeScript 7 no longer
// exports `typescript/lib/tsc`; resolve the web-local TypeScript (5.x) and
// hand its tsc path to vue-tsc explicitly.
import { createRequire } from 'node:module';
import path from 'node:path';

const require = createRequire(import.meta.url);
const tsc = path.join(path.dirname(require.resolve('typescript/package.json')), 'lib', 'tsc.js');
require('vue-tsc').run(tsc);
