import { describe, expect, it } from 'vitest';
import { categoryLookup, countLabel, groupHits, highlightSegments, sourceLabel } from './browse';
import { QUICK_TOPICS, topicTarget } from './quickTopics';
import type { BrowseIndex, SearchHit } from './types';

const hit = (article_id: string, passage: number): SearchHit => ({
  article_id,
  passage,
  title: article_id,
  text: '',
  score: 1,
  origin: 'library',
  pack: 'p',
});

const index: BrowseIndex = {
  packs: [
    { id: 'a', name: 'Pack A', date: '2026-11-01', article_count: 3, categories: [{ name: 'Water', article_count: 1 }] },
    { id: 'b', name: 'Pack B', date: '2026-11-01', article_count: 9, categories: [{ name: 'water', article_count: 5 }] },
  ],
  documents: { count: 0 },
};

describe('browse helpers', () => {
  it('groups hits by article in rank order', () => {
    const g = groupHits([hit('x', 2), hit('y', 0), hit('x', 5)]);
    expect(g.map((x) => x.hit.article_id)).toEqual(['x', 'y']);
    expect(g[0].more.map((h) => h.passage)).toEqual([5]);
  });
  it('labels sources', () => {
    expect(sourceLabel('documents', null, index)).toBe('My documents');
    expect(sourceLabel('library', 'b', index)).toBe('Pack B');
    expect(sourceLabel('library', 'zz', index)).toBe('zz');
  });
  it('picks the biggest category for quick topics', () => {
    const cats = categoryLookup(index);
    expect(cats.get('water')).toEqual({ pack: 'b', name: 'water' });
    const water = QUICK_TOPICS.find((t) => t.label === 'Water')!;
    expect(topicTarget(water, cats)).toEqual({ kind: 'category', pack: 'b', category: 'water' });
    const cpr = QUICK_TOPICS.find((t) => t.label.startsWith('CPR'))!;
    expect(topicTarget(cpr, cats).kind).toBe('search');
  });
  it('counts', () => {
    expect(countLabel(1)).toBe('1 article');
    expect(countLabel(1234)).toBe('1,234 articles');
  });
});

describe('highlightSegments', () => {
  it('marks query words and prefixes, strips markdown', () => {
    const s = highlightSegments('**Boil** water to purify it. Purification takes time.', 'purif water');
    expect(s.filter((x) => x.hit).map((x) => x.text)).toEqual(['water', 'purify', 'Purification']);
    expect(s.map((x) => x.text).join('')).toBe('Boil water to purify it. Purification takes time.');
  });
  it('handles empty queries', () => {
    expect(highlightSegments('abc', '')).toEqual([{ text: 'abc', hit: false }]);
  });
});
