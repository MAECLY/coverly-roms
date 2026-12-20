/**
 * Play time and «last played» as people read and type them (tanda C §8.2):
 * time as hours and minutes (`12:05`), the last time as «hace 3 días».
 */

/** Seconds as `H:MM` (minutes rounded down; hours unbounded). */
export function formatPlayTime(seconds: number): string {
  const total = Math.max(0, Math.floor(seconds / 60));
  const h = Math.floor(total / 60);
  const m = total % 60;
  return `${String(h)}:${String(m).padStart(2, '0')}`;
}

/** The most a person may type: ten thousand hours. */
const MAX_HOURS = 9_999;

/** `H:MM` or `H:MM:SS` (or whole hours) as seconds; `null` when not. */
export function parsePlayTime(text: string): number | null {
  const m = /^\s*(\d{1,4})(?::([0-5]\d))?(?::([0-5]\d))?\s*$/.exec(text);
  if (!m) return null;
  const h = Number(m[1]);
  if (h > MAX_HOURS) return null;
  if (m[3] !== undefined && m[2] === undefined) return null;
  return h * 3600 + Number(m[2] ?? 0) * 60 + Number(m[3] ?? 0);
}

const UNITS: readonly [Intl.RelativeTimeFormatUnit, number][] = [
  ['year', 365 * 86_400],
  ['month', 30 * 86_400],
  ['week', 7 * 86_400],
  ['day', 86_400],
  ['hour', 3_600],
  ['minute', 60],
];

/** «hace 3 días» / «3 days ago», in the largest whole unit; «ahora» for
 * under a minute (and for a time a little in the future, clock skew). */
export function playedAgo(at: number, now: number, locale: string): string {
  const rtf = new Intl.RelativeTimeFormat(locale, { numeric: 'auto' });
  const diff = Math.max(0, now - at);
  for (const [unit, size] of UNITS) {
    if (diff >= size) return rtf.format(-Math.floor(diff / size), unit);
  }
  return rtf.format(0, 'second');
}

/** A Unix time as the person's local date, `YYYY-MM-DD` (date inputs). */
export function localDate(at: number): string {
  const d = new Date(at * 1000);
  const p = (n: number) => String(n).padStart(2, '0');
  return `${String(d.getFullYear())}-${p(d.getMonth() + 1)}-${p(d.getDate())}`;
}

/** `YYYY-MM-DD` as local midnight, Unix seconds; `null` when not a date. */
export function fromLocalDate(text: string): number | null {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(text);
  if (!m) return null;
  const d = new Date(Number(m[1]), Number(m[2]) - 1, Number(m[3]));
  if (
    d.getFullYear() !== Number(m[1]) ||
    d.getMonth() !== Number(m[2]) - 1 ||
    d.getDate() !== Number(m[3])
  )
    return null;
  return Math.floor(d.getTime() / 1000);
}

/** The person's offset from UTC now, in minutes east (`+60` in Madrid
 * in winter): imported local times are read with it. */
export function utcOffsetMinutes(): number {
  return -new Date().getTimezoneOffset();
}
