// prep:// links and hash routes.

/** `prep://library/<id>#<passage>` → `#/library/<id>?p=<passage>`. Returns null if not a prep link. */
export function rewritePrepLink(href: string): string | null {
  const m = /^prep:\/\/library\/([A-Za-z0-9_-]+)\/?(?:#(\d+))?$/.exec(href.trim());
  if (!m) return null;
  const [, id, p] = m;
  return p !== undefined ? `#/library/${id}?p=${p}` : `#/library/${id}`;
}

export function readerHref(articleId: string, passage?: number | null): string {
  const id = encodeURIComponent(articleId);
  return passage === null || passage === undefined ? `#/library/${id}` : `#/library/${id}?p=${passage}`;
}

export type Route =
  | { name: 'home' }
  | { name: 'chat'; id: string }
  | { name: 'library'; q: string }
  | { name: 'article'; id: string; passage: number | null }
  | { name: 'documents' }
  | { name: 'settings' }
  | { name: 'about' }
  | { name: 'not_found' };

export function parseHash(hash: string): Route {
  const raw = hash.replace(/^#/, '') || '/';
  const [path, query = ''] = raw.split('?', 2);
  const params = new URLSearchParams(query);
  const parts = path.split('/').filter(Boolean).map((s) => {
    try {
      return decodeURIComponent(s);
    } catch {
      return s;
    }
  });
  if (parts.length === 0) return { name: 'home' };
  switch (parts[0]) {
    case 'chat':
      return parts[1] ? { name: 'chat', id: parts[1] } : { name: 'home' };
    case 'library': {
      if (!parts[1]) return { name: 'library', q: params.get('q') ?? '' };
      const p = params.get('p');
      const n = p !== null && /^\d+$/.test(p) ? Number(p) : null;
      return { name: 'article', id: parts[1], passage: n };
    }
    case 'documents':
      return { name: 'documents' };
    case 'settings':
      return { name: 'settings' };
    case 'about':
      return { name: 'about' };
    default:
      return { name: 'not_found' };
  }
}
