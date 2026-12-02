// Library originals and pictures (docs/api.md "Library originals").
import type { Article, PassageImage } from './types';

/** `originals/<file>` or `images/<file>` with a plain file name. Anything else is ignored. */
const PACK_FILE = /^(originals|images)\/[A-Za-z0-9_-][A-Za-z0-9._-]*$/;
const PACK_ID = /^[a-z0-9-]+$/;

/** URL of a file kept in a pack, or null if the pack or path is not one the server serves. */
export function packFileUrl(pack: string | null | undefined, path: string): string | null {
  if (!pack || !PACK_ID.test(pack) || !PACK_FILE.test(path) || path.includes('..')) return null;
  return `/library/files/${pack}/${path}`;
}

/** The server route that opens an article's PDF at the page where `passage` starts. */
export function originalPageUrl(articleId: string, passage?: number | null): string {
  const id = encodeURIComponent(articleId);
  return passage === null || passage === undefined ? `/library/original/${id}` : `/library/original/${id}?p=${passage}`;
}

/** Does the article have a source PDF on the stick? */
export function hasPdfOriginal(article: Article | null | undefined): boolean {
  const o = article?.original;
  return !!o && o.kind === 'pdf' && packFileUrl(o.pack, o.path) !== null;
}

export type Segment = { kind: 'text'; text: string } | { kind: 'image'; src: string; alt: string };

/**
 * A passage split into text and pictures: each picture goes before paragraph `at`
 * (paragraphs are separated by a blank line). Pictures with a bad path are dropped.
 */
export function passageSegments(text: string, images: PassageImage[] | undefined, pack: string | null | undefined): Segment[] {
  const pics = (images ?? [])
    .map((img) => ({ ...img, src: packFileUrl(pack, img.path) }))
    .filter((img): img is PassageImage & { src: string } => img.src !== null)
    .sort((a, b) => a.at - b.at);
  if (pics.length === 0) return [{ kind: 'text', text }];
  const paras = text.split('\n\n');
  const out: Segment[] = [];
  let from = 0;
  for (const p of pics) {
    const at = Math.max(0, Math.min(paras.length, p.at));
    if (at > from) out.push({ kind: 'text', text: paras.slice(from, at).join('\n\n') });
    from = Math.max(from, at);
    out.push({ kind: 'image', src: p.src, alt: p.alt ?? '' });
  }
  if (from < paras.length) out.push({ kind: 'text', text: paras.slice(from).join('\n\n') });
  return out;
}
