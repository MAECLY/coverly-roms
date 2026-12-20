import { useMemo, type JSX } from 'react';

import { useT } from '@/i18n/useT';
import type { EntryView, LibraryView } from '@/ipc/types';
import { variantsOfName } from '@/lib/variants';
import { usePlayImportStore } from '@/stores/playImportStore';

import { TagChips } from '../tags/TagChips';
import { VariantChips } from '../VariantChips';
import { PlayerSection } from './PlayerSection';
import { useGamePlayer } from './useGamePlayer';

/**
 * What the person keeps about a game (tanda C §8): its tags and variant
 * labels as two rows, then «Jugador». Library mode reads and writes them
 * by the game's stable id; folder mode shows only what the file name
 * says about variants.
 */
export function GameLibraryBlock({
  view,
  entry,
  headingLevel = 4,
}: {
  view: LibraryView;
  entry: EntryView;
  headingLevel?: 3 | 4;
}): JSX.Element | null {
  const t = useT();
  const library = view.library !== null && view.library !== undefined;
  const gameId = library ? (entry.game_id ?? null) : null;
  const state = useGamePlayer(gameId);
  const location = view.locations[entry.location ?? 0];
  const online = !location || location.state === 'online';
  const scanned = useMemo(
    () => ({
      variants: variantsOfName(entry.name),
      source: 'scan' as const,
      others: [],
    }),
    [entry.name],
  );

  if (!library) {
    if (scanned.variants.length === 0) return null;
    return (
      <dl className="sheet-rows game-lib">
        <div className="sheet-row" data-field="variants">
          <dt className="sheet-row__label">{t('variants.title')}</dt>
          <dd className="sheet-row__value">
            <VariantChips view={scanned} editable={false} />
          </dd>
        </div>
      </dl>
    );
  }
  if (gameId === null) return null;
  const editable = online && (state.player?.editable ?? online);
  return (
    <div className="game-lib">
      <dl className="sheet-rows">
        <div className="sheet-row" data-field="tags">
          <dt className="sheet-row__label">{t('tags.title')}</dt>
          <dd className="sheet-row__value">
            <TagChips gameId={gameId} editable={editable} />
          </dd>
        </div>
        {state.variants && (
          <div className="sheet-row" data-field="variants">
            <dt className="sheet-row__label">{t('variants.title')}</dt>
            <dd className="sheet-row__value">
              <VariantChips
                view={state.variants}
                editable={editable}
                busy={state.busy}
                onSet={state.setVariants}
              />
            </dd>
          </div>
        )}
      </dl>
      <PlayerSection
        state={state}
        headingLevel={headingLevel}
        onImport={() => usePlayImportStore.getState().open()}
      />
    </div>
  );
}
