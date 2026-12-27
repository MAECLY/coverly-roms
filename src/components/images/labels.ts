import type { TFunction } from '@/i18n/useT';
import type { LibraryImage } from '@/ipc/imageTypes';
import { BEFORE, UNKNOWN, sourceKey } from '@/lib/images';

import { sourceName } from '@/components/library/sourceName';

/** The name of a source of the images, or of not having one. */
export function imageSource(t: TFunction, source: string): string {
  if (source === 'upload') return t('images.source.upload');
  if (source === UNKNOWN) return t('images.source.unknown');
  if (source === BEFORE) return t('images.before');
  return sourceName(t, source);
}

/** Where an image came from, as it is known. */
export const sourceOf = (t: TFunction, i: LibraryImage) =>
  imageSource(t, sourceKey(i));

const DAY = 86_400_000;

/** «hoy», «ayer» or the date of a local midnight; `null`: not known. */
export function dayLabel(
  t: TFunction,
  day: number | null,
  locale: string,
): string {
  if (day === null) return t('images.noDate');
  const now = new Date();
  const today = new Date(
    now.getFullYear(),
    now.getMonth(),
    now.getDate(),
  ).getTime();
  const ago = Math.round((today - day) / DAY);
  const text =
    ago === 0 || ago === 1
      ? new Intl.RelativeTimeFormat(locale, { numeric: 'auto' }).format(
          -ago,
          'day',
        )
      : new Intl.DateTimeFormat(locale, { dateStyle: 'long' }).format(day);
  return text.charAt(0).toLocaleUpperCase(locale) + text.slice(1);
}

/** The day and the time an image was added. */
export function addedLabel(
  t: TFunction,
  at: number | undefined,
  locale: string,
): string {
  if (at === undefined) return t('images.source.unknown');
  const d = new Date(at * 1000);
  const day = new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const time = new Intl.DateTimeFormat(locale, { timeStyle: 'short' }).format(
    d,
  );
  return `${dayLabel(t, day, locale)}, ${time}`;
}
