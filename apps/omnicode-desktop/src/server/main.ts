import { resolveOmnicodeHome } from '@hilbras/omnicode-core';
import { serverTokenPath, startServer, type RunningServer } from '@hilbras/omnicode-server';

import { readTokenFile } from '../main/serverToken';

interface ParentPortLike {
  postMessage(message: unknown): void;
  on(event: 'message', listener: (event: { data: unknown }) => void): void;
}

const parentPort = (process as NodeJS.Process & { parentPort?: ParentPortLike }).parentPort;

function envValue(name: string): string | undefined {
  const value = process.env[name];
  return value === undefined || value === '' ? undefined : value;
}

function post(message: unknown): void {
  parentPort?.postMessage(message);
}

async function main(): Promise<void> {
  process.env['OMNICODE_USER_GENERIC_SKILLS'] ??= 'false';
  const homeDir = resolveOmnicodeHome();
  const version = envValue('OMNICODE_DESKTOP_VERSION') ?? '0.0.0';
  const webAssetsDir = envValue('OMNICODE_DESKTOP_WEB_ASSETS_DIR');
  const dev = envValue('OMNICODE_DESKTOP_DEV') === '1';
  const running: RunningServer = await startServer({
    host: '127.0.0.1',
    port: 0,
    homeDir,
    hostIdentity: {
      productName: 'omnicode-desktop',
      version,
      platform: 'omnicode_code_desktop',
      userAgentSuffix: 'omnicode-desktop',
    },
    serverVersion: version,
    corsOrigins: ['app://renderer'],
    webAssetsDir,
    logLevel: dev ? 'info' : 'warn',
    telemetry: true,
  });
  const token = await readTokenFile(serverTokenPath(homeDir));
  let closing = false;
  const close = async (): Promise<void> => {
    if (closing) return;
    closing = true;
    try {
      await running.close();
    } finally {
      process.exit(0);
    }
  };
  parentPort?.on('message', (event) => {
    const data = event.data;
    if (data !== null && typeof data === 'object' && (data as { type?: unknown }).type === 'close') {
      void close();
    }
  });
  process.on('SIGTERM', () => void close());
  process.on('SIGINT', () => void close());
  process.on('disconnect', () => void close());
  post({
    type: 'ready',
    origin: `http://${running.host}:${running.port}`,
    homeDir,
    token,
  });
}

void main().catch((error: unknown) => {
  post({ type: 'error', message: error instanceof Error ? error.message : String(error) });
  process.exit(1);
});
