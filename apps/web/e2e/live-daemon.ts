// Real daemon + mock SSE provider harness for the full-stack Playwright spec
// (spec 0056 R13–R15). Requires a built `omnicode` binary and `apps/web/dist`.

import { type ChildProcess, spawn } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import {
  createServer as createHttpServer,
  type IncomingMessage,
  type Server,
  type ServerResponse,
} from 'node:http';
import { createServer as createNetServer } from 'node:net';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export interface LiveDaemon {
  url: string;
  bootstrapUrl: string;
  token: string;
  home: string;
  work: string;
  providerRequests: Record<string, unknown>[];
  createSession(title: string): Promise<string>;
  close(): Promise<void>;
}

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../../..');

function binaryPath(): string {
  if (process.env.OMNICODE_BIN) {
    if (!existsSync(process.env.OMNICODE_BIN)) {
      throw new Error(`OMNICODE_BIN does not exist: ${process.env.OMNICODE_BIN}`);
    }
    return process.env.OMNICODE_BIN;
  }
  const target = process.env.CARGO_TARGET_DIR
    ? resolve(REPO_ROOT, process.env.CARGO_TARGET_DIR)
    : join(REPO_ROOT, 'target');
  const candidate = join(target, 'debug', 'omnicode');
  if (!existsSync(candidate)) {
    throw new Error(
      `live e2e needs a built omnicode binary at ${candidate}; run \`cargo build -p omnicode\` or set OMNICODE_BIN`,
    );
  }
  return candidate;
}

export function sse(chunks: unknown[]): string {
  return `${chunks.map((chunk) => `data: ${JSON.stringify(chunk)}\n\n`).join('')}data: [DONE]\n\n`;
}

export function textStep(text: string): string {
  return sse([
    { choices: [{ delta: { content: text } }] },
    {
      choices: [{ delta: {}, finish_reason: 'stop' }],
      usage: { prompt_tokens: 5, completion_tokens: 2 },
    },
  ]);
}

export function toolCallStep(id: string, name: string, args: unknown): string {
  return sse([
    {
      choices: [
        {
          delta: {
            tool_calls: [{ index: 0, id, function: { name, arguments: JSON.stringify(args) } }],
          },
        },
      ],
    },
    {
      choices: [{ delta: {}, finish_reason: 'tool_calls' }],
      usage: { prompt_tokens: 5, completion_tokens: 2 },
    },
  ]);
}

async function startMockProvider(responses: string[]): Promise<{
  url: string;
  requests: Record<string, unknown>[];
  close(): Promise<void>;
}> {
  const queue = [...responses];
  const requests: Record<string, unknown>[] = [];
  const server: Server = createHttpServer((req: IncomingMessage, res: ServerResponse) => {
    const chunks: Buffer[] = [];
    req.on('data', (chunk: Buffer) => chunks.push(Buffer.from(chunk)));
    req.on('end', () => {
      const raw = Buffer.concat(chunks).toString('utf8');
      try {
        requests.push(JSON.parse(raw) as Record<string, unknown>);
      } catch {
        requests.push({ raw });
      }
      const body = queue.shift() ?? textStep('LIVE_EMPTY_QUEUE');
      res.writeHead(200, {
        'content-type': 'text/event-stream',
        'content-length': Buffer.byteLength(body),
        connection: 'close',
      });
      res.end(body);
    });
  });
  await new Promise<void>((resolveListen, reject) => {
    server.once('error', reject);
    server.listen(0, '127.0.0.1', () => resolveListen());
  });
  const address = server.address();
  if (!address || typeof address !== 'object') {
    throw new Error('mock provider failed to bind a TCP port');
  }
  return {
    url: `http://127.0.0.1:${address.port}`,
    requests,
    close: () =>
      new Promise<void>((resolveClose) => {
        server.closeAllConnections();
        server.close(() => resolveClose());
      }),
  };
}

function freePort(): Promise<number> {
  return new Promise((resolvePort, reject) => {
    const server = createNetServer();
    server.once('error', reject);
    server.listen(0, '127.0.0.1', () => {
      const address = server.address();
      const port = typeof address === 'object' && address ? address.port : 0;
      server.close(() => resolvePort(port));
    });
  });
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolveSleep) => setTimeout(resolveSleep, ms));
}

export interface LiveDaemonOptions {
  responses: string[];
  mode?: 'manual' | 'auto' | 'yolo';
}

export async function startLiveDaemon(options: LiveDaemonOptions): Promise<LiveDaemon> {
  const binary = binaryPath();
  const dist = join(REPO_ROOT, 'apps/web/dist');
  if (!existsSync(join(dist, 'index.html'))) {
    throw new Error(`live e2e needs built web assets at ${dist}; run \`npm run web:build\``);
  }
  const dir = mkdtempSync(join(tmpdir(), 'omnicode-live-'));
  const home = join(dir, 'home');
  const work = join(dir, 'work');
  mkdirSync(home, { recursive: true });
  mkdirSync(work, { recursive: true });
  const provider = await startMockProvider(options.responses);
  const port = await freePort();
  const config = `
[model]
provider = "local"
model = "local/test-model"
effort = "medium"

[permissions]
mode = "${options.mode ?? 'yolo'}"

[providers.local]
base_url = "${provider.url}/v1"
auth = "none"
wire = "openai-chat"
models = ["test-model"]
allow_private_network = true
`;
  writeFileSync(join(home, 'config.toml'), config);
  const env: NodeJS.ProcessEnv = { ...process.env };
  delete env.OMNICODE_HOME;
  delete env.OMNICODE_MANAGED_CONFIG;
  delete env.OMNICODE_MODEL_OUTPUT_FORMAT;
  env.OMNICODE_WEB_DIR = dist;
  env.OMNICODE_NO_BROWSER = '1';
  const child: ChildProcess = spawn(
    binary,
    [
      '--home',
      home,
      '--cwd',
      work,
      'web',
      '--no-open',
      '--host',
      '127.0.0.1',
      '--port',
      String(port),
    ],
    { env, stdio: ['ignore', 'pipe', 'pipe'] },
  );
  let logs = '';
  child.stdout?.on('data', (chunk: Buffer) => {
    logs += chunk.toString();
  });
  child.stderr?.on('data', (chunk: Buffer) => {
    logs += chunk.toString();
  });
  let exited = false;
  let exitCode: number | null = null;
  const exitPromise = new Promise<void>((resolveExit) => {
    child.on('exit', (code) => {
      exited = true;
      exitCode = code;
      resolveExit();
    });
  });
  const url = `http://127.0.0.1:${port}`;
  const tokenPath = join(home, 'daemon.token');
  const deadline = Date.now() + 20_000;
  let token = '';
  let ready = false;
  while (Date.now() < deadline && !exited) {
    try {
      if (existsSync(tokenPath)) {
        const value = readFileSync(tokenPath, 'utf8').trim();
        if (value) token = value;
      }
      const response = await fetch(`${url}/healthz`);
      if (response.ok && token) {
        ready = true;
        break;
      }
    } catch {
      // not up yet
    }
    await sleep(50);
  }
  if (!ready) {
    child.kill('SIGKILL');
    await provider.close();
    rmSync(dir, { recursive: true, force: true });
    throw new Error(
      `live daemon did not become ready (exited=${exited} code=${exitCode}):\n${logs}`,
    );
  }
  const bootstrapUrl = `${url}/#token=${encodeURIComponent(token)}`;
  const close = async () => {
    if (!exited) {
      child.kill('SIGTERM');
      const timeout = sleep(3000).then(() => 'timeout' as const);
      const result = await Promise.race([exitPromise.then(() => 'exited' as const), timeout]);
      if (result === 'timeout') {
        child.kill('SIGKILL');
        await exitPromise;
      }
    }
    await provider.close();
    rmSync(dir, { recursive: true, force: true });
  };
  const createSession = async (title: string): Promise<string> => {
    const response = await fetch(`${url}/api/v1/sessions`, {
      method: 'POST',
      headers: {
        authorization: `Bearer ${token}`,
        'content-type': 'application/json',
      },
      body: JSON.stringify({ title, work_dir: work }),
    });
    const envelope = (await response.json()) as {
      ok?: boolean;
      data?: { session?: { id?: string } };
      error?: { message?: string };
    };
    const id = envelope.data?.session?.id;
    if (!response.ok || !envelope.ok || !id) {
      throw new Error(`create session failed: ${response.status} ${JSON.stringify(envelope)}`);
    }
    return id;
  };
  return {
    url,
    bootstrapUrl,
    token,
    home,
    work,
    providerRequests: provider.requests,
    createSession,
    close,
  };
}
