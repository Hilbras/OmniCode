import type { Plugin, UserConfig } from 'vite';
import vue from '@vitejs/plugin-vue';
import Icons from 'unplugin-icons/vite';
import { FileSystemIconLoader } from 'unplugin-icons/loaders';
import { execFileSync } from 'node:child_process';

const RAW_ICON_PREFIX = '\0omnicode-raw-icon:';

/** The repo commit the bundle is built from (full sha; '' when git is
    unavailable — e.g. an exported source tree). Used by the debug menu's
    build info. */
function resolveCommitSha(): string {
  try {
    return execFileSync('git', ['rev-parse', 'HEAD'], { encoding: 'utf8' }).trim();
  } catch {
    return '';
  }
}

/** The branch the bundle is built from ('' when unknown). CI checkouts are
    detached, so GitHub's GITHUB_REF_NAME wins there; locally it is the
    current checkout's branch. Shown as the debug pill's label. */
function resolveBranch(): string {
  const fromEnv = process.env['GITHUB_REF_NAME'];
  if (typeof fromEnv === 'string' && fromEnv.trim() !== '') {
    return fromEnv.trim();
  }
  try {
    return execFileSync('git', ['symbolic-ref', '--short', 'HEAD'], { encoding: 'utf8' }).trim();
  } catch {
    return '';
  }
}

function rawIconPlugin(icons: Plugin): Plugin {
  return {
    name: 'omnicode-raw-icons',
    enforce: 'pre',
    resolveId(id) {
      if (/^(?:\/?~icons\/|virtual[:/]icons\/).+[?&]raw(?:[=&]|$)/.test(id)) {
        return `${RAW_ICON_PREFIX}${encodeURIComponent(id)}`;
      }
      return null;
    },
    async load(id) {
      if (!id.startsWith(RAW_ICON_PREFIX) || typeof icons.load !== 'function') {
        return null;
      }
      return icons.load.call(this, decodeURIComponent(id.slice(RAW_ICON_PREFIX.length)));
    },
  };
}

export interface OmnicodeRendererViteOptions {
  readonly root: string;
  readonly iconsDir: string;
  /** Extra unplugin-icons custom collections, keyed by collection name. */
  readonly iconCollections?: Record<string, string>;
  readonly defines?: Record<string, string>;
  readonly target?: string;
}

export function omnicodeRendererViteConfig(opts: OmnicodeRendererViteOptions): UserConfig {
  const { root, iconsDir, defines, target = 'es2022' } = opts;
  const customCollections: Record<string, ReturnType<typeof FileSystemIconLoader>> = {
    omnicode: FileSystemIconLoader(iconsDir),
  };
  for (const [name, dir] of Object.entries(opts.iconCollections ?? {})) {
    customCollections[name] = FileSystemIconLoader(dir);
  }
  const iconPlugins = [
    Icons({
      compiler: 'vue3',
      customCollections,
    }),
  ].flat();
  const icons = iconPlugins.find(
    (plugin): plugin is Plugin => plugin.name === 'unplugin-icons' && typeof plugin.load === 'function',
  );
  if (!icons) throw new Error('unplugin-icons did not provide a load hook');
  return {
    root,
    plugins: [
      vue(),
      rawIconPlugin(icons),
      ...iconPlugins,
    ],
    define: {
      // Bundle build time (ISO), shown as "build time" in settings → advanced.
      // Evaluated once when this config is loaded (dev server start / build
      // start). Provided by the preset so the web and desktop renderers —
      // which share the components referencing it — stay in lockstep.
      __OMNICODE_BUILD_TIME__: JSON.stringify(new Date().toISOString()),
      // Bundle source commit (full sha, '' when unavailable) — the debug
      // menu's build info.
      __OMNICODE_COMMIT_SHA__: JSON.stringify(resolveCommitSha()),
      // Bundle source branch ('' when unknown) — the debug pill's label.
      __OMNICODE_BRANCH__: JSON.stringify(resolveBranch()),
      ...defines,
    },
    build: {
      target,
    },
    worker: {
      format: 'es',
    },
  };
}
