export const CODE_HIGHLIGHT_THEME = {
  name: 'omnicode-design',
  type: 'dark' as const,
  colors: {
    'editor.background': 'var(--color-well)',
    'editor.foreground': 'var(--color-text)',
  },
  tokenColors: [
    {
      scope: ['comment', 'punctuation.definition.comment'],
      settings: { foreground: 'var(--markdown-syntax-comment-color)', fontStyle: 'italic' },
    },
    {
      scope: ['string', 'string.quoted', 'string.template', 'markup.inline.raw'],
      settings: { foreground: 'var(--markdown-syntax-string-color)' },
    },
    {
      scope: ['constant.numeric', 'constant.language', 'constant.character.escape'],
      settings: { foreground: 'var(--markdown-syntax-number-color)' },
    },
    {
      scope: ['keyword', 'storage', 'storage.type', 'storage.modifier'],
      settings: { foreground: 'var(--markdown-syntax-keyword-color)' },
    },
    {
      scope: ['entity.name.function', 'support.function', 'meta.function-call'],
      settings: { foreground: 'var(--markdown-syntax-function-color)' },
    },
    {
      scope: [
        'support.type.property-name',
        'support.type.property-name.json',
        'entity.name.tag',
        'meta.object-literal.key',
      ],
      settings: { foreground: 'var(--markdown-syntax-property-color)' },
    },
    {
      scope: ['entity.name.type', 'support.type', 'support.class', 'entity.name.class'],
      settings: { foreground: 'var(--markdown-syntax-function-color)' },
    },
    {
      scope: ['punctuation', 'meta.brace', 'meta.delimiter'],
      settings: { foreground: 'var(--color-text)' },
    },
    {
      scope: ['invalid', 'invalid.illegal'],
      settings: { foreground: 'var(--color-danger)' },
    },
  ],
};
