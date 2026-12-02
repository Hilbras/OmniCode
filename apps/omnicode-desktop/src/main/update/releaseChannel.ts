export type ReleaseChannel = 'stable' | 'canary' | 'preview';

export type UpdateChannelName = 'latest' | 'canary';

export function isCanaryVersion(version: string): boolean {
  return version.includes('-canary.');
}

export function isPreviewVersion(version: string): boolean {
  return version.includes('-preview.');
}

export function releaseChannel(version: string): ReleaseChannel {
  if (isPreviewVersion(version)) return 'preview';
  if (isCanaryVersion(version)) return 'canary';
  return 'stable';
}

export function updateChannelFromVersion(version: string): UpdateChannelName | null {
  const channel = releaseChannel(version);
  if (channel === 'preview') return null;
  return channel === 'canary' ? 'canary' : 'latest';
}
