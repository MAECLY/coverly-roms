import { useMemo } from 'react';

import type { CollectionView } from '@/ipc/collectionTypes';
import { moveMembers, stepMembers } from '@/lib/collectionOrder';
import type { SortKey } from '@/lib/sort';
import type { Membership } from '@/stores/collectionsStore';

import { useCollectionActions } from './useCollectionActions';

/**
 * Moving games by hand in an open manual collection sorted «Manual»
 * (§9.4): drop a game on another, or Alt+arrows. Nothing elsewhere.
 */
export function useManualReorder(
  c: CollectionView | undefined,
  membership: Membership,
  sortKey: SortKey,
):
  | {
      onReorder(
        ids: number[],
        target: { entryId: number; after: boolean },
      ): void;
      onStep(ids: number[], dir: -1 | 1): void;
    }
  | undefined {
  const actions = useCollectionActions();
  return useMemo(() => {
    if (!c || c.kind !== 'manual' || sortKey !== 'manual') return undefined;
    const list = membership.games.get(c.id) ?? [];
    return {
      onReorder(ids, target) {
        const next = moveMembers(
          c,
          list,
          new Set(ids),
          target.entryId,
          target.after,
        );
        if (next) void actions.order(c.id, next);
      },
      onStep(ids, dir) {
        const next = stepMembers(c, list, new Set(ids), dir);
        if (next) void actions.order(c.id, next);
      },
    };
  }, [c, membership, sortKey, actions]);
}
