// Lazy Shiki syntax highlighting (WEB-10/21): loaded only when a code block
// exists, with an allowlisted language set so the main bundle stays small.

const LANGS = [
  'ts',
  'tsx',
  'js',
  'jsx',
  'json',
  'rust',
  'python',
  'bash',
  'sh',
  'html',
  'css',
  'markdown',
  'yaml',
  'toml',
  'sql',
  'go',
  'diff',
  'text',
] as const;
const ALIASES: Record<string, string> = {
  typescript: 'ts',
  javascript: 'js',
  py: 'python',
  rs: 'rust',
  md: 'markdown',
  shell: 'bash',
  zsh: 'bash',
  yml: 'yaml',
  plaintext: 'text',
  txt: 'text',
};

type Highlighter = {
  codeToHtml(code: string, opts: { lang: string; theme: string }): string;
  getLoadedLanguages(): string[];
  loadLanguage(lang: string): Promise<void>;
};

let highlighterPromise: Promise<Highlighter | null> | undefined;
const loaded = new Set<string>();
const highlighted = new WeakSet<Element>();

async function getHighlighter(): Promise<Highlighter | null> {
  if (!highlighterPromise) {
    highlighterPromise = import('shiki')
      .then(async ({ createHighlighter }) => {
        const highlighter = (await createHighlighter({
          themes: ['github-dark', 'github-light'],
          langs: ['text'],
        })) as unknown as Highlighter;
        return highlighter;
      })
      .catch(() => null);
  }
  return highlighterPromise;
}

export function normalizeLang(raw: string): string {
  const lower = raw.trim().toLowerCase();
  const mapped = ALIASES[lower] ?? lower;
  return (LANGS as readonly string[]).includes(mapped) ? mapped : 'text';
}

/** Highlight code blocks inside a rendered markdown/tool container. */
export async function highlightCodeBlocks(root: ParentNode): Promise<void> {
  const blocks = root.querySelectorAll('pre > code');
  if (!blocks.length) return;
  const highlighter = await getHighlighter();
  if (!highlighter) return;
  const theme =
    document?.documentElement.dataset.theme === 'light' ? 'github-light' : 'github-dark';
  for (const block of Array.from(blocks)) {
    if (highlighted.has(block)) continue;
    highlighted.add(block);
    const match = /language-([\w+-]+)/.exec(block.className);
    const lang = normalizeLang(match?.[1] ?? 'text');
    if (lang === 'text') continue;
    try {
      if (!loaded.has(lang) && lang !== 'text') {
        try {
          await highlighter.loadLanguage(lang);
          loaded.add(lang);
        } catch {
          continue;
        }
      }
      const code = block.textContent ?? '';
      const html = highlighter.codeToHtml(code, { lang, theme });
      const parent = block.parentElement;
      if (!parent) continue;
      const wrapper = document.createElement('div');
      wrapper.innerHTML = html;
      const rendered = wrapper.firstElementChild;
      if (rendered) {
        rendered.classList.add('shiki-block');
        parent.replaceWith(rendered);
      }
    } catch {
      /* fall back to the plain escaped code block */
    }
  }
}

export async function highlightHtml(code: string, rawLang: string): Promise<string | null> {
  const highlighter = await getHighlighter();
  if (!highlighter) return null;
  const lang = normalizeLang(rawLang);
  if (lang === 'text') return null;
  try {
    if (!loaded.has(lang)) {
      await highlighter.loadLanguage(lang);
      loaded.add(lang);
    }
    const theme =
      document?.documentElement.dataset.theme === 'light' ? 'github-light' : 'github-dark';
    return highlighter.codeToHtml(code, { lang, theme });
  } catch {
    return null;
  }
}
