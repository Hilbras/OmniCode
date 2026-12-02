import { join } from 'node:path';

import { describe, expect, it } from 'vitest';

import { mimeForRendererFile, resolveRendererAsset } from '../src/main/rendererProtocol';

const ROOT = '/srv/omnicode/desktop-dist';

describe('resolveRendererAsset', () => {
  it('serves index.html for the root and for extensionless routes', () => {
    expect(resolveRendererAsset(ROOT, 'app://renderer/')).toEqual({
      kind: 'file',
      filePath: join(ROOT, 'index.html'),
    });
    expect(resolveRendererAsset(ROOT, 'app://renderer/index.html')).toEqual({
      kind: 'file',
      filePath: join(ROOT, 'index.html'),
    });
    expect(resolveRendererAsset(ROOT, 'app://renderer/session/abc')).toEqual({
      kind: 'file',
      filePath: join(ROOT, 'index.html'),
    });
  });

  it('keeps named assets and their query strings', () => {
    expect(
      resolveRendererAsset(ROOT, 'app://renderer/assets/index-abc.js?cache=1'),
    ).toEqual({ kind: 'file', filePath: join(ROOT, 'assets/index-abc.js') });
  });

  it('never escapes the root for raw or encoded dot segments', () => {
    for (const requestUrl of [
      'app://renderer/../secret.js',
      'app://renderer/%2e%2e/secret.js',
      'app://renderer/assets/%2e%2e/%2e%2e/x.css',
    ]) {
      const resolved = resolveRendererAsset(ROOT, requestUrl);
      expect(resolved.kind).toBe('file');
      if (resolved.kind === 'file') expect(resolved.filePath.startsWith(`${ROOT}/`)).toBe(true);
    }
    expect(resolveRendererAsset(ROOT, 'app://renderer/%2e%2e%2Fsecret.js')).toEqual({
      kind: 'forbidden',
    });
    expect(
      resolveRendererAsset(ROOT, 'app://renderer/assets/%2e%2e%2F..%2Fx.css'),
    ).toEqual({ kind: 'forbidden' });
  });

  it('treats malformed urls as not found', () => {
    expect(resolveRendererAsset(ROOT, 'not a url')).toEqual({ kind: 'not-found' });
    expect(resolveRendererAsset(ROOT, 'app://renderer/%E0%A4%A')).toEqual({ kind: 'not-found' });
  });
});

describe('mimeForRendererFile', () => {
  it('maps the renderer asset extensions', () => {
    expect(mimeForRendererFile('index.html')).toBe('text/html; charset=utf-8');
    expect(mimeForRendererFile('a.WOFF2')).toBe('font/woff2');
    expect(mimeForRendererFile('rive.wasm')).toBe('application/wasm');
    expect(mimeForRendererFile('unknown.bin')).toBe('application/octet-stream');
  });
});
