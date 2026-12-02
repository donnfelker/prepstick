import { describe, expect, it } from 'vitest';
import { browseHref, parseHash, readerHref, rewritePrepLink, searchHref } from './links';

describe('rewritePrepLink', () => {
  it('rewrites library links with a passage', () => {
    expect(rewritePrepLink('prep://library/readygov-water#3')).toBe('#/library/readygov-water?p=3');
  });
  it('rewrites links without a passage', () => {
    expect(rewritePrepLink('prep://library/doc-abc123')).toBe('#/library/doc-abc123');
  });
  it('rejects other schemes and odd ids', () => {
    expect(rewritePrepLink('https://example.com')).toBeNull();
    expect(rewritePrepLink('prep://library/../x#1')).toBeNull();
    expect(rewritePrepLink('prep://library/a b#1')).toBeNull();
    expect(rewritePrepLink('prep://maps/x')).toBeNull();
  });
});

describe('parseHash', () => {
  it('parses routes', () => {
    expect(parseHash('')).toEqual({ name: 'home' });
    expect(parseHash('#/chat/abc')).toEqual({ name: 'chat', id: 'abc' });
    expect(parseHash('#/library')).toEqual({ name: 'library', q: '' });
    expect(parseHash('#/library?q=water%20storage')).toEqual({ name: 'library', q: 'water storage' });
    expect(parseHash('#/library/fema-kit?p=2')).toEqual({ name: 'article', id: 'fema-kit', passage: 2 });
    expect(parseHash('#/library/fema-kit')).toEqual({ name: 'article', id: 'fema-kit', passage: null });
    expect(parseHash('#/settings')).toEqual({ name: 'settings' });
    expect(parseHash('#/notes')).toEqual({ name: 'notes', id: null });
    expect(parseHash('#/notes/note-abc')).toEqual({ name: 'notes', id: 'note-abc' });
    expect(parseHash('#/nope')).toEqual({ name: 'not_found' });
  });
  it('sends a paired phone from the pairing link to the start page', () => {
    expect(parseHash('#/pair?code=123456')).toEqual({ name: 'home' });
  });
  it('round-trips readerHref', () => {
    expect(parseHash(readerHref('a-1', 0))).toEqual({ name: 'article', id: 'a-1', passage: 0 });
  });
});

describe('browse routes', () => {
  it('parses and builds browse locations', () => {
    const loc = { pack: 'essentials', category: 'Water & food', letter: 'B', title: '', all: false };
    const href = browseHref(loc);
    expect(href).toBe('#/library/browse?pack=essentials&category=Water+%26+food&letter=B');
    expect(parseHash(href)).toEqual({ name: 'browse', ...loc });
    expect(parseHash('#/library/browse?pack=documents&letter=%23')).toMatchObject({ pack: 'documents', letter: '#' });
    expect(parseHash('#/library/browse?pack=x&letter=bad')).toMatchObject({ letter: '' });
    expect(parseHash('#/library/browse?pack=x&all=1')).toMatchObject({ all: true });
    expect(browseHref({})).toBe('#/library');
  });
  it('builds search links', () => {
    expect(searchHref(' cpr ')).toBe('#/library?q=cpr');
    expect(searchHref('')).toBe('#/library');
  });
});
