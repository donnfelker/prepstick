import { describe, expect, it, vi } from 'vitest';
import { CARD_DISMISS, CARD_LABEL, CARD_LINES, EMPTY_STATE_LINE, dismissCard, shouldShowCard } from './citedAnswers';

describe('shouldShowCard', () => {
  it('waits for settings', () => {
    expect(shouldShowCard(null)).toBe(false);
  });

  it('shows until it was seen', () => {
    expect(shouldShowCard({ citations_card_seen: false })).toBe(true);
    // An older server or settings file without the field: show it once.
    expect(shouldShowCard({})).toBe(true);
    expect(shouldShowCard({ citations_card_seen: true })).toBe(false);
  });
});

describe('dismissCard', () => {
  it('saves the setting from the computer', async () => {
    const save = vi.fn().mockResolvedValue({});
    const markSeen = vi.fn();
    expect(await dismissCard(false, save, markSeen)).toBe(true);
    expect(save).toHaveBeenCalledWith({ citations_card_seen: true });
    expect(markSeen).not.toHaveBeenCalled();
  });

  it('does not save from a phone, and keeps it hidden for the next chat', async () => {
    // The card reads app.settings each time ChatView mounts, so a phone dismissal is
    // written there in memory and holds across chats until the page reloads.
    let settings: { citations_card_seen?: boolean } = { citations_card_seen: false };
    const save = vi.fn().mockResolvedValue({});
    const markSeen = vi.fn(() => {
      settings = { ...settings, citations_card_seen: true };
    });
    expect(shouldShowCard(settings)).toBe(true);
    expect(await dismissCard(true, save, markSeen)).toBe(false);
    expect(save).not.toHaveBeenCalled();
    expect(markSeen).toHaveBeenCalledOnce();
    // A remount (another chat) reads the same settings.
    expect(shouldShowCard(settings)).toBe(false);
  });

  it('survives a failed save and still hides the card', async () => {
    const save = vi.fn().mockRejectedValue(new Error('offline'));
    const markSeen = vi.fn();
    expect(await dismissCard(false, save, markSeen)).toBe(false);
    expect(markSeen).toHaveBeenCalledOnce();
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
