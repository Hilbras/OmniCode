export type KapPermissionMode = 'manual' | 'auto' | 'yolo';

export function isKapClient(headers: Record<string, unknown>): boolean {
  return typeof headers['x-kimi-client-id'] === 'string';
}

const KAP_TO_OMNICODE_PERMISSION: Readonly<Record<KapPermissionMode, KapPermissionMode>> = {
  manual: 'manual',
  yolo: 'auto',
  auto: 'yolo',
};

export function kapPermissionToOmnicode(mode: KapPermissionMode): KapPermissionMode {
  return KAP_TO_OMNICODE_PERMISSION[mode];
}

const OMNICODE_TO_KAP_PERMISSION: Readonly<Record<KapPermissionMode, KapPermissionMode>> = {
  manual: 'manual',
  auto: 'yolo',
  yolo: 'auto',
};

export function omnicodePermissionToKap(mode: KapPermissionMode): KapPermissionMode {
  return OMNICODE_TO_KAP_PERMISSION[mode];
}
