import { describe, expect, it } from 'vitest';
import { hasPdfOriginal, originalPageUrl, packFileUrl, passageSegments } from './originals';
import type { Article } from './types';

describe('packFileUrl', () => {
  it('builds file URLs for plain names in the two folders', () => {
    expect(packFileUrl('essentials', 'images/ready-gov-abc.png')).toBe('/library/files/essentials/images/ready-gov-abc.png');
    expect(packFileUrl('essentials', 'originals/army-atp-4-02-11.pdf')).toBe(
      '/library/files/essentials/originals/army-atp-4-02-11.pdf',
    );
  });
  it('refuses other paths and packs', () => {
    expect(packFileUrl('essentials', 'images/../x.png')).toBeNull();
    expect(packFileUrl('essentials', 'pack.toml')).toBeNull();
    expect(packFileUrl('essentials', 'images/a/b.png')).toBeNull();
    expect(packFileUrl('essentials', 'images/.x.png')).toBeNull();
    expect(packFileUrl('Bad Pack', 'images/x.png')).toBeNull();
    expect(packFileUrl(null, 'images/x.png')).toBeNull();
  });
});

describe('originalPageUrl', () => {
  it('links to the passage page', () => {
    expect(originalPageUrl('usda-guide-1', 4)).toBe('/library/original/usda-guide-1?p=4');
    expect(originalPageUrl('usda-guide-1')).toBe('/library/original/usda-guide-1');
  });
});

describe('hasPdfOriginal', () => {
  const base: Article = { id: 'a', title: 'A', pack: 'essentials', source_url: null, license: null, credit: null, passages: [] };
  it('needs a PDF original with a good path', () => {
    expect(hasPdfOriginal(base)).toBe(false);
    expect(hasPdfOriginal({ ...base, original: { pack: 'essentials', path: 'originals/a.pdf', kind: 'pdf' } })).toBe(true);
    expect(hasPdfOriginal({ ...base, original: { pack: 'essentials', path: '../a.pdf', kind: 'pdf' } })).toBe(false);
  });
});

describe('passageSegments', () => {
  const text = '# Water\n\nStore water.\n\nBoil water.';
  it('returns the text alone without pictures', () => {
    expect(passageSegments(text, undefined, 'essentials')).toEqual([{ kind: 'text', text }]);
  });
  it('puts each picture before its paragraph', () => {
    const segs = passageSegments(
      text,
      [
        { path: 'images/b.png', alt: 'Boiling', at: 2 },
        { path: 'images/end.jpg', alt: '', at: 3 },
      ],
      'essentials',
    );
    expect(segs).toEqual([
      { kind: 'text', text: '# Water\n\nStore water.' },
      { kind: 'image', src: '/library/files/essentials/images/b.png', alt: 'Boiling' },
      { kind: 'text', text: 'Boil water.' },
      { kind: 'image', src: '/library/files/essentials/images/end.jpg', alt: '' },
    ]);
  });
  it('drops pictures with bad paths and clamps positions', () => {
    const segs = passageSegments(text, [
      { path: 'images/../x.png', alt: 'x', at: 0 },
      { path: 'images/first.png', alt: 'first', at: -3 },
    ], 'essentials');
    expect(segs[0]).toEqual({ kind: 'image', src: '/library/files/essentials/images/first.png', alt: 'first' });
    expect(segs).toHaveLength(2);
  });
});
