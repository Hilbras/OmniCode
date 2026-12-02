import { readFileSync } from 'node:fs';
import { copyFile, mkdir, readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { defineConfig, type Plugin, type UserConfig } from 'vite';
import { omnicodeRendererViteConfig } from '@hilbras/vite-preset';
import { FILE_ICON_NAMES } from './src/vendor/app-components/src/chat/tool-calls/fileIcon';
import { SUPPORTED_CODE_LANGUAGES } from './src/vendor/app-core/src/lib/codeLanguage';
import { bundledLanguagesInfo } from 'shiki/langs';

const root = fileURLToPath(new URL('./src', import.meta.url));
const materialIconsDir = fileURLToPath(new URL('../../public/material-icons', import.meta.url));
const outDir = fileURLToPath(new URL('./dist', import.meta.url));
const vendorDir = fileURLToPath(new URL('./src/vendor', import.meta.url));
const webPort = Number(process.env['WEB_PORT']) || 5175;
const serverTarget = process.env['OMNICODE_SERVER_URL'] || 'http://127.0.0.1:58627';

function packageVersion(url: URL): string {
  const parsed: unknown = JSON.parse(readFileSync(url, 'utf8'));
  const version = (parsed as { version?: unknown }).version;
  return typeof version === 'string' ? version : '0.0.0';
}

const webPackageVersion = packageVersion(new URL('./package.json', import.meta.url));
const desktopPackageVersion = packageVersion(new URL('../omnicode-desktop/package.json', import.meta.url));

const iconsDir = fileURLToPath(
  new URL('./src/vendor/app-client/src/icons/omnicode', import.meta.url),
);

const fileIconNames = new Set(FILE_ICON_NAMES);

function rcDevicesStubPlugin(): Plugin {
  return {
    name: 'omnicode-rc-devices-stub',
    configureServer(server) {
      if (process.env['KIMI_RC_DEVICES_STUB'] !== '1') return;
      server.middlewares.use('/v1/remote/devices', (_req, res) => {
        res.setHeader('Content-Type', 'application/json');
        res.end(JSON.stringify({ devices: [], max_devices: 5 }));
      });
    },
  };
}

function materialIconsPlugin(): Plugin {
  let resolvedOutDir = '';
  return {
    name: 'omnicode-material-icons',
    configResolved(config) {
      resolvedOutDir = config.build.outDir;
    },
    configureServer(server) {
      server.middlewares.use('/material-icons', (req, res, next) => {
        const raw = (req.url ?? '').split('?')[0] ?? '';
        const name = decodeURIComponent(raw.replace(/^\/+/, ''));
        if (!/^[a-z0-9._-]+\.svg$/iu.test(name) || name.includes('..')) {
          next();
          return;
        }
        if (!fileIconNames.has(name.replace(/\.svg$/iu, ''))) {
          next();
          return;
        }
        void readFile(join(materialIconsDir, name))
          .then((data) => {
            res.setHeader('Content-Type', 'image/svg+xml; charset=utf-8');
            res.setHeader('Cache-Control', 'public, max-age=3600');
            res.end(data);
          })
          .catch(() => {
            next();
          });
      });
    },
    async writeBundle(options) {
      const dir = options.dir ?? resolvedOutDir;
      if (dir === '') return;
      const target = join(dir, 'material-icons');
      await mkdir(target, { recursive: true });
      for (const name of fileIconNames) {
        await copyFile(join(materialIconsDir, `${name}.svg`), join(target, `${name}.svg`));
      }
    },
  };
}

const supportedLanguageIds = new Set<string>(SUPPORTED_CODE_LANGUAGES);
const shikiLanguageAllowlist = new Set<string>();
for (const info of bundledLanguagesInfo) {
  const ids: readonly string[] = [info.id, ...(info.aliases ?? [])];
  if (ids.some((id) => supportedLanguageIds.has(id))) {
    shikiLanguageAllowlist.add(info.id);
  }
}
const shikiThemeAllowlist = new Set(['github-dark', 'github-light']);
const shikiAssetPattern = /[\\/]@shikijs[\\/](langs|themes)[\\/]dist[\\/]([^\\/]+)\.mjs$/u;

function pruneShikiAssetsPlugin(): Plugin {
  return {
    name: 'omnicode-prune-shiki-assets',
    apply: 'build',
    generateBundle(_options, bundle) {
      let pruned = 0;
      let keptAllowed = 0;
      for (const [fileName, output] of Object.entries(bundle)) {
        if (output.type !== 'chunk') continue;
        const id = output.facadeModuleId;
        if (id === null) continue;
        const match = shikiAssetPattern.exec(id);
        if (match === null) continue;
        const kind = match[1];
        const name = match[2];
        if (kind === undefined || name === undefined) continue;
        const allowed = kind === 'langs'
          ? shikiLanguageAllowlist.has(name)
          : shikiThemeAllowlist.has(name);
        if (allowed) {
          keptAllowed += 1;
          continue;
        }
        delete bundle[fileName];
        pruned += 1;
      }
      if (pruned > 0) {
        process.stdout.write(
          `[bundle] shiki assets kept=${keptAllowed} pruned=${pruned}\n`,
        );
      }
    },
  };
}

function analyzeBundlePlugin(): Plugin {
  return {
    name: 'omnicode-analyze-bundle',
    apply: 'build',
    generateBundle(_options, bundle) {
      if (process.env['OMNICODE_ANALYZE'] !== '1') return;
      const chunks = new Map<string, { size: number; initial: boolean; modules: Map<string, number> }>();
      for (const output of Object.values(bundle)) {
        if (output.type !== 'chunk') continue;
        chunks.set(output.fileName, { size: output.code.length, initial: output.isEntry, modules: new Map() });
      }
      let changed = true;
      while (changed) {
        changed = false;
        for (const output of Object.values(bundle)) {
          if (output.type !== 'chunk') continue;
          const chunk = chunks.get(output.fileName);
          if (chunk === undefined) continue;
          for (const imported of output.imports) {
            const target = chunks.get(imported);
            if (target !== undefined && chunk.initial && !target.initial) {
              target.initial = true;
              changed = true;
            }
          }
        }
      }
      for (const output of Object.values(bundle)) {
        if (output.type !== 'chunk') continue;
        const chunk = chunks.get(output.fileName);
        if (chunk === undefined) continue;
        for (const [id, mod] of Object.entries(output.modules)) {
          chunk.modules.set(id, mod.renderedLength);
        }
      }
      const rows = [...chunks.entries()]
        .filter(([, chunk]) => chunk.initial)
        .flatMap(([file, chunk]) => [...chunk.modules.entries()].map(([id, size]) => ({ file, id, size })))
        .sort((a, b) => b.size - a.size);
      process.stdout.write(`[analyze] initial modules (${rows.length})\n`);
      for (const row of rows.slice(0, 45)) {
        const name = row.id.replace(/^.*node_modules\//, '').replace(/^.*\/src\//, 'src/');
        process.stdout.write(`[analyze] ${String(Math.round(row.size / 1024)).padStart(5)} KB ${row.file} ${name}\n`);
      }
      const sharedBrowser = rows
        .filter((row) => row.id.includes('/shared/browser'))
        .map((row) => `${String(Math.round(row.size / 1024)).padStart(5)} KB ${row.id.replace(/^.*\/shared\//, 'shared/')}`);
      if (sharedBrowser.length > 0) {
        process.stdout.write(`[analyze] initial shared browser modules:\n${sharedBrowser.join('\n')}\n`);
      }
      const typeboxIndex = rows.find((row) => row.id.endsWith('typebox/build/index.mjs'));
      if (typeboxIndex !== undefined) {
        const info = this.getModuleInfo(typeboxIndex.id);
        const importers = (info?.importers ?? []).map((id) => id.replace(/^.*\/shared\//, 'shared/').replace(/^.*\/src\//, 'src/'));
        process.stdout.write(`[analyze] typebox index importers: ${JSON.stringify(importers)}\n`);
      }
      const seen = new Set<string>();
      const groups = new Map<string, number>();
      for (const row of rows) {
        const nm = /node_modules\/(?:\.pnpm\/[^/]+\/node_modules\/)?((?:@[^/]+\/)?[^/]+)\//.exec(row.id);
        const key = nm === null
          ? row.id.replace(/^.*\/src\//, 'src/').split('/').slice(0, 2).join('/')
          : `pkg:${nm[1]}`;
        groups.set(key, (groups.get(key) ?? 0) + row.size);
      }
      const groupRows = [...groups.entries()].sort((a, b) => b[1] - a[1]).slice(0, 30);
      for (const [key, size] of groupRows) {
        process.stdout.write(`[analyze] group ${String(Math.round(size / 1024)).padStart(5)} KB ${key}\n`);
      }
      const walk = (start: string): string[] => {
        const path: string[] = [];
        let current: string | undefined = start;
        const visited = new Set<string>();
        while (current !== undefined && !visited.has(current)) {
          visited.add(current);
          path.push(current.replace(/^.*node_modules\//, 'node_modules/').replace(/^.*\/src\//, 'src/'));
          current = this.getModuleInfo(current)?.importers[0];
        }
        return path;
      };
      for (const row of rows) {
        const isInteresting =
          row.id.includes('app-markdown/src/Markdown.vue') ||
          row.id.includes('photoswipe.esm') ||
          row.id.endsWith('app-client/src/lib/mediaPreview.ts') ||
          row.id.includes('/typebox/') ||
          row.id.includes('micromark-core-commonmark') ||
          row.id.includes('/semver/');
        if (!isInteresting || seen.has(row.id)) continue;
        seen.add(row.id);
        process.stdout.write(`[analyze] chain: ${walk(row.id).join(' <- ')}\n`);
      }
    },
  };
}

const preset = omnicodeRendererViteConfig({
  root,
  iconsDir,
  iconCollections: { omnicode: iconsDir },
  defines: {
    __KIMI_DEV_PROXY_TARGET__: JSON.stringify(serverTarget),
    __KIMI_CLIENT_VERSION__: JSON.stringify(webPackageVersion),
    __KIMI_CODE_DESKTOP__: JSON.stringify(false),
    __KIMI_CORE_REF__: JSON.stringify(''),
    __KIMI_DEV_BACKENDS__: JSON.stringify({
      default: serverTarget,
      multi: serverTarget,
    }),
  },
});

const emptyComponentStub = fileURLToPath(
  new URL('./src/web-stubs/EmptyComponent.vue', import.meta.url),
);

export const baseConfig: UserConfig = {
  ...preset,
  resolve: {
    ...preset.resolve,
    alias: [
      { find: /^@vendor\/app-ui$/, replacement: fileURLToPath(new URL('./src/vendor/app-ui/src/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-ui\/style\.css$/, replacement: fileURLToPath(new URL('./src/vendor/app-ui/src/style.css', import.meta.url)) },
      { find: /^@vendor\/app-components$/, replacement: fileURLToPath(new URL('./src/vendor/app-components/src/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-components\/support$/, replacement: fileURLToPath(new URL('./src/vendor/app-components/src/support.ts', import.meta.url)) },
      { find: /^@vendor\/app-composer$/, replacement: fileURLToPath(new URL('./src/vendor/app-composer/src/public.ts', import.meta.url)) },
      { find: /^@vendor\/app-composer\/model$/, replacement: fileURLToPath(new URL('./src/vendor/app-composer/src/model/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-composer\/runtime$/, replacement: fileURLToPath(new URL('./src/vendor/app-composer/src/runtime/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-composer\/features\/attachment$/, replacement: fileURLToPath(new URL('./src/vendor/app-composer/src/features/attachment/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-composer\/features\/mention$/, replacement: fileURLToPath(new URL('./src/vendor/app-composer/src/features/mention/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-composer\/features\/quote$/, replacement: fileURLToPath(new URL('./src/vendor/app-composer/src/features/quote/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-composer\/features\/pasted-text$/, replacement: fileURLToPath(new URL('./src/vendor/app-composer/src/features/pasted-text/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-composer\/features\/browser-reference$/, replacement: fileURLToPath(new URL('./src/vendor/app-composer/src/features/browser-reference/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-composer\/transcript$/, replacement: fileURLToPath(new URL('./src/vendor/app-composer/src/transcript/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-markdown$/, replacement: fileURLToPath(new URL('./src/vendor/app-markdown/src/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-markdown\/codeScrollbars\.css$/, replacement: fileURLToPath(new URL('./src/vendor/app-markdown/src/codeScrollbars.css', import.meta.url)) },
      { find: /^@vendor\/app-markdown\/lib\/codeScrollbars$/, replacement: fileURLToPath(new URL('./src/vendor/app-markdown/src/lib/codeScrollbars.ts', import.meta.url)) },
      { find: /^@vendor\/app-markdown\/lib\/filePathLinks$/, replacement: fileURLToPath(new URL('./src/vendor/app-markdown/src/lib/filePathLinks.ts', import.meta.url)) },
      { find: /^@vendor\/app-markdown\/lib\/tableWide$/, replacement: fileURLToPath(new URL('./src/vendor/app-markdown/src/lib/tableWide.ts', import.meta.url)) },
      { find: /^@vendor\/app-core$/, replacement: fileURLToPath(new URL('./src/vendor/app-core/src/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-core\/api$/, replacement: fileURLToPath(new URL('./src/vendor/app-core/src/api/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-core\/client$/, replacement: fileURLToPath(new URL('./src/vendor/app-core/src/client/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-core\/client\/types$/, replacement: fileURLToPath(new URL('./src/vendor/app-core/src/client/types.ts', import.meta.url)) },
      { find: /^@vendor\/app-core\/contracts$/, replacement: fileURLToPath(new URL('./src/vendor/app-core/src/contracts.ts', import.meta.url)) },
      { find: /^@vendor\/app-core\/conversation$/, replacement: fileURLToPath(new URL('./src/vendor/app-core/src/conversation/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-core\/lib$/, replacement: fileURLToPath(new URL('./src/vendor/app-core/src/lib/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-core\/preview$/, replacement: fileURLToPath(new URL('./src/vendor/app-core/src/lib/purePreview.ts', import.meta.url)) },
      { find: /^@vendor\/app-core\/browser-panel-state$/, replacement: fileURLToPath(new URL('./src/vendor/app-core/src/client/browserPanelState.ts', import.meta.url)) },
      { find: /^@vendor\/app-core\/native-menu$/, replacement: fileURLToPath(new URL('./src/vendor/app-core/src/nativeMenu.ts', import.meta.url)) },
      { find: /^@vendor\/app-core\/browser-reference$/, replacement: fileURLToPath(new URL('./src/vendor/app-core/src/browserReference.ts', import.meta.url)) },
      { find: /^@vendor\/app-core\/shortcut-keys$/, replacement: fileURLToPath(new URL('./src/vendor/app-core/src/lib/shortcutKeys.ts', import.meta.url)) },
      { find: /^@vendor\/app-client$/, replacement: fileURLToPath(new URL('./src/vendor/app-client/src/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-client\/client$/, replacement: fileURLToPath(new URL('./src/vendor/app-client/src/client/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-client\/composables$/, replacement: fileURLToPath(new URL('./src/vendor/app-client/src/composables/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-client\/contracts$/, replacement: fileURLToPath(new URL('./src/vendor/app-client/src/contracts.ts', import.meta.url)) },
      { find: /^@vendor\/app-client\/icons$/, replacement: fileURLToPath(new URL('./src/vendor/app-client/src/icons/icons.ts', import.meta.url)) },
      { find: /^@vendor\/app-client\/lib$/, replacement: fileURLToPath(new URL('./src/vendor/app-client/src/lib/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-client\/panel$/, replacement: fileURLToPath(new URL('./src/vendor/app-client/src/panel/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-client\/stores$/, replacement: fileURLToPath(new URL('./src/vendor/app-client/src/stores/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-client\/testing$/, replacement: fileURLToPath(new URL('./src/vendor/app-client/src/testing/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-client\/trace$/, replacement: fileURLToPath(new URL('./src/vendor/app-client/src/lib/trace.ts', import.meta.url)) },
      { find: /^@vendor\/app-i18n$/, replacement: fileURLToPath(new URL('./src/vendor/app-i18n/src/index.ts', import.meta.url)) },
      { find: /^@vendor\/app-i18n\/browser$/, replacement: fileURLToPath(new URL('./src/vendor/app-i18n/src/browser.ts', import.meta.url)) },
      {
        find: /^.*\/terminal\/(TerminalPanel|TerminalDropZone|TerminalResizeHandle|PanelTermTab)\.vue$/,
        replacement: emptyComponentStub,
      },
      { find: /^.*\/browser\/PanelBrowserTab\.vue$/, replacement: emptyComponentStub },
      { find: /^.*\/TerminalFontPreview\.vue$/, replacement: emptyComponentStub },
      {
        find: /^.*\/lib\/remoteControlQr$/,
        replacement: fileURLToPath(new URL('./src/web-stubs/remoteControlQr.ts', import.meta.url)),
      },
    ],
  },
  plugins: [
    ...(preset.plugins ?? []),
    rcDevicesStubPlugin(),
    materialIconsPlugin(),
    pruneShikiAssetsPlugin(),
    analyzeBundlePlugin(),
    {
      name: 'omnicode-web-html-variant',
      transformIndexHtml(html) {
        return html.replace('<title>OmniCode</title>', '<title>OmniCode Web</title>');
      },
    },
  ],
  assetsInclude: ['**/*.riv', '**/rive.wasm', '**/rive_fallback.wasm'],
  build: {
    ...preset.build,
    outDir,
    emptyOutDir: true,
    manifest: true,
    rollupOptions: {
      ...preset.build?.rollupOptions,
      treeshake: {
        moduleSideEffects: (id: string) => id.endsWith('.css') || !id.includes('/src/vendor/'),
      },
    },
  },
  server: {
    port: webPort,
    strictPort: false,
    proxy: {
      '/api/v1': { target: serverTarget, changeOrigin: true, ws: true },
      '/api/v2': { target: serverTarget, changeOrigin: true },
    },
  },
  preview: {
    port: Number(process.env['WEB_PREVIEW_PORT']) || 4175,
    proxy: {
      '/api/v1': { target: serverTarget, changeOrigin: true, ws: true },
      '/api/v2': { target: serverTarget, changeOrigin: true },
    },
  },
};

export interface OmnicodeWebViteConfigOptions {
  readonly desktop?: boolean;
  readonly outDir?: string;
  readonly title?: string;
  readonly port?: number;
  readonly strictPort?: boolean;
}

export function createOmnicodeWebViteConfig(
  opts: OmnicodeWebViteConfigOptions = {},
): UserConfig {
  const title = opts.title ?? 'OmniCode Web';
  const alias = Array.isArray(baseConfig.resolve?.alias)
    ? baseConfig.resolve.alias.filter(
        (entry) => (entry as { replacement?: string }).replacement !== emptyComponentStub,
      )
    : baseConfig.resolve?.alias;
  return {
    ...baseConfig,
    ...(opts.desktop === true
      ? { resolve: { ...baseConfig.resolve, alias } }
      : {}),
    define: {
      ...(baseConfig.define ?? {}),
      __KIMI_CLIENT_VERSION__: JSON.stringify(
        opts.desktop === true ? desktopPackageVersion : webPackageVersion,
      ),
      __KIMI_CODE_DESKTOP__: JSON.stringify(opts.desktop === true),
    },
    plugins: [
      ...(baseConfig.plugins ?? []).filter(
        (plugin) => (plugin as { name?: string }).name !== 'omnicode-web-html-variant',
      ),
      {
        name: 'omnicode-web-html-variant',
        transformIndexHtml(html) {
          return html.replace('<title>OmniCode</title>', `<title>${title}</title>`);
        },
      },
    ],
    build: {
      ...baseConfig.build,
      outDir: opts.outDir ?? outDir,
      emptyOutDir: true,
    },
    server: {
      ...baseConfig.server,
      ...(opts.port === undefined ? {} : { port: opts.port }),
      ...(opts.strictPort === undefined ? {} : { strictPort: opts.strictPort }),
    },
  };
}

export default defineConfig(createOmnicodeWebViteConfig());
