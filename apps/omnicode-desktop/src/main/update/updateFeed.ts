import type { UpdateChannelName } from './releaseChannel';

export interface UpdateFeed {
  readonly url: string;
  readonly channel: UpdateChannelName;
}

const DESKTOP_RELEASE_BASE = 'https://github.com/Hilbras/OmniCode/releases/download';

export const STABLE_DESKTOP_FEED_URL = `${DESKTOP_RELEASE_BASE}/desktop-latest/`;

export const CANARY_DESKTOP_FEED_URL = `${DESKTOP_RELEASE_BASE}/desktop-canary-latest/`;

export function defaultUpdateFeedUrl(channel: UpdateChannelName): string {
  return channel === 'canary' ? CANARY_DESKTOP_FEED_URL : STABLE_DESKTOP_FEED_URL;
}

export function normalizeUpdateFeedUrl(raw: string | undefined): string | undefined {
  if (raw === undefined || raw.trim() === '') return undefined;
  try {
    const url = new URL(raw.trim());
    if (url.protocol !== 'http:' && url.protocol !== 'https:') return undefined;
    if (url.username !== '' || url.password !== '') return undefined;
    url.search = '';
    url.hash = '';
    const href = url.toString();
    return href.endsWith('/') ? href : `${href}/`;
  } catch {
    return undefined;
  }
}

export function resolveUpdateFeed(
  raw: string | undefined,
  channel: UpdateChannelName,
): UpdateFeed | undefined {
  const url = normalizeUpdateFeedUrl(raw);
  return url === undefined ? undefined : { url, channel };
}
