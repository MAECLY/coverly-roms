import { Maximize2 } from 'lucide-react';
import { useContext } from 'react';

import { Alert } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { errorKey } from '@/ipc/errors';
import type { LocationView } from '@/ipc/types';
import { panelFields } from '@/lib/sheet';
import { useLibraryStore } from '@/stores/libraryStore';
import { useSheetStore } from '@/stores/sheetStore';
import { useViewStore } from '@/stores/viewStore';

import { GameLibraryBlock } from '../player/GameLibraryBlock';
import { SheetField } from './SheetField';
import { SheetNotes } from './SheetNotes';
import { useGameSheet } from './useGameSheet';

/** Why the sheet cannot be edited, in a sentence. */
export function ReadonlyNote({
  reason,
  location,
}: {
  reason: 'offline' | 'not-in-library' | 'unknown-system';
  location: LocationView | null;
}) {
  const t = useT();
  return (
    <p className="sheet-readonly" role="note">
      {t(`sheet.readonly.${reason}`, { volume: location?.label ?? '' })}
    </p>
  );
}

/**
 * «Ficha» in the game panel (tanda B §8.2): the known facts as labelled
 * rows, each with its source, edited in place; «Ver ficha completa» opens
 * the whole sheet over the library. An away or unsaved game shows the
 * same rows read-only, with the reason.
 */
export function SheetSection({
  generation,
  entryId,
  location,
  away = false,
}: {
  generation: number;
  entryId: number;
  location: LocationView | null;
  /** The game's drive is away: read-only whatever the sheet says. */
  away?: boolean;
}) {
  const t = useT();
  const { sheet, loading, busy, error } = useGameSheet(generation, entryId);
  const store = useSheetStore.getState;
  const openFull = useViewStore((s) => s.openFullSheet);
  const view = useLibraryStore((s) => s.view);
  const entry =
    view?.generation === generation ? view.entries[entryId] : undefined;
  const editable = !away && (sheet?.editable ?? false);
  const locale = useContext(LocaleContext);
  const rows = sheet ? panelFields(sheet.fields, locale.slice(0, 2)) : [];
  // The panel's head already names the game.
  const facts = rows.filter((f) => f.field !== 'title');

  return (
    <section
      id="panel-sheet"
      data-panel-section="sheet"
      className="panel-sec sheet-sec"
      aria-labelledby="panel-sheet-h"
      aria-busy={loading || undefined}
    >
      <h3 id="panel-sheet-h" className="panel-sec__h">
        {t('sheet.title')}
        <Button
          variant="ghost"
          size="sm"
          className="sheet-sec__full"
          onClick={() => openFull(generation, entryId)}
        >
          <Maximize2 aria-hidden />
          {t('sheet.openFull')}
        </Button>
      </h3>
      {!sheet && loading && (
        <p className="sheet-loading" role="status">
          {t('sheet.loading')}
        </p>
      )}
      {sheet?.readonly_reason &&
        // The panel already says an away drive is away.
        !(sheet.readonly_reason === 'offline' && away) && (
          <ReadonlyNote reason={sheet.readonly_reason} location={location} />
        )}
      {sheet && facts.length === 0 && (
        <p className="sheet-empty">{t('sheet.empty')}</p>
      )}
      {sheet && facts.length > 0 && (
        <dl className="sheet-rows">
          {facts.map((f) => (
            <div
              key={`${f.field}:${f.qualifier}`}
              className="sheet-row"
              data-field={f.field}
            >
              <SheetField
                field={f}
                editable={editable}
                busy={busy !== null}
                onSave={(v) =>
                  store().setField(generation, entryId, f.field, f.qualifier, v)
                }
                onRevert={() =>
                  store().revertField(generation, entryId, f.field, f.qualifier)
                }
              />
            </div>
          ))}
        </dl>
      )}
      {view && entry && <GameLibraryBlock view={view} entry={entry} />}
      {error && (
        <Alert variant="danger" className="mb-2">
          {t(errorKey(error.code), { detail: error.detail ?? '' })}
        </Alert>
      )}
      {sheet && (
        <SheetNotes
          sheet={sheet}
          editable={editable}
          refreshing={busy === 'refresh'}
          onRefresh={() => void store().refresh(generation, entryId)}
        />
      )}
    </section>
  );
}
