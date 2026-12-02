import { describe, expect, it } from 'vitest';
import { isGeneralAnswer, GENERAL_ANSWER_WARNING, MAP_SOURCE_LABEL } from './answer';

const base = { role: 'assistant' as const, content: 'Answer.', sources: [], status: 'complete' as const, streaming: false };
const source = { article_id: 'a', passage: 0, title: 'T', local_link: 'prep://library/a#0', source_url: null, license: null, credit: null };

describe('isGeneralAnswer', () => {
  it('flags finished answers with no sources', () => {
    expect(isGeneralAnswer(base)).toBe(true);
    expect(isGeneralAnswer({ ...base, status: 'stopped' })).toBe(true);
  });
  it('skips cited, streaming, empty, errored, and user messages', () => {
    expect(isGeneralAnswer({ ...base, sources: [source] })).toBe(false);
    expect(isGeneralAnswer({ ...base, streaming: true })).toBe(false);
    expect(isGeneralAnswer({ ...base, content: '  ' })).toBe(false);
    expect(isGeneralAnswer({ ...base, status: 'error' })).toBe(false);
    expect(isGeneralAnswer({ ...base, role: 'user' })).toBe(false);
  });
  it('counts a place from the offline map as a source', () => {
    const place = { name: 'Mercy Hospital', kind: 'hospital', lat: 38.6, lon: -90.2, zoom: 14 };
    expect(isGeneralAnswer({ ...base, places: [place] })).toBe(false);
    expect(isGeneralAnswer({ ...base, places: [] })).toBe(true);
  });
  it('warning copy has no em or en dashes', () => {
    expect(GENERAL_ANSWER_WARNING).not.toMatch(/[–—]/);
    expect(MAP_SOURCE_LABEL).not.toMatch(/[–—]/);
  });
});
