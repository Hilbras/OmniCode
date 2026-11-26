/** Font loading for the families the app bundles.
 *
 *  The @font-face rules live in `@hilbras/app-ui/fonts.css` (imported once by
 *  the app shell), so there is no per-family dynamic CSS import to do here:
 *  this module only makes the browser actually rasterise a family that the
 *  user just picked, which avoids a visible reflow when the weight arrives
 *  mid-render. Families that are not bundled resolve immediately. */

const BUNDLED_FAMILIES = new Set([
  'Schibsted Grotesk Variable',
  'Noto Sans SC Variable',
  'JetBrains Mono Variable',
]);

const loading = new Map<string, Promise<void>>();

export function loadBundledFont(family: string): Promise<void> {
  if (!BUNDLED_FAMILIES.has(family)) return Promise.resolve();
  const existing = loading.get(family);
  if (existing !== undefined) return existing;
  const pending = (globalThis.document?.fonts?.load(`1em "${family}"`) ?? Promise.resolve()).then(
    () => undefined,
    () => undefined,
  );
  loading.set(family, pending);
  return pending;
}

export function loadBundledFonts(families: readonly string[]): void {
  for (const family of families) void loadBundledFont(family);
}