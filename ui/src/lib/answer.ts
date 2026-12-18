import type { UiMessage } from './chat.svelte';
import type { Verification, VerificationEvent } from './types';

/** Shown under any finished answer that cites no source on the stick. */
export const GENERAL_ANSWER_WARNING =
  "Heads up: this answer comes from the model's training data. There's no source on this stick to check it against, so use caution and verify anything important.";

/** Shown above the place links of an answer that used the offline map. */
export const MAP_SOURCE_LABEL = 'From the offline map';

/** Shown under an answer whose question or text matched a danger-list topic. */
export const HIGH_RISK_NOTICE =
  'This topic can cause harm if the answer is wrong. Check it against the library article before you act.';

/** Fixed notice on every answer about a photo of a living thing, water, or an injury. */
export const PHOTO_NOTICE = 'Photo identification is often wrong. Never eat, touch, or treat based on a photo.';

/**
 * True when an answer should show the fixed photo notice. The server decides for a
 * finished answer (`photo_notice`); an answer to a photo that is still streaming, was
 * stopped, or failed always shows it.
 */
export function showPhotoNotice(
  m: Pick<UiMessage, 'role' | 'photo_notice' | 'streaming' | 'status'>,
  afterPhoto = false,
): boolean {
  if (m.role !== 'assistant') return false;
  if (m.photo_notice === true) return true;
  return afterPhoto && (m.streaming === true || m.status !== 'complete');
}

/** Shown under an answer that no self-check attempt passed. */
export const UNVERIFIED_WARNING =
  'Prep Stick could not verify this answer after 3 tries. Here is what it found. Use it with skepticism: there is no outside source to check it against on an offline device.';

/**
 * True for a finished assistant answer with no source on the stick: no library or
 * document sources and no place from the offline map.
 */
export function isGeneralAnswer(m: Pick<UiMessage, 'role' | 'content' | 'sources' | 'places' | 'status' | 'streaming'>): boolean {
  return (
    m.role === 'assistant' &&
    !m.streaming &&
    m.status !== 'error' &&
    m.content.trim().length > 0 &&
    (m.sources?.length ?? 0) === 0 &&
    (m.places?.length ?? 0) === 0
  );
}

/** The self-check stage of an answer that is still streaming. */
export interface CheckStage {
  phase: 'checking' | 'revising';
  attempt: number;
  max: number;
}

/** Status line while the self-check runs. */
export function checkStageText(s: CheckStage): string {
  if (s.phase === 'revising') return `Found a possible problem. Revising the answer (try ${s.attempt} of ${s.max})…`;
  if (s.attempt <= 1) return 'Checking this answer against the library…';
  return `Re-checking the revised answer (try ${s.attempt} of ${s.max})…`;
}

/** Under an answer the topic guard wrote: library quotes, no model answer. */
export const GUARDED_LINE = 'Quoted from the library, not written by the model';

/** The small line under a finished, checked answer. Null when there is none to show. */
export function verificationText(v: Verification | null | undefined): string | null {
  if (!v || v.status === 'off') return null;
  if (v.status === 'unverified') return UNVERIFIED_WARNING;
  if (v.status === 'guarded') return GUARDED_LINE;
  const revisions = v.attempts - 1;
  if (revisions <= 0) return 'Checked against the library';
  return `Checked after ${revisions} ${revisions === 1 ? 'revision' : 'revisions'}`;
}

/** True when a finished answer should show the high-risk notice. */
export function showHighRisk(
  m: Pick<UiMessage, 'role' | 'streaming' | 'status' | 'high_risk' | 'verification'>,
): boolean {
  // A guarded answer already says why it only quotes the library.
  if (m.verification?.status === 'guarded') return false;
  return m.role === 'assistant' && !m.streaming && m.status !== 'error' && m.high_risk === true;
}

type CheckEvent =
  | { event: 'verifying'; data: { attempt: number; max: number } }
  | { event: 'retry'; data: { attempt: number; max: number } }
  | { event: 'verification'; data: VerificationEvent }
  | { event: 'delta'; data: { text: string } };

/**
 * Apply a self-check stream event (or answer text) to a streaming answer. After a
 * `retry`, the old text stays on screen, faded, until the new attempt's first text
 * arrives and replaces it.
 */
export function applyCheckEvent(m: UiMessage, ev: CheckEvent): void {
  switch (ev.event) {
    case 'verifying':
      m.check = { phase: 'checking', attempt: ev.data.attempt, max: ev.data.max };
      m.toolLabel = null;
      break;
    case 'retry':
      m.check = { phase: 'revising', attempt: ev.data.attempt, max: ev.data.max };
      m.replacing = true;
      break;
    case 'delta':
      m.toolLabel = null;
      if (m.replacing) {
        m.content = ev.data.text;
        m.replacing = false;
        m.check = null;
      } else {
        m.content += ev.data.text;
      }
      break;
    case 'verification':
      m.check = null;
      m.replacing = false;
      m.verification = { status: ev.data.status, attempts: ev.data.attempts };
      m.high_risk = ev.data.high_risk;
      m.photo_notice = ev.data.photo_notice === true;
      break;
  }
}
