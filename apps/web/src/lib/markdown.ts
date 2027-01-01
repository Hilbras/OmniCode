// Minimal, dependency-free markdown for transcripts: fenced code blocks,
// inline code, bold, italics and links. Rendered as escaped HTML (the text is
// model output, never trusted markup).

function escapeHtml(text: string): string {
  return text
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');
}

function inline(text: string): string {
  return escapeHtml(text)
    .replace(/`([^`]+)`/g, '<code>$1</code>')
    .replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>')
    .replace(/(^|[^*])\*([^*]+)\*/g, '$1<em>$2</em>')
    .replace(
      /\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g,
      '<a href="$2" rel="noopener noreferrer">$1</a>',
    );
}

/** Render markdown to HTML. Block code is highlighted only by CSS class. */
export function renderMarkdown(source: string): string {
  const out: string[] = [];
  const lines = source.split('\n');
  let code: string[] | null = null;
  let paragraph: string[] = [];
  const flush = () => {
    if (paragraph.length) {
      out.push(`<p>${paragraph.map(inline).join('<br>')}</p>`);
      paragraph = [];
    }
  };
  for (const line of lines) {
    const fence = line.match(/^```(\w*)\s*$/);
    if (code) {
      if (fence) {
        out.push(`<pre class="code"><code>${escapeHtml(code.join('\n'))}</code></pre>`);
        code = null;
      } else {
        code.push(line);
      }
      continue;
    }
    if (fence) {
      flush();
      code = [];
      continue;
    }
    if (/^\s*$/.test(line)) {
      flush();
      continue;
    }
    paragraph.push(line);
  }
  if (code) out.push(`<pre class="code"><code>${escapeHtml(code.join('\n'))}</code></pre>`);
  flush();
  return out.join('\n');
}
