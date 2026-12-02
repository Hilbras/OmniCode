import { nativeImage, type NativeImage } from 'electron';

import { appIconPath } from './appPaths';

let cached: NativeImage | null = null;

export function appIcon(): NativeImage {
  return (cached ??= nativeImage.createFromPath(appIconPath()));
}
