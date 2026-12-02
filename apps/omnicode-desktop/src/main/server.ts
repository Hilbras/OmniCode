import { join } from 'node:path';

import { utilityProcess, type UtilityProcess } from 'electron';

export interface DesktopServerOptions {
  readonly version: string;
  readonly dev: boolean;
  readonly webAssetsDir?: string | undefined;
}

export interface DesktopServerHandle {
  readonly origin: string;
  readonly homeDir: string;
  readonly token: string | undefined;
  close(): Promise<void>;
}

interface ServerReadyMessage {
  readonly type: 'ready';
  readonly origin: string;
  readonly homeDir: string;
  readonly token?: string | undefined;
}

interface ServerErrorMessage {
  readonly type: 'error';
  readonly message: string;
}

const STARTUP_TIMEOUT_MS = 30_000;
const SHUTDOWN_TIMEOUT_MS = 5_000;

function serverEnv(options: DesktopServerOptions): Record<string, string> {
  const env: Record<string, string> = {};
  for (const [key, value] of Object.entries(process.env)) {
    if (value !== undefined) env[key] = value;
  }
  env['OMNICODE_DESKTOP_VERSION'] = options.version;
  env['OMNICODE_DESKTOP_DEV'] = options.dev ? '1' : '0';
  env['OMNICODE_DESKTOP_WEB_ASSETS_DIR'] = options.webAssetsDir ?? '';
  return env;
}

export async function startDesktopServer(
  options: DesktopServerOptions,
): Promise<DesktopServerHandle> {
  const child: UtilityProcess = utilityProcess.fork(join(__dirname, 'server.cjs'), [], {
    env: serverEnv(options),
    serviceName: 'OmniCode Server',
    stdio: 'inherit',
  });
  let exited = false;
  const exitPromise = new Promise<number>((resolve) => {
    child.once('exit', (code) => {
      exited = true;
      resolve(code);
    });
  });
  const ready = await new Promise<ServerReadyMessage>((resolve, reject) => {
    const timer = setTimeout(() => {
      reject(new Error('desktop server startup timed out'));
    }, STARTUP_TIMEOUT_MS);
    const settle = (message: ServerReadyMessage): void => {
      clearTimeout(timer);
      resolve(message);
    };
    child.on('message', (message: unknown) => {
      if (message === null || typeof message !== 'object') return;
      const type = (message as { type?: unknown }).type;
      if (type === 'ready') {
        settle(message as ServerReadyMessage);
      } else if (type === 'error') {
        clearTimeout(timer);
        reject(new Error((message as ServerErrorMessage).message));
      }
    });
    void exitPromise.then((code) => {
      clearTimeout(timer);
      reject(new Error(`desktop server exited during startup (code ${code})`));
    });
  });

  let closing = false;
  return {
    origin: ready.origin,
    homeDir: ready.homeDir,
    token: ready.token,
    close: async () => {
      if (closing) return;
      closing = true;
      if (exited) return;
      child.postMessage({ type: 'close' });
      const code = await Promise.race([
        exitPromise,
        new Promise<null>((resolve) => {
          const timer = setTimeout(() => {
            resolve(null);
          }, SHUTDOWN_TIMEOUT_MS);
          (timer as { unref?: () => void }).unref?.();
        }),
      ]);
      if (code === null) child.kill();
    },
  };
}
