import { describe, expect, it } from 'vitest';

import { normalizeUpdateFeedUrl, resolveUpdateFeed } from '../src/main/update/updateFeed';

describe('normalizeUpdateFeedUrl', () => {
  it('keeps http(s) feed bases and normalizes a trailing slash', () => {
    expect(normalizeUpdateFeedUrl('https://updates.example.com/desktop')).toBe(
      'https://updates.example.com/desktop/',
    );
    expect(normalizeUpdateFeedUrl('http://127.0.0.1:8080/feed/')).toBe(
      'http://127.0.0.1:8080/feed/',
    );
  });

  it('drops query and fragment from the feed base', () => {
    expect(normalizeUpdateFeedUrl('https://example.com/feed?token=1#frag')).toBe(
      'https://example.com/feed/',
    );
  });

  it('rejects non-http feeds and embedded credentials', () => {
    expect(normalizeUpdateFeedUrl(undefined)).toBeUndefined();
    expect(normalizeUpdateFeedUrl('')).toBeUndefined();
    expect(normalizeUpdateFeedUrl('file:///tmp/feed')).toBeUndefined();
    expect(normalizeUpdateFeedUrl('ftp://example.com/feed')).toBeUndefined();
    expect(normalizeUpdateFeedUrl('https://user:pass@example.com/feed')).toBeUndefined();
    expect(normalizeUpdateFeedUrl('not a url')).toBeUndefined();
  });

  it('binds the normalized feed to the channel', () => {
    expect(resolveUpdateFeed('https://example.com/feed', 'canary')).toEqual({
      url: 'https://example.com/feed/',
      channel: 'canary',
    });
  });
});
