import { describe, expect, it } from 'vitest';

import {
  DEFAULT_RENDERER_BASE,
  buildRendererUrl,
  normalizeRendererBase,
} from '../src/main/rendererUrl';

describe('buildRendererUrl', () => {
  it('carries the daemon origin, platform, and token for the renderer', () => {
    const url = new URL(
      buildRendererUrl({
        origin: 'http://127.0.0.1:43123',
        token: 'tok+en/with=chars',
        platform: 'linux',
      }),
    );

    expect(url.protocol).toBe('app:');
    expect(url.pathname).toBe('/index.html');
    expect(url.searchParams.get('kimi_desktop')).toBe('1');
    expect(url.searchParams.get('platform')).toBe('linux');
    expect(url.searchParams.get('kimi_origin')).toBe('http://127.0.0.1:43123');
    expect(url.searchParams.get('kimi_vibrancy')).toBe('0');
    expect(url.hash).toBe('#token=tok%2Ben%2Fwith%3Dchars');
    expect(buildRendererUrl({ origin: 'http://127.0.0.1:1', platform: 'linux' })).toContain(
      DEFAULT_RENDERER_BASE,
    );
  });

  it('adds optional flags only when requested', () => {
    const url = new URL(
      buildRendererUrl({
        origin: 'http://127.0.0.1:9',
        platform: 'darwin',
        onboarded: true,
        nativeTitleBar: true,
      }),
    );

    expect(url.searchParams.get('kimi_onboarded')).toBe('1');
    expect(url.searchParams.get('kimi_native_titlebar')).toBe('1');
    expect(url.hash).toBe('');
  });

  it('loads a dev renderer from its http base', () => {
    const url = new URL(
      buildRendererUrl({
        origin: 'http://127.0.0.1:9',
        token: 'abc',
        platform: 'win32',
        base: 'http://127.0.0.1:5174/',
      }),
    );

    expect(url.origin).toBe('http://127.0.0.1:5174');
    expect(url.hash).toBe('#token=abc');
  });
});

describe('normalizeRendererBase', () => {
  it('accepts http dev origins and the app renderer origin', () => {
    expect(normalizeRendererBase('http://127.0.0.1:5174')).toBe('http://127.0.0.1:5174/');
    expect(normalizeRendererBase('app://renderer/index.html')).toBe(
      'app://renderer/index.html',
    );
  });

  it('rejects other schemes and empty input', () => {
    expect(normalizeRendererBase('file:///tmp/index.html')).toBeUndefined();
    expect(normalizeRendererBase('javascript:alert(1)')).toBeUndefined();
    expect(normalizeRendererBase('')).toBeUndefined();
  });
});
