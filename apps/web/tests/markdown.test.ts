// Markdown sanitization and diff helpers (WEB-10/22).

import { describe, expect, it } from 'vitest';
import { computeDiff, parsePatch } from '../src/lib/diff';
import { markdownToText, renderMarkdown } from '../src/lib/markdown';

describe('markdown sanitization', () => {
  it('renders markdown safely and opens external links with noopener', () => {
    const html = renderMarkdown('# Title\n\n**bold** and `code`\n\n[site](https://example.com)');
    expect(html).toContain('<strong>bold</strong>');
    expect(html).toContain('<code>code</code>');
    expect(html).toContain('target="_blank"');
    expect(html).toContain('rel="noopener noreferrer"');
  });

  it('strips scripts, event handlers, iframes and javascript: URLs', () => {
    const html = renderMarkdown(
      '<script>alert(1)</script>\n<img src="x" onerror="alert(2)">\n<iframe src="https://evil"></iframe>\n<a href="javascript:alert(3)">bad</a>',
    );
    expect(html).not.toContain('<script');
    expect(html).not.toContain('onerror');
    expect(html).not.toContain('<iframe');
    expect(html).not.toContain('href="javascript:');
  });

  it('derives plain text for copy actions', () => {
    expect(markdownToText('Hello **world** [link](https://example.com)')).toContain('Hello world');
  });
});

describe('diff helpers', () => {
  it('computes added/deleted/context lines', () => {
    const lines = computeDiff('a\nb\nc', 'a\nB\nc\nd');
    expect(lines.some((line) => line.kind === 'del' && line.text === 'b')).toBe(true);
    expect(lines.some((line) => line.kind === 'add' && line.text === 'B')).toBe(true);
    expect(lines.some((line) => line.kind === 'add' && line.text === 'd')).toBe(true);
    expect(lines.filter((line) => line.kind === 'ctx').map((line) => line.text)).toEqual([
      'a',
      'c',
    ]);
  });

  it('parses unified patches and caps very large diffs', () => {
    const parsed = parsePatch('@@ -1 +1 @@\n-old\n+new\n same');
    expect(parsed.map((line) => line.kind)).toEqual(['hunk', 'del', 'add', 'ctx']);
    const huge = parsePatch('+a\n'.repeat(50), 10);
    expect(huge.at(-1)?.kind).toBe('hunk');
    expect(huge).toHaveLength(11);
  });
});
