export const WS_BEARER_PROTOCOL_PREFIX = 'omnicode.bearer.';

export const WS_LEGACY_KAP_BEARER_PROTOCOL_PREFIX = 'kimi-code.bearer.';

const PREFIXES = [WS_BEARER_PROTOCOL_PREFIX, WS_LEGACY_KAP_BEARER_PROTOCOL_PREFIX] as const;

export function extractWsBearerToken(protocolHeader: string | undefined): string | null {
  if (protocolHeader === undefined) {
    return null;
  }
  for (const entry of protocolHeader.split(',')) {
    const protocol = entry.trim();
    for (const prefix of PREFIXES) {
      if (protocol.startsWith(prefix)) {
        const token = protocol.slice(prefix.length);
        return token.length === 0 ? null : token;
      }
    }
  }
  return null;
}

export function selectLegacyKapProtocol(protocols: Iterable<string>): string | false {
  for (const protocol of protocols) {
    if (protocol.startsWith(WS_LEGACY_KAP_BEARER_PROTOCOL_PREFIX)) {
      return protocol;
    }
  }
  return false;
}

export function isLegacyKapProtocolHeader(protocolHeader: string | undefined): boolean {
  if (protocolHeader === undefined) return false;
  return protocolHeader
    .split(',')
    .some((entry) => entry.trim().startsWith(WS_LEGACY_KAP_BEARER_PROTOCOL_PREFIX));
}

export function selectWsBearerProtocol(protocols: Iterable<string>): string | false {
  for (const protocol of protocols) {
    for (const prefix of PREFIXES) {
      if (protocol.startsWith(prefix)) {
        return protocol;
      }
    }
  }
  return false;
}
