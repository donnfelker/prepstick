import { describe, expect, it } from 'vitest';
import {
  DISMISS_KEY,
  addMonths,
  hiddenUntilAfterDismiss,
  isStale,
  monthYear,
  parseDay,
  readHiddenUntil,
  shouldShow,
  staleText,
  writeHiddenUntil,
} from './staleStick';

const at = (iso: string) => new Date(iso);

describe('dates', () => {
  it('parses YYYY-MM-DD only', () => {
    expect(parseDay('2026-11-15')?.toISOString()).toBe('2026-11-15T00:00:00.000Z');
    expect(parseDay('2026-02-30')).toBeNull();
    expect(parseDay('2026-11-5')).toBeNull();
    expect(parseDay(null)).toBeNull();
    expect(parseDay('')).toBeNull();
  });

  it('adds calendar months and clamps the day', () => {
    expect(addMonths(at('2026-11-15T00:00:00Z'), 6).toISOString()).toBe('2027-05-15T00:00:00.000Z');
    expect(addMonths(at('2026-08-31T00:00:00Z'), 6).toISOString()).toBe('2027-02-28T00:00:00.000Z');
    expect(addMonths(at('2027-08-31T00:00:00Z'), 6).toISOString()).toBe('2028-02-29T00:00:00.000Z');
  });

  it('names the month', () => {
    expect(monthYear('2026-11-15')).toBe('November 2026');
    expect(monthYear('2027-01-02')).toBe('January 2027');
  });
});

describe('isStale', () => {
  it('is stale only more than 6 months after the build date', () => {
    expect(isStale('2026-11-15', at('2027-05-14T23:59:00Z'))).toBe(false);
    expect(isStale('2026-11-15', at('2027-05-15T00:00:00Z'))).toBe(false);
    expect(isStale('2026-11-15', at('2027-05-15T00:00:01Z'))).toBe(true);
    expect(isStale('2026-11-15', at('2031-01-01T00:00:00Z'))).toBe(true);
  });

  it('is never stale with a clock before the build or no date', () => {
    expect(isStale('2026-11-15', at('2001-01-01T00:00:00Z'))).toBe(false);
    expect(isStale(null, at('2031-01-01T00:00:00Z'))).toBe(false);
    expect(isStale('soon', at('2031-01-01T00:00:00Z'))).toBe(false);
  });
});

describe('shouldShow and dismissing', () => {
  const now = at('2027-08-01T12:00:00Z');

  it('shows on an old stick until dismissed', () => {
    expect(shouldShow('2026-11-15', now, null)).toBe(true);
    expect(shouldShow('2027-06-01', now, null)).toBe(false);
  });

  it('hides for 6 months after a dismissal', () => {
    const until = hiddenUntilAfterDismiss(now);
    expect(until).toBe('2028-02-01T12:00:00.000Z');
    expect(shouldShow('2026-11-15', at('2027-12-31T00:00:00Z'), until)).toBe(false);
    expect(shouldShow('2026-11-15', at('2028-02-01T12:00:00Z'), until)).toBe(true);
    expect(shouldShow('2026-11-15', now, 'garbage')).toBe(true);
  });

  it('says where newer versions may be', () => {
    expect(staleText('2026-11-15')).toBe(
      'This Prep Stick is from November 2026. Newer versions may be at updates.prepstick.ai.',
    );
  });
});

describe('storage', () => {
  it('round-trips through storage', () => {
    const map = new Map<string, string>();
    const s = { getItem: (k: string) => map.get(k) ?? null, setItem: (k: string, v: string) => void map.set(k, v) };
    expect(readHiddenUntil(s)).toBeNull();
    writeHiddenUntil('2028-02-01T12:00:00.000Z', s);
    expect(map.get(DISMISS_KEY)).toBe('2028-02-01T12:00:00.000Z');
    expect(readHiddenUntil(s)).toBe('2028-02-01T12:00:00.000Z');
  });

  it('survives storage that throws', () => {
    const bad = {
      getItem: () => {
        throw new Error('blocked');
      },
      setItem: () => {
        throw new Error('blocked');
      },
    };
    expect(readHiddenUntil(bad)).toBeNull();
    expect(() => writeHiddenUntil('x', bad)).not.toThrow();
    expect(readHiddenUntil(null)).toBeNull();
  });
});
