import { createReadStream } from 'node:fs';
import { stat } from 'node:fs/promises';

import { protocol } from 'electron';

import { RENDERER_CSP } from './csp';
import { mimeForRendererFile, resolveRendererAsset } from './rendererProtocol';
import { RENDERER_HOST, RENDERER_SCHEME } from './rendererUrl';

type ResponseBody = ConstructorParameters<typeof Response>[0];

export function registerRendererScheme(): void {
  protocol.registerSchemesAsPrivileged([
    {
      scheme: RENDERER_SCHEME,
      privileges: {
        standard: true,
        secure: true,
        supportFetchAPI: true,
        corsEnabled: true,
        codeCache: true,
      },
    },
  ]);
}

export function registerRendererProtocol(getDistRoot: () => string | null): void {
  protocol.handle(RENDERER_SCHEME, async (request) => {
    let host: string;
    try {
      host = new URL(request.url).host;
    } catch {
      return new Response('bad request', { status: 400 });
    }
    if (host !== RENDERER_HOST) return new Response('not found', { status: 404 });
    const root = getDistRoot();
    if (root === null) return new Response('not found', { status: 404 });
    const asset = resolveRendererAsset(root, request.url);
    if (asset.kind === 'forbidden') return new Response('forbidden', { status: 403 });
    if (asset.kind === 'not-found') return new Response('not found', { status: 404 });
    try {
      const info = await stat(asset.filePath);
      if (!info.isFile()) return new Response('not found', { status: 404 });
    } catch {
      return new Response('not found', { status: 404 });
    }
    const headers: Record<string, string> = {
      'content-type': mimeForRendererFile(asset.filePath),
      'Content-Security-Policy': RENDERER_CSP,
    };
    if (asset.filePath.endsWith('.html')) {
      headers['document-policy'] = 'include-js-call-stacks-in-crash-reports';
    }
    return new Response(createReadStream(asset.filePath) as unknown as ResponseBody, { headers });
  });
}
