import { RefreshCw } from 'lucide-react';
import { useContext } from 'react';

import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { GameSheetView, SheetSource } from '@/ipc/types';
import { formatRelative } from '@/lib/format';
import { SOURCE_NAMES } from '@/lib/sheet';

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
  const notes = Object.entries(sheet.notes) as [
    SheetSource,
    NonNullable<GameSheetView['notes'][SheetSource]>,
  ][];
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
