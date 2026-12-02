import { getCredential } from '@vendor/app-core/lib';

import { readKimiApiConfig } from './config';

export interface ConnectorEntry {
  id: string;
  kind: 'mcp' | 'plugin' | 'service';
  name: string;
  description?: string;
  scope: 'user' | 'workspace';
  status:
    | 'active'
    | 'inactive'
    | 'needs-auth'
    | 'needs-trust'
    | 'not-configured'
    | 'unavailable'
    | 'expired'
    | 'error';
  capabilities: readonly string[];
  actions: readonly string[];
}

export interface TelegramBot {
  id: string;
  username: string;
  name: string;
}

export interface TelegramStatus {
  state: 'not-configured' | 'awaiting-chat' | 'ready';
  config_path: string;
  has_token: boolean;
  allowed_chat_ids: readonly number[];
  running: boolean;
  pid?: number;
  bot?: TelegramBot;
  error?: string;
  last_error?: string;
  mode?: 'polling' | 'webhook';
  webhook_url?: string;
}

export interface TelegramPairing {
  code: string;
  expires_at: number;
  deep_link?: string;
}

interface Envelope<T> {
  code: number;
  msg: string;
  data: T | null;
}

export class ConnectorApiError extends Error {
  constructor(
    readonly code: number,
    message: string,
  ) {
    super(message);
    this.name = 'ConnectorApiError';
  }
}

async function request<T>(
  path: string,
  init?: { method?: 'GET' | 'POST' | 'PUT'; body?: unknown },
): Promise<T> {
  const origin = readKimiApiConfig().serverHttpUrl;
  const token = getCredential();
  const headers: Record<string, string> = {};
  if (init?.body !== undefined) headers['content-type'] = 'application/json';
  if (token !== undefined && token !== '') headers['Authorization'] = `Bearer ${token}`;
  const response = await fetch(`${origin}/api/v1${path}`, {
    method: init?.method ?? 'GET',
    headers,
    body: init?.body === undefined ? undefined : JSON.stringify(init.body),
  });
  let envelope: Envelope<T> | undefined;
  try {
    envelope = (await response.json()) as Envelope<T>;
  } catch {
    envelope = undefined;
  }
  if (envelope === undefined || typeof envelope.code !== 'number') {
    throw new ConnectorApiError(0, `HTTP ${response.status}`);
  }
  if (envelope.code !== 0 || envelope.data === null) {
    throw new ConnectorApiError(envelope.code, envelope.msg);
  }
  return envelope.data;
}

export async function listConnectors(): Promise<ConnectorEntry[]> {
  const data = await request<{ connectors: ConnectorEntry[] }>('/connectors');
  return data.connectors;
}

export async function getTelegramStatus(): Promise<TelegramStatus> {
  const data = await request<{ telegram: TelegramStatus }>('/connectors/telegram');
  return data.telegram;
}

export async function saveTelegramSettings(patch: {
  botToken?: string;
  allowedChatIds?: readonly number[];
}): Promise<TelegramStatus> {
  const data = await request<{ telegram: TelegramStatus }>('/connectors/telegram', {
    method: 'PUT',
    body: patch,
  });
  return data.telegram;
}

export async function verifyTelegram(): Promise<TelegramStatus> {
  const data = await request<{ telegram: TelegramStatus }>('/connectors/telegram/verify', {
    method: 'POST',
    body: {},
  });
  return data.telegram;
}

export async function startTelegramBot(): Promise<TelegramStatus> {
  const data = await request<{ telegram: TelegramStatus }>('/connectors/telegram/start', {
    method: 'POST',
    body: {},
  });
  return data.telegram;
}

export async function stopTelegramBot(): Promise<TelegramStatus> {
  const data = await request<{ telegram: TelegramStatus }>('/connectors/telegram/stop', {
    method: 'POST',
    body: {},
  });
  return data.telegram;
}

export async function createTelegramPairing(): Promise<TelegramPairing> {
  const data = await request<{ pairing: TelegramPairing }>('/connectors/telegram/pairing', {
    method: 'POST',
    body: {},
  });
  return data.pairing;
}
