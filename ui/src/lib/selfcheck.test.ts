import { describe, expect, it } from 'vitest';
import {
  applyCheckEvent,
  checkStageText,
  GUARDED_LINE,
  HIGH_RISK_NOTICE,
  showHighRisk,
  UNVERIFIED_WARNING,
  verificationText,
} from './answer';
import type { UiMessage } from './chat.svelte';

const streaming = (): UiMessage => ({
  id: 'a',
  role: 'assistant',
  content: '',
  sources: [],
  created_at: '',
  status: 'complete',
  streaming: true,
});
const verificationEvent = (
  status: 'verified' | 'unverified' | 'off' | 'guarded',
  attempts: number,
  high_risk = false,
) => ({
  event: 'verification' as const,
  data: { status, attempts, high_risk, topics: [], judge_ms: 1, added_ms: 2 },
});

describe('self-check stages', () => {
  it('shows the checking line with the attempt number', () => {
    expect(checkStageText({ phase: 'checking', attempt: 1, max: 3 })).toBe('Checking this answer against the library…');
    expect(checkStageText({ phase: 'checking', attempt: 2, max: 3 })).toBe('Re-checking the revised answer (try 2 of 3)…');
    expect(checkStageText({ phase: 'revising', attempt: 3, max: 3 })).toBe(
      'Found a possible problem. Revising the answer (try 3 of 3)…',
    );
  });

  it('pass on the first try: checking, then a verified line', () => {
    const m = streaming();
    applyCheckEvent(m, { event: 'delta', data: { text: 'Boil water.' } });
    applyCheckEvent(m, { event: 'verifying', data: { attempt: 1, max: 3 } });
    expect(m.check).toEqual({ phase: 'checking', attempt: 1, max: 3 });
    applyCheckEvent(m, verificationEvent('verified', 1));
    expect(m.check).toBeNull();
    expect(m.content).toBe('Boil water.');
    expect(verificationText(m.verification)).toBe('Checked against the library');
  });

  it('retry keeps the old text faded until the new text arrives, then replaces it', () => {
    const m = streaming();
    applyCheckEvent(m, { event: 'delta', data: { text: 'Old answer.' } });
    applyCheckEvent(m, { event: 'verifying', data: { attempt: 1, max: 3 } });
    applyCheckEvent(m, { event: 'retry', data: { attempt: 2, max: 3 } });
    expect(m.replacing).toBe(true);
    expect(m.content).toBe('Old answer.');
    expect(checkStageText(m.check!)).toBe('Found a possible problem. Revising the answer (try 2 of 3)…');
    applyCheckEvent(m, { event: 'delta', data: { text: 'New ' } });
    expect(m.replacing).toBe(false);
    expect(m.check).toBeNull();
    applyCheckEvent(m, { event: 'delta', data: { text: 'answer.' } });
    expect(m.content).toBe('New answer.');
    applyCheckEvent(m, { event: 'verifying', data: { attempt: 2, max: 3 } });
    expect(checkStageText(m.check!)).toBe('Re-checking the revised answer (try 2 of 3)…');
    applyCheckEvent(m, verificationEvent('verified', 2));
    expect(verificationText(m.verification)).toBe('Checked after 1 revision');
  });

  it('three failed checks end unverified with the last attempt shown', () => {
    const m = streaming();
    applyCheckEvent(m, { event: 'delta', data: { text: 'One.' } });
    for (const attempt of [2, 3]) {
      applyCheckEvent(m, { event: 'verifying', data: { attempt: attempt - 1, max: 3 } });
      applyCheckEvent(m, { event: 'retry', data: { attempt, max: 3 } });
      applyCheckEvent(m, { event: 'delta', data: { text: `Try ${attempt}.` } });
    }
    applyCheckEvent(m, { event: 'verifying', data: { attempt: 3, max: 3 } });
    applyCheckEvent(m, verificationEvent('unverified', 3));
    expect(m.content).toBe('Try 3.');
    expect(m.verification).toEqual({ status: 'unverified', attempts: 3 });
    expect(verificationText(m.verification)).toBe(UNVERIFIED_WARNING);
  });

  it('final lines for each result', () => {
    expect(verificationText({ status: 'verified', attempts: 3 })).toBe('Checked after 2 revisions');
    expect(verificationText({ status: 'unverified', attempts: 1 })).toBe(UNVERIFIED_WARNING);
    expect(verificationText({ status: 'off', attempts: 1 })).toBeNull();
    expect(verificationText(null)).toBeNull();
    expect(verificationText(undefined)).toBeNull();
  });

  it('high-risk notice shows on finished answers that matched a danger topic', () => {
    const m = streaming();
    applyCheckEvent(m, verificationEvent('off', 1, true));
    expect(showHighRisk(m)).toBe(false);
    m.streaming = false;
    expect(showHighRisk(m)).toBe(true);
    expect(showHighRisk({ ...m, status: 'error' })).toBe(false);
    expect(showHighRisk({ ...m, high_risk: false })).toBe(false);
    // A reloaded answer from an older server has no field.
    expect(showHighRisk({ role: 'assistant', status: 'complete', streaming: false })).toBe(false);
  });

  it('a guarded answer shows the quoted line and no high-risk notice', () => {
    const m = streaming();
    applyCheckEvent(m, verificationEvent('guarded', 0, true));
    m.streaming = false;
    expect(m.verification).toEqual({ status: 'guarded', attempts: 0 });
    expect(verificationText(m.verification)).toBe(GUARDED_LINE);
    expect(m.high_risk).toBe(true);
    expect(showHighRisk(m)).toBe(false);
  });

  it('copy has no em or en dashes', () => {
    for (const t of [
      HIGH_RISK_NOTICE,
      UNVERIFIED_WARNING,
      GUARDED_LINE,
      checkStageText({ phase: 'checking', attempt: 1, max: 3 }),
      checkStageText({ phase: 'checking', attempt: 2, max: 3 }),
      checkStageText({ phase: 'revising', attempt: 2, max: 3 }),
      verificationText({ status: 'verified', attempts: 1 })!,
      verificationText({ status: 'verified', attempts: 2 })!,
    ]) {
      expect(t).not.toMatch(/[–—]/);
    }
  });
});
