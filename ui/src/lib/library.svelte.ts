// Library state shared by the Library, Browse, and Reader pages: the browse index,
// small caches so Back is instant, and remembered scroll positions.

import { api } from './api';
import type { BrowseArticle, BrowseIndex, LetterCounts, SearchHit } from './types';

class LibraryStore {
  index = $state<BrowseIndex | null>(null);
  error = $state<string | null>(null);
  private pending: Promise<void> | null = null;

  /** Load the browse index once; `force` reloads it (after adding a document). */
  load(force = false): Promise<void> {
    if (this.pending && !force) return this.pending;
    this.pending = api
      .browse()
      .then((b) => {
        this.index = b;
        this.error = null;
      })
      .catch((e) => {
        this.error = e instanceof Error ? e.message : String(e);
        this.pending = null;
      });
    return this.pending;
  }

  /** Drop everything cached (documents changed). */
  invalidate() {
    listCache.clear();
    searchCache.clear();
    void this.load(true);
  }
}

export const library = new LibraryStore();

// ---------- caches ----------

export interface ListState {
  articles: BrowseArticle[];
  total: number;
  letters: LetterCounts | null;
}

const MAX_ENTRIES = 30;

function capped<V>(m: Map<string, V>, key: string, v: V) {
  m.delete(key);
  m.set(key, v);
  while (m.size > MAX_ENTRIES) m.delete(m.keys().next().value as string);
}

/** Browse lists by URL, so Back shows the same rows that were loaded. */
export const listCache = new Map<string, ListState>();
export const cacheList = (key: string, v: ListState) => capped(listCache, key, v);

/** Search results by query. */
export const searchCache = new Map<string, SearchHit[]>();
export const cacheSearch = (q: string, v: SearchHit[]) => capped(searchCache, q, v);

// ---------- scroll memory ----------

const scrollPos = new Map<string, number>();

/** The page's scroll container (`<main id="main">` in App.svelte). */
export function scroller(): HTMLElement | null {
  return document.getElementById('main');
}

/** Record the scroll position under `key` while mounted. Returns the cleanup. */
export function rememberScroll(key: string): () => void {
  const el = scroller();
  if (!el) return () => {};
  let frame = 0;
  const onScroll = () => {
    cancelAnimationFrame(frame);
    frame = requestAnimationFrame(() => scrollPos.set(key, el.scrollTop));
  };
  el.addEventListener('scroll', onScroll, { passive: true });
  return () => {
    cancelAnimationFrame(frame);
    el.removeEventListener('scroll', onScroll);
  };
}

/** Scroll back to where `key` was, or to the top. */
export function restoreScroll(key: string) {
  const el = scroller();
  if (el) el.scrollTop = scrollPos.get(key) ?? 0;
}
