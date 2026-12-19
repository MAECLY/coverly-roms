import type { CollectionView } from '@/ipc/collectionTypes';
import type { Game } from '@/lib/games';
import type { Membership } from '@/stores/collectionsStore';

export type TriState = 'all' | 'some' | 'none';

/** Whether every, some or none of `games` is in collection `id`. */
export function triState(
  m: Membership,
  id: string,
  games: readonly Game[],
): TriState {
  const members = m.members.get(id);
  if (!members || games.length === 0) return 'none';
  const n = games.filter((g) => members.has(g.entry.id)).length;
  return n === 0 ? 'none' : n === games.length ? 'all' : 'some';
}

/** Whether games can be dropped on `c` (K19): manual ones and Favoritos. */
export function acceptsDrop(c: CollectionView): boolean {
  return c.kind === 'manual' || c.system_key === 'favorites';
}
