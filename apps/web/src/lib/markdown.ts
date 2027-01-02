// Escaped/sanitized markdown rendering (WEB-10/22). Model output is never
// trusted markup: marked renders to HTML, then a strict DOM allowlist strips
// dangerous elements/attributes and unsafe URL schemes before rendering.

import { marked } from 'marked';

const ALLOWED_TAGS = new Set([
  'a',
  'b',
  'blockquote',
  'br',
  'code',
  'del',
  'details',
  'div',
  'em',
  'h1',
  'h2',
  'h3',
  'h4',
  'h5',
  'h6',
  'hr',
  'img',
  'input',
  'li',
  'ol',
  'p',
  'pre',
  's',
  'span',
  'strong',
  'sub',
  'summary',
  'sup',
  'table',
  'tbody',
  'td',
  'th',
  'thead',
  'tr',
  'u',
  'ul',
]);
const DROP_SUBTREE = new Set([
  'script',
  'style',
  'iframe',
  'object',
  'embed',
  'form',
  'textarea',
  'button',
  'svg',
  'math',
  'link',
  'meta',
  'base',
  'noscript',
  'template',
]);
const SAFE_LINK = /^(https?:|mailto:|#|\/(?!\/))/i;
const SAFE_IMAGE = /^(https?:|data:image\/|blob:)/i;

function unwrap(element: Element): void {
  const parent = element.parentNode;
  if (!parent) return;
  while (element.firstChild) parent.insertBefore(element.firstChild, element);
  element.remove();
}

function cleanAttributes(element: Element, tag: string): void {
  for (const attr of Array.from(element.attributes)) {
    const name = attr.name.toLowerCase();
    const keep =
      name === 'title' ||
      name === 'class' ||
      (tag === 'a' && (name === 'href' || name === 'target' || name === 'rel')) ||
      (tag === 'img' && (name === 'src' || name === 'alt')) ||
      (tag === 'input' && (name === 'type' || name === 'checked' || name === 'disabled')) ||
      (tag === 'ol' && name === 'start');
    if (!keep) {
      element.removeAttribute(attr.name);
      continue;
    }
    if (name === 'href' && !SAFE_LINK.test(attr.value.trim())) element.removeAttribute('href');
    if (name === 'src' && !SAFE_IMAGE.test(attr.value.trim())) element.removeAttribute('src');
    if (
      name === 'class' &&
      !/^(language-[\w+-]+|thinking|thinking-body|shiki-block|shiki[\w-]*)$/.test(attr.value.trim())
    ) {
      element.removeAttribute('class');
    }
  }
  if (tag === 'a') {
    if (element.hasAttribute('href')) {
      element.setAttribute('target', '_blank');
      element.setAttribute('rel', 'noopener noreferrer');
    } else {
      element.removeAttribute('target');
      element.removeAttribute('rel');
    }
  }
  if (tag === 'input') {
    element.setAttribute('disabled', '');
  }
}

function walk(parent: Node): void {
  for (const node of Array.from(parent.childNodes)) {
    if (node.nodeType === Node.TEXT_NODE) continue;
    if (node.nodeType !== Node.ELEMENT_NODE) {
      node.remove?.();
      continue;
    }
    const element = node as Element;
    const tag = element.tagName.toLowerCase();
    if (DROP_SUBTREE.has(tag)) {
      element.remove();
      continue;
    }
    if (!ALLOWED_TAGS.has(tag)) {
      unwrap(element);
      continue;
    }
    cleanAttributes(element, tag);
    walk(element);
  }
}

/** Fallback used when no DOM is available (never used for browser rendering). */
function stripAllTags(html: string): string {
  return html.replace(/<[^>]*>/g, '').replace(/[&<>"']/g, (ch) => {
    const map: Record<string, string> = {
      '&': '&amp;',
      '<': '&lt;',
      '>': '&gt;',
      '"': '&quot;',
      "'": '&#39;',
    };
    return map[ch] ?? ch;
  });
}

/** Render markdown to sanitized HTML. */
export function renderMarkdown(source: string): string {
  const raw = marked.parse(source ?? '', { async: false, gfm: true, breaks: true });
  const html = typeof raw === 'string' ? raw : '';
  if (typeof document === 'undefined') return stripAllTags(html);
  const template = document.createElement('template');
  template.innerHTML = html;
  walk(template.content);
  return template.innerHTML;
}

/** Strip markdown to plain text (for copy/transcript search). */
export function markdownToText(source: string): string {
  const html = renderMarkdown(source);
  if (typeof document === 'undefined') return source;
  const template = document.createElement('template');
  template.innerHTML = html;
  return template.content.textContent ?? '';
}
