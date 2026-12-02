// Pure helpers for the Library page and the browse index.

import type { BrowseIndex, SearchHit } from './types';
import type { CategoryLookup } from './quickTopics';

/** Letter bar order, matching the server's sort ("#" first). */
export const LETTERS = ['#', ...'ABCDEFGHIJKLMNOPQRSTUVWXYZ'];

export const DOCUMENTS_PACK = 'documents';
export const DOCUMENTS_LABEL = 'My documents';

export interface HitGroup {
  /** Best passage of the article. */
  hit: SearchHit;
  /** Other matching passages of the same article, in rank order. */
  more: SearchHit[];
}

/** One entry per article, in the order of each article's best hit. */
export function groupHits(hits: SearchHit[]): HitGroup[] {
  const by = new Map<string, HitGroup>();
  for (const h of hits) {
    const g = by.get(h.article_id);
    if (g) g.more.push(h);
    else by.set(h.article_id, { hit: h, more: [] });
  }
  return [...by.values()];
}

/** "My documents" for user files, else the pack's name. */
export function sourceLabel(origin: string | null | undefined, pack: string | null | undefined, index: BrowseIndex | null): string {
  if (origin === 'documents' || (!pack && origin !== 'library')) return DOCUMENTS_LABEL;
  return index?.packs.find((p) => p.id === pack)?.name ?? pack ?? 'Library';
}

/** Category names to the pack with the most articles in that category. */
export function categoryLookup(index: BrowseIndex | null): CategoryLookup {
  const best = new Map<string, { pack: string; name: string; n: number }>();
  for (const p of index?.packs ?? []) {
    for (const c of p.categories) {
      const key = c.name.toLowerCase();
      const cur = best.get(key);
      if (!cur || c.article_count > cur.n) best.set(key, { pack: p.id, name: c.name, n: c.article_count });
    }
  }
  return new Map([...best].map(([k, v]) => [k, { pack: v.pack, name: v.name }]));
}

/** "1 article" / "1,234 articles". */
export function countLabel(n: number, word = 'article'): string {
  return `${n.toLocaleString()} ${word}${n === 1 ? '' : 's'}`;
}

export interface Segment {
  text: string;
  hit: boolean;
}

/** Query words the way the server matches them: lowercase letters and digits; 4+ letters also match as a prefix. */
function queryWords(q: string): string[] {
  return [...new Set(q.toLowerCase().match(/[\p{L}\p{N}]+/gu) ?? [])].filter((w) => w.length > 1);
}

/** Snippet text split into plain and matched parts, with markdown marks removed. */
export function highlightSegments(snippet: string, q: string): Segment[] {
  const text = snippet.replace(/[*_`#>]+/g, '').replace(/\s+/g, ' ').trim();
  const words = queryWords(q);
  if (words.length === 0) return [{ text, hit: false }];
  const out: Segment[] = [];
  let plain = '';
  for (const tok of text.split(/([\p{L}\p{N}]+)/u)) {
    const lower = tok.toLowerCase();
    const hit = tok !== '' && words.some((w) => lower === w || (w.length >= 4 && lower.startsWith(w)));
    if (hit) {
      if (plain) out.push({ text: plain, hit: false });
      plain = '';
      out.push({ text: tok, hit: true });
    } else {
      plain += tok;
    }
  }
  if (plain) out.push({ text: plain, hit: false });
  return out;
}
