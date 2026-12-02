import { Marked, type Tokens } from 'marked';
import DOMPurify from 'dompurify';
import { rewritePrepLink } from './links';

const marked = new Marked({
  gfm: true,
  breaks: true,
  async: false,
  renderer: {
    // Fenced code gets a wrapper so the UI can add a copy button.
    code({ text, lang }: Tokens.Code): string {
      const language = (lang ?? '').match(/^[\w+-]+/)?.[0] ?? '';
      const cls = language ? ` class="language-${language}"` : '';
      return `<div class="code-block"><pre><code${cls}>${escapeHtml(text)}</code></pre></div>\n`;
    },
    // No remote images: show the alt text and the address as plain text.
    image({ text, href }: Tokens.Image): string {
      return `<span class="img-placeholder">[image: ${escapeHtml(text || 'untitled')}${href ? `, ${escapeHtml(href)}` : ''}]</span>`;
    },
  },
});

export function escapeHtml(s: string): string {
  return s
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

let hooked = false;
function installHooks() {
  if (hooked) return;
  hooked = true;
  DOMPurify.addHook('uponSanitizeAttribute', (_node, data) => {
    // Keep prep:// hrefs alive through sanitizing so we can rewrite them below.
    if (data.attrName === 'href' && data.attrValue.startsWith('prep://')) {
      const local = rewritePrepLink(data.attrValue);
      if (local) {
        data.attrValue = local;
      } else {
        data.keepAttr = false;
      }
    }
  });
  DOMPurify.addHook('afterSanitizeAttributes', (node) => {
    if (node.tagName === 'A') {
      const href = node.getAttribute('href') ?? '';
      if (href.startsWith('#')) {
        node.removeAttribute('target');
        node.classList.add('internal-link');
      } else if (href) {
        // External links are shown, never fetched by the app. Opening one is the browser's job.
        node.setAttribute('target', '_blank');
        node.setAttribute('rel', 'noopener noreferrer');
        node.classList.add('external-link');
      }
    }
  });
}

/** Render model or library markdown to sanitized HTML. */
export function renderMarkdown(src: string): string {
  installHooks();
  const html = marked.parse(src ?? '') as string;
  return DOMPurify.sanitize(html, {
    ALLOWED_URI_REGEXP: /^(?:https?:|mailto:|#)/i,
    FORBID_TAGS: ['style', 'img', 'iframe', 'form', 'input', 'video', 'audio', 'source', 'object', 'embed', 'svg', 'math'],
    FORBID_ATTR: ['style', 'srcset'],
  });
}
