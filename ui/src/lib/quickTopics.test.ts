import { describe, expect, it } from 'vitest';
import { QUICK_TOPICS, matchTopics } from './quickTopics';

const labels = (q: string) => matchTopics(q).map((t) => t.label);

describe('matchTopics', () => {
  it('shows every topic with no text', () => {
    expect(matchTopics('  ')).toHaveLength(QUICK_TOPICS.length);
  });

  it('finds a topic by its name', () => {
    expect(labels('water')).toEqual(['Water']);
    expect(labels('Wat')).toEqual(['Water']);
  });

  it('finds a topic by its search words, after name matches', () => {
    expect(labels('frost')).toEqual(['Hypothermia and heat']);
    expect(labels('heat')).toEqual(['Hypothermia and heat']);
    expect(labels('poison')).toEqual(['Poisoning']);
  });

  it('needs every word to match', () => {
    expect(labels('safe water')).toEqual(['Water']);
    expect(labels('water snakes')).toEqual([]);
  });

  it('shows nothing for one letter', () => {
    expect(labels('w')).toEqual([]);
  });
});
