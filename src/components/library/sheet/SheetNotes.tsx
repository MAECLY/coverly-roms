import { RefreshCw } from 'lucide-react';
import { useContext } from 'react';

import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { GameSheetView, SheetSource } from '@/ipc/types';
import { formatRelative } from '@/lib/format';
import { SOURCE_NAMES } from '@/lib/sheet';

/** Sources that answer over the network only (no local copy). */
const NETWORK_ONLY: ReadonlySet<SheetSource> = new Set<SheetSource>([
  'screenscraper',
  'igdb',
]);

/**
 * «Actualizar desde las fuentes» with when it last happened, and what each
 * source said then (spec §8.2): plain words in a list, no colour per
 * source.
 */
export function SheetNotes({
  sheet,
  editable,
  refreshing,
  onRefresh,
}: {
  sheet: GameSheetView;
  editable: boolean;
  refreshing: boolean;
  onRefresh(): void;
}) {
  const t = useT();
  const locale = useContext(LocaleContext);
  // Before any refresh the sheet holds local data only: what a network
  // source said (from an older state) would contradict that headline. What
  // the file or the user say has no source to name.
  const notes = (
    Object.entries(sheet.notes) as [
      SheetSource,
      NonNullable<GameSheetView['notes'][SheetSource]>,
    ][]
  ).filter(
    ([source]) =>
      SOURCE_NAMES[source] !== '' &&
      (sheet.refreshed_at || !NETWORK_ONLY.has(source)),
  );
  return (
    <div className="sheet-notes">
      <div className="sheet-notes__line">
        <Button
          size="sm"
          variant="secondary"
          disabled={!editable || refreshing}
          onClick={onRefresh}
        >
          {refreshing ? (
            <Spinner size="sm" decorative />
          ) : (
            <RefreshCw aria-hidden />
          )}
          {t('sheet.refresh')}
        </Button>
        <span className="sheet-notes__when" role="status">
          {refreshing
            ? t('sheet.refreshing')
            : sheet.refreshed_at
              ? t('sheet.refreshedAgo', {
                  when: formatRelative(sheet.refreshed_at * 1000, locale),
                })
              : t('sheet.neverRefreshed')}
        </span>
      </div>
      {notes.length > 0 && (
        <ul className="sheet-notes__list">
          {notes.map(([source, note]) => (
            <li key={source} data-note={note}>
              {t(`sheet.note.${note}`, { source: SOURCE_NAMES[source] })}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
