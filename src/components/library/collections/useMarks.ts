import { useMemo } from 'react';

import type { LibraryView } from '@/ipc/types';
import type { Game } from '@/lib/games';
import { isFavoriteGame, type Membership } from '@/stores/collectionsStore';

import type { CollectionMarks } from './marks';
import { useCollectionActions } from './useCollectionActions';

/** The marks every view and the panel read (library mode only). */
export function useMarks(
  view: LibraryView | null,
  byEntry: ReadonlyMap<number, Game>,
  membership: Membership,
): CollectionMarks | null {
  const actions = useCollectionActions();
  return useMemo<CollectionMarks | null>(() => {
    if (!view?.library) return null;
    const offlineOf = (entryId: number): string | null => {
      const e = view.entries[entryId];
      const loc = e ? view.locations[e.location ?? 0] : undefined;
      return loc && loc.state !== 'online' ? loc.label : null;
    };
    return {
      isFavorite: (id) => {
        const g = byEntry.get(id);
        return g ? isFavoriteGame(membership, g) : false;
      },
      isHidden: (id) => membership.hiddenEntries.has(id),
      offlineOf,
      toggleFavorite: (id) => {
        const g = byEntry.get(id);
        if (g) void actions.toggleFavorite([g], membership);
      },
    };
  }, [view, byEntry, membership, actions]);
}
