// Stale-stick notice: Prep Stick is offline and cannot know about new versions, but it
// can tell its stick is old. When the computer's clock is more than 6 months past the
// stick's build date, the chat home screen shows one quiet line. Dismissed, it stays
// hidden for 6 months. Nothing is fetched. See docs/plans/2026-11-15-stick-updater.md.

export const STALE_MONTHS = 6;
export const DISMISS_KEY = 'prepstick.staleStickNotice.hiddenUntil';
export const UPDATES_HOST = 'updates.prepstick.ai';

const MONTHS = [
  'January',
  'February',
  'March',
  'April',
  'May',
  'June',
  'July',
  'August',
  'September',
  'October',
  'November',
  'December',
];

/** `YYYY-MM-DD` as a UTC date, or null when it is not one. */
export function parseDay(s: string | null | undefined): Date | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(s ?? '');
  if (!m) return null;
  const [y, mo, d] = [Number(m[1]), Number(m[2]), Number(m[3])];
  const date = new Date(Date.UTC(y, mo - 1, d));
  if (date.getUTCFullYear() !== y || date.getUTCMonth() !== mo - 1 || date.getUTCDate() !== d) return null;
  return date;
}

/** `date` plus `months` calendar months; a day past the end of the month is clamped
 * (August 31 + 6 months is the last day of February). */
export function addMonths(date: Date, months: number): Date {
  const y = date.getUTCFullYear();
  const m = date.getUTCMonth() + months;
  const last = new Date(Date.UTC(y, m + 1, 0)).getUTCDate();
  return new Date(
    Date.UTC(y, m, Math.min(date.getUTCDate(), last), date.getUTCHours(), date.getUTCMinutes(), date.getUTCSeconds()),
  );
}

/** True when `now` is more than 6 months past the build date. A clock set before the
 * build date (a wrong clock) is never stale. */
export function isStale(built: string | null | undefined, now: Date): boolean {
  const b = parseDay(built);
  if (!b) return false;
  return now.getTime() > addMonths(b, STALE_MONTHS).getTime();
}

/** "November 2026". */
export function monthYear(built: string): string {
  const b = parseDay(built);
  return b ? `${MONTHS[b.getUTCMonth()]} ${b.getUTCFullYear()}` : built;
}

export function staleText(built: string): string {
  return `This Prep Stick is from ${monthYear(built)}. Newer versions may be at ${UPDATES_HOST}.`;
}

/** Show the notice? `hiddenUntil` is the stored dismissal (an ISO time) or null. */
export function shouldShow(built: string | null | undefined, now: Date, hiddenUntil: string | null): boolean {
  if (!isStale(built, now)) return false;
  if (!hiddenUntil) return true;
  const until = Date.parse(hiddenUntil);
  return Number.isNaN(until) || now.getTime() >= until;
}

/** The dismissal to store: 6 months from now. */
export function hiddenUntilAfterDismiss(now: Date): string {
  return addMonths(now, STALE_MONTHS).toISOString();
}

/** Read the stored dismissal; null when storage is blocked or empty. */
export function readHiddenUntil(storage: Pick<Storage, 'getItem'> | null = safeStorage()): string | null {
  try {
    return storage?.getItem(DISMISS_KEY) ?? null;
  } catch {
    return null;
  }
}

/** Store a dismissal. Storage that throws (private window, blocked) is ignored. */
export function writeHiddenUntil(value: string, storage: Pick<Storage, 'setItem'> | null = safeStorage()): void {
  try {
    storage?.setItem(DISMISS_KEY, value);
  } catch {
    // The notice comes back next start; nothing else breaks.
  }
}

function safeStorage(): Storage | null {
  try {
    return typeof localStorage === 'undefined' ? null : localStorage;
  } catch {
    return null;
  }
}
