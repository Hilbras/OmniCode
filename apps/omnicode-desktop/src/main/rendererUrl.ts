export const RENDERER_SCHEME = 'app';

export const RENDERER_HOST = 'renderer';

export const DEFAULT_RENDERER_BASE = `${RENDERER_SCHEME}://${RENDERER_HOST}/index.html`;

export interface RendererUrlOptions {
  readonly origin: string;
  readonly token?: string | undefined;
  readonly platform: NodeJS.Platform;
  readonly base?: string | undefined;
  readonly nativeTitleBar?: boolean | undefined;
  readonly onboarded?: boolean | undefined;
}

export function buildRendererUrl(options: RendererUrlOptions): string {
  const url = new URL(options.base ?? DEFAULT_RENDERER_BASE);
  const params = url.searchParams;
  params.set('kimi_desktop', '1');
  params.set('platform', options.platform);
  params.set('kimi_origin', options.origin);
  params.set('kimi_vibrancy', '0');
  if (options.nativeTitleBar === true) params.set('kimi_native_titlebar', '1');
  if (options.onboarded === true) params.set('kimi_onboarded', '1');
  url.hash = options.token === undefined ? '' : `#token=${encodeURIComponent(options.token)}`;
  return url.toString();
}

export function normalizeRendererBase(raw: string | undefined): string | undefined {
  if (raw === undefined || raw.trim() === '') return undefined;
  try {
    const url = new URL(raw);
    if (
      url.protocol !== 'http:' &&
      url.protocol !== 'https:' &&
      `${url.protocol}//${url.host}` !== `${RENDERER_SCHEME}://${RENDERER_HOST}`
    ) {
      return undefined;
    }
    return url.toString();
  } catch {
    return undefined;
  }
}
