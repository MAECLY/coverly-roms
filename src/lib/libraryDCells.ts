/**
 * What the Details view says about a game's achievements and integrity
 * (tanda D §8.4): one word or two, from the library's facts, never a
 * colour alone. «—» when nothing is known.
 */
import type { TFunction } from '@/i18n/useT';
import type { IntegrityFactsView, RaFactsView } from '@/ipc/collectionTypes';

export function achievementsCell(
  ra: RaFactsView | undefined,
  t: TFunction,
): string {
  if (!ra) return '—';
  switch (ra.state) {
    case 'has-achievements':
      if (ra.complete) return t('filters.ach.complete');
      if (ra.pending) return t('filters.ach.pending');
      return t('filters.ach.has');
    case 'no-achievements':
      return t('filters.ach.none');
    case 'unsupported-version':
      return t('filters.ach.unsupported-version');
    default:
      return '—';
  }
}

/** The strongest thing to say first: missing files, a bad dump, a file
 * changed since the check, then the check's own word. */
export function integrityCell(
  f: IntegrityFactsView | undefined,
  t: TFunction,
): string {
  if (!f) return '—';
  if (f.missing > 0) return t('filters.int.missing');
  if (f.status === 'bad' && !f.stale) return t('integrity.status.bad');
  if (f.changed > 0 || f.stale) return t('integrity.stale');
  if (f.status) return t(`integrity.status.${f.status}`);
  return '—';
}
