import type { UiMessage } from './chat.svelte';

/** Shown under any finished answer that cites no source on the stick. */
export const GENERAL_ANSWER_WARNING =
  "Heads up: this answer comes from the model's training data. There's no source on this stick to check it against, so use caution and verify anything important.";

/** True for a finished assistant answer with no library or document sources. */
export function isGeneralAnswer(m: Pick<UiMessage, 'role' | 'content' | 'sources' | 'status' | 'streaming'>): boolean {
  return (
    m.role === 'assistant' &&
    !m.streaming &&
    m.status !== 'error' &&
    m.content.trim().length > 0 &&
    (m.sources?.length ?? 0) === 0
  );
}
