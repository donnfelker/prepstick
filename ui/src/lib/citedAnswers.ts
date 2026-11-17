// Cited answers first (I1): a first-run card in the chat and one line on the chat home
// screen. The card shows once; dismissing it saves `citations_card_seen` in
// data/settings.json through PUT /api/settings. A phone cannot save settings, so there
// a dismissal lasts until the page reloads. Copy rules: answers can be wrong, sources
// are shown so the reader can check; no claims of accuracy or safety.
// Decision: docs/decisions/2026-11-16-cited-answers-card.md.

import type { Settings } from './types';

export const CARD_LABEL = 'Sources // Check the answer';

export const CARD_LINES: readonly string[] = [
  'Answers from the library list their sources under the answer, numbered like [1].',
  'Tap a source to open the page it came from and read it yourself.',
  'An answer with no source on the stick is marked as a general answer. Any answer can be wrong.',
];

export const CARD_DISMISS = 'Got it';

/** One line on the chat home screen. */
export const EMPTY_STATE_LINE = 'Answers from the library list their sources. Tap one to open the page it came from.';

/**
 * Show the card? Not until settings have loaded (so it never flashes for someone who
 * dismissed it), not once it was dismissed, and not after a dismissal in this page.
 */
export function shouldShowCard(settings: Pick<Settings, 'citations_card_seen'> | null, dismissedHere: boolean): boolean {
  if (dismissedHere || !settings) return false;
  return settings.citations_card_seen !== true;
}

/**
 * Dismiss the card. Saves the setting from the computer; a phone (or a failed save)
 * keeps it hidden for this page only. Never throws.
 */
export async function dismissCard(
  isPhone: boolean,
  save: (patch: Partial<Settings>) => Promise<unknown>,
): Promise<boolean> {
  if (isPhone) return false;
  try {
    await save({ citations_card_seen: true });
    return true;
  } catch {
    return false;
  }
}
