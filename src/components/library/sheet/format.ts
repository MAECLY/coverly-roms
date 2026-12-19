/** Sheet values as a person reads them, in the UI language. */
import type { FieldValueView } from '@/ipc/types';

/** `2002-11-17` → «17 nov 2002»; `2002-11` → «nov 2002»; `2002` → «2002». */
export function formatPartialDate(date: string, locale: string): string {
  const [y, m, d] = date.split('-').map(Number);
  if (!y) return date;
  if (!m) return String(y);
  const at = new Date(Date.UTC(y, m - 1, d ?? 1));
  return new Intl.DateTimeFormat(locale, {
    year: 'numeric',
    month: 'short',
    ...(d ? { day: 'numeric' } : {}),
    timeZone: 'UTC',
  }).format(at);
}

/** A language or region code by name (`en` → «inglés»), else the code. */
export function languageName(code: string, locale: string): string {
  try {
    return (
      new Intl.DisplayNames([locale], { type: 'language' }).of(code) ?? code
    );
  } catch {
    return code;
  }
}

/** A value on one line, localised (dates, language codes). */
export function displayValue(v: FieldValueView, locale: string): string {
  switch (v.kind) {
    case 'text':
      return v.text;
    case 'list':
      return v.items.join(', ');
    case 'date':
      return formatPartialDate(v.date, locale);
    case 'players':
      return v.min === v.max ? String(v.min) : `${v.min}–${v.max}`;
    case 'score':
      return `${v.score} / 100`;
    case 'series':
      return v.number ? `${v.name} ${v.number}` : v.name;
  }
}
