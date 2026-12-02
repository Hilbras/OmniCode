// packages/app-core/src/lib/desktopFlag.ts
//
// Detects whether the web UI is running inside the Omnicode Desktop app, and on
// which platform.
//
// The desktop app shares the local omnicode daemon with the CLI / browser / TUI, so
// the web bundle it displays may be served by an already-running external daemon
// (not the one bundled inside the app). A purely build-time flag is therefore
// unreliable. Instead, the desktop app appends `?omnicode_desktop=1&platform=<os>`
// to the URL it loads (see apps/omnicode-desktop/src/main/index.ts); we persist
// those values in sessionStorage so they survive any in-app navigation or
// redirect that drops the query string. The compile-time __OMNICODE_WEB_DESKTOP__
// is kept as an additional signal for the case where the web bundle itself was
// built for the desktop.

const QUERY_KEY = 'omnicode_desktop';
const PLATFORM_KEY = 'platform';
const NATIVE_TITLEBAR_KEY = 'omnicode_native_titlebar';
const STORAGE_KEY = 'omnicode-desktop';
const PLATFORM_STORAGE_KEY = 'omnicode-desktop-platform';
const NATIVE_TITLEBAR_STORAGE_KEY = 'omnicode-native-titlebar';

interface DesktopEnv {
  isDesktop: boolean;
  platform: string | null;
  nativeTitleBar: boolean;
}

function detect(): DesktopEnv {
  // `__OMNICODE_WEB_DESKTOP__` is injected by Vite `define`, but that replacement
  // is not applied in the dev server (see api/config.ts, which guards its own
  // defines the same way). Read it off `globalThis` so the flag needs no ambient
  // declaration in every consumer package; fall back to `false` so a plain
  // browser dev session doesn't throw a ReferenceError on startup. The runtime
  // query-string / sessionStorage signals below still detect the desktop app
  // when present.
  const injectedDesktop = (globalThis as { __OMNICODE_WEB_DESKTOP__?: boolean })
    .__OMNICODE_WEB_DESKTOP__;
  let desktop = injectedDesktop === true;
  let platform: string | null = null;
  let nativeTitleBar = false;
  try {
    const params = new URLSearchParams(window.location.search);
    if (params.has(QUERY_KEY)) {
      sessionStorage.setItem(STORAGE_KEY, '1');
      desktop = true;
    } else {
      desktop = desktop || sessionStorage.getItem(STORAGE_KEY) === '1';
    }
    const qPlatform = params.get(PLATFORM_KEY);
    if (qPlatform) {
      sessionStorage.setItem(PLATFORM_STORAGE_KEY, qPlatform);
      platform = qPlatform;
    } else {
      platform = sessionStorage.getItem(PLATFORM_STORAGE_KEY);
    }
    const qNativeTitleBar = params.get(NATIVE_TITLEBAR_KEY);
    if (qNativeTitleBar) {
      sessionStorage.setItem(NATIVE_TITLEBAR_STORAGE_KEY, qNativeTitleBar);
      nativeTitleBar = qNativeTitleBar === '1';
    } else {
      nativeTitleBar = sessionStorage.getItem(NATIVE_TITLEBAR_STORAGE_KEY) === '1';
    }
  } catch {
    // sessionStorage may be unavailable (e.g. private mode) — fall back to the
    // compile-time flag only.
  }
  return { isDesktop: desktop, platform, nativeTitleBar };
}

const env = detect();

/** True when a desktop preload bridge is present. The bridge is the reliable
 *  signal for optional desktop-only capabilities; the URL flag below is the
 *  signal for layout. Checked at call time so a late-injected bridge is seen. */
export function hasDesktopBridge(): boolean {
  const global = globalThis as { omnicodeDesktop?: unknown; kimiDesktop?: unknown };
  if (global.omnicodeDesktop !== undefined || global.kimiDesktop !== undefined) return true;
  if (typeof window === 'undefined') return false;
  const bridged = window as { omnicodeDesktop?: unknown; kimiDesktop?: unknown };
  return bridged.omnicodeDesktop !== undefined || bridged.kimiDesktop !== undefined;
}

/** True when running inside the Omnicode Desktop app (any platform). */
export const isDesktop = env.isDesktop;

/** True only on macOS desktop — used to reserve space for the floating traffic
 *  lights when the window uses `titleBarStyle: 'hiddenInset'`. */
export const isMacosDesktop = env.isDesktop && env.platform === 'darwin';

/** True only inside the Windows desktop shell. */
export const isWindowsDesktop = env.isDesktop && env.platform === 'win32';

/** True only inside the Linux desktop shell. */
export const isLinuxDesktop = env.isDesktop && env.platform === 'linux';

/** True when the desktop window keeps the OS-drawn title bar, so the renderer
 *  must NOT reserve a title-bar strip of its own. */
export const prefersNativeTitleBar = env.nativeTitleBar;

/** True when the renderer draws its own title bar (Windows always; Linux
 *  unless the app asked for the native one). */
export const hasCustomTitleBar = isWindowsDesktop || (isLinuxDesktop && !env.nativeTitleBar);
