import { extname, join, resolve, sep } from 'node:path';

const MIME: Record<string, string> = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.gif': 'image/gif',
  '.webp': 'image/webp',
  '.ico': 'image/x-icon',
  '.woff': 'font/woff',
  '.woff2': 'font/woff2',
  '.ttf': 'font/ttf',
  '.riv': 'application/octet-stream',
  '.wasm': 'application/wasm',
  '.map': 'application/json; charset=utf-8',
};

export function mimeForRendererFile(filePath: string): string {
  return MIME[extname(filePath).toLowerCase()] ?? 'application/octet-stream';
}

export type RendererAssetResolution =
  | { readonly kind: 'file'; readonly filePath: string }
  | { readonly kind: 'forbidden' }
  | { readonly kind: 'not-found' };

function hasTraversal(pathname: string): boolean {
  return pathname.split('/').some((segment) => segment === '..');
}

export function resolveRendererAsset(root: string, requestUrl: string): RendererAssetResolution {
  let url: URL;
  try {
    url = new URL(requestUrl);
  } catch {
    return { kind: 'not-found' };
  }
  if (hasTraversal(url.pathname)) return { kind: 'forbidden' };

  let pathname: string;
  try {
    pathname = decodeURIComponent(url.pathname);
  } catch {
    return { kind: 'not-found' };
  }
  if (hasTraversal(pathname)) return { kind: 'forbidden' };

  const absoluteRoot = resolve(root);
  const relativePath = pathname === '/' || pathname === '' ? '/index.html' : pathname;
  const candidate = resolve(join(absoluteRoot, relativePath));
  if (candidate !== absoluteRoot && !candidate.startsWith(absoluteRoot + sep)) {
    return { kind: 'forbidden' };
  }
  if (extname(pathname) !== '') {
    return { kind: 'file', filePath: candidate };
  }
  return { kind: 'file', filePath: join(absoluteRoot, 'index.html') };
}
