// prep:// links and hash routes.

import { parsePoint, type Endpoint, type Profile } from './directions';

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
  | ({ name: 'browse' } & BrowseLocation)
  | { name: 'article'; id: string; passage: number | null }
  | { name: 'documents' }
  | { name: 'notes'; id: string | null }
  | ({ name: 'map' } & MapFocus)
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
      if (parts[1] === BROWSE_SEGMENT && !parts[2]) return { name: 'browse', ...browseFromParams(params) };
      const p = params.get('p');
      const n = p !== null && /^\d+$/.test(p) ? Number(p) : null;
      return { name: 'article', id: parts[1], passage: n };
    }
    case 'documents':
      return { name: 'documents' };
    case 'notes':
      return { name: 'notes', id: parts[1] ?? null };
    case 'map':
      return { name: 'map', ...mapFocusFromParams(params) };
    case 'settings':
      return { name: 'settings' };
    case 'about':
      return { name: 'about' };
    case 'pair':
      // The phone pairing link (#/pair?code=). Unpaired phones see the pairing screen
      // whatever the route; a paired phone just lands on the start page.
      return { name: 'home' };
    default:
      return { name: 'not_found' };
  }
}

/** `#/library/browse` is reserved; no article id is "browse". */
const BROWSE_SEGMENT = 'browse';

/** Where the user is in the browse index. Empty strings mean "not set". */
export interface BrowseLocation {
  pack: string;
  category: string;
  letter: string;
  title: string;
  /** Show every article of the pack A to Z instead of its categories. */
  all: boolean;
}

function browseFromParams(p: URLSearchParams): BrowseLocation {
  const letter = (p.get('letter') ?? '').toUpperCase();
  return {
    pack: p.get('pack') ?? '',
    category: p.get('category') ?? '',
    letter: /^[A-Z#]$/.test(letter) ? letter : '',
    title: p.get('title') ?? '',
    all: p.get('all') === '1',
  };
}

/** `#/library/browse?pack=..&category=..&letter=..`; `{}` is the library start page. */
export function browseHref(loc: Partial<BrowseLocation>): string {
  if (!loc.pack) return '#/library';
  const p = new URLSearchParams();
  p.set('pack', loc.pack);
  if (loc.category) p.set('category', loc.category);
  if (loc.all && !loc.category) p.set('all', '1');
  if (loc.letter) p.set('letter', loc.letter);
  if (loc.title) p.set('title', loc.title);
  return `#/library/${BROWSE_SEGMENT}?${p.toString()}`;
}

export function searchHref(q: string): string {
  const t = q.trim();
  return t ? `#/library?q=${encodeURIComponent(t)}` : '#/library';
}

/** Where `#/map` should open. All null: the region's default view. */
export interface MapFocus {
  lat: number | null;
  lon: number | null;
  zoom: number | null;
  /** Label for a marker at lat/lon. */
  label: string;
  /** Open directions for this route (from a chat answer). */
  route?: { from: Endpoint; to: Endpoint; profile: Profile } | null;
}

function num(v: string | null, min: number, max: number): number | null {
  if (v === null || v.trim() === '') return null;
  const n = Number(v);
  return Number.isFinite(n) && n >= min && n <= max ? n : null;
}

function mapFocusFromParams(p: URLSearchParams): MapFocus {
  const lat = num(p.get('lat'), -90, 90);
  const lon = num(p.get('lon'), -180, 180);
  const both = lat !== null && lon !== null;
  const from = parsePoint(p.get('from'));
  const to = parsePoint(p.get('to'));
  return {
    lat: both ? lat : null,
    lon: both ? lon : null,
    zoom: num(p.get('z'), 0, 22),
    label: (p.get('name') ?? '').slice(0, 200),
    route:
      from && to
        ? {
            from: { ...from, label: (p.get('fname') ?? 'Start').slice(0, 200) },
            to: { ...to, label: (p.get('tname') ?? 'Destination').slice(0, 200) },
            profile: p.get('profile') === 'foot' ? 'foot' : 'car',
          }
        : undefined,
  };
}

/** `#/map?lat=..&lon=..&z=..&name=..` */
export function mapHref(f?: { lat: number; lon: number; zoom?: number | null; label?: string }): string {
  if (!f) return '#/map';
  const p = new URLSearchParams();
  p.set('lat', f.lat.toFixed(5));
  p.set('lon', f.lon.toFixed(5));
  if (f.zoom !== null && f.zoom !== undefined) p.set('z', String(f.zoom));
  if (f.label) p.set('name', f.label);
  return `#/map?${p.toString()}`;
}
