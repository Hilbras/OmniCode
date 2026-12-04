import { describe, expect, it } from 'vitest';
import { codeToTokens } from 'shiki';

import { CODE_HIGHLIGHT_THEME } from '../src/vendor/app-core/src/lib/codeHighlightTheme';

describe('CODE_HIGHLIGHT_THEME', () => {
  it('paints code with the shared design tokens instead of a bundled theme', async () => {
    const result = await codeToTokens('{"name": "x", "count": 1}', {
      lang: 'json',
      theme: CODE_HIGHLIGHT_THEME,
    });
    const tokens = result.tokens[0] ?? [];
    const colorOf = (content: string) => tokens.find((token) => token.content === content)?.color;

    expect(colorOf('{')).toBe('var(--color-text)');
    expect(colorOf('name')).toBe('var(--markdown-syntax-property-color)');
    expect(colorOf('x')).toBe('var(--markdown-syntax-string-color)');
    expect(colorOf('1')).toBe('var(--markdown-syntax-number-color)');
  });
});
