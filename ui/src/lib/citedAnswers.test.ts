import { describe, expect, it, vi } from 'vitest';
import { CARD_DISMISS, CARD_LABEL, CARD_LINES, EMPTY_STATE_LINE, dismissCard, shouldShowCard } from './citedAnswers';

describe('shouldShowCard', () => {
  it('waits for settings', () => {
    expect(shouldShowCard(null, false)).toBe(false);
  });

  it('shows until it was seen', () => {
    expect(shouldShowCard({ citations_card_seen: false }, false)).toBe(true);
    // An older server or settings file without the field: show it once.
    expect(shouldShowCard({}, false)).toBe(true);
    expect(shouldShowCard({ citations_card_seen: true }, false)).toBe(false);
  });

  it('stays hidden after a dismissal in this page', () => {
    expect(shouldShowCard({ citations_card_seen: false }, true)).toBe(false);
  });
});

describe('dismissCard', () => {
  it('saves the setting from the computer', async () => {
    const save = vi.fn().mockResolvedValue({});
    expect(await dismissCard(false, save)).toBe(true);
    expect(save).toHaveBeenCalledWith({ citations_card_seen: true });
  });

  it('does not save from a phone', async () => {
    const save = vi.fn().mockResolvedValue({});
    expect(await dismissCard(true, save)).toBe(false);
    expect(save).not.toHaveBeenCalled();
  });

  it('survives a failed save', async () => {
    const save = vi.fn().mockRejectedValue(new Error('offline'));
    expect(await dismissCard(false, save)).toBe(false);
  });
});

describe('copy', () => {
  const all = [CARD_LABEL, ...CARD_LINES, CARD_DISMISS, EMPTY_STATE_LINE];

  it('says how to check an answer and that answers can be wrong', () => {
    expect(CARD_LINES.join(' ')).toMatch(/open the page it came from/);
    expect(CARD_LINES.join(' ')).toMatch(/can be wrong/);
    expect(EMPTY_STATE_LINE).toMatch(/open the page it came from/);
  });

  it('follows the writing rules', () => {
    for (const s of all) {
      expect(s).not.toMatch(/[–—]/);
      expect(s).not.toMatch(/\b(accurate|accuracy|safe|safety|guarantee|trust|always right|never wrong)\b/i);
    }
  });
});
