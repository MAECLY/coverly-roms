import { useContext, type JSX } from 'react';

import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { CollectionView } from '@/ipc/collectionTypes';
import type { LibraryView } from '@/ipc/types';
import { collectionName } from '@/lib/collectionName';
import type { Game } from '@/lib/games';

import { ArtThumb } from '../ArtThumb';
import { CollectionGlyph } from './CollectionGlyph';
import { CollectionRowMenu } from './CollectionRowMenu';
import { tileGames } from './collectionGames';
import { acceptsDrop } from './triState';

export interface CollectionTileProps {
  collection: CollectionView;
  view: LibraryView;
  /** Its games in its own sort. */
  games: readonly Game[];
  count: number;
  onOpen(): void;
}

/**
 * One collection in «Ver todas» (§9.3): a 2 × 2 mosaic of its first
 * covers or its chosen cover, its name and count, and its «⋯» menu. An
 * empty manual one invites a drop; an empty smart one says nothing
 * matches.
 */
export function CollectionTile({
  collection: c,
  view,
  games,
  count,
  onOpen,
}: CollectionTileProps): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const name = collectionName(c, t);
  const { cover, mosaic } = tileGames(c, games);
  const system = (g: Game) => view.systems[g.entry.system]?.system_id;
  const empty = count === 0;
  return (
    <div
      className="collection-tile"
      data-collection-drop={c.id}
      data-accepts={acceptsDrop(c) ? 'true' : 'false'}
    >
      <button type="button" className="collection-tile__open" onClick={onOpen}>
        <span
          className="collection-tile__art"
          data-empty={empty ? '' : undefined}
          data-mosaic={!cover && !empty ? '' : undefined}
        >
          {cover ? (
            <ArtThumb
              generation={view.generation}
              entry={cover.entry}
              media="cover"
              systemId={system(cover)}
            />
          ) : empty ? (
            <span className="collection-tile__empty">
              {c.kind === 'smart'
                ? t('collections.noMatch')
                : t('collections.dropHere')}
            </span>
          ) : (
            [0, 1, 2, 3].map((i) => {
              const g = mosaic[i];
              return g ? (
                <ArtThumb
                  key={g.entry.id}
                  generation={view.generation}
                  entry={g.entry}
                  media="cover"
                  systemId={system(g)}
                  placeholder=""
                />
              ) : (
                <span key={i} className="collection-tile__blank" />
              );
            })
          )}
        </span>
        <span className="collection-tile__name">
          <CollectionGlyph collection={c} />
          <span className="truncate" title={name}>
            {name}
          </span>
        </span>
        <span className="collection-tile__count">
          {count === 1
            ? t('collections.countOne')
            : t('collections.count', {
                count: new Intl.NumberFormat(locale).format(count),
              })}
        </span>
      </button>
      <CollectionRowMenu
        collection={c}
        members={games}
        className="collection-tile__menu"
      />
    </div>
  );
}
