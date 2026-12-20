import type { CollectionView, GameFactsView } from '@/ipc/collectionTypes';
import type { LibraryView } from '@/ipc/types';
import { memberIdOf } from '@/lib/collectionOrder';
import type { Game } from '@/lib/games';
import { sortEntries, sortKeyOfField } from '@/lib/sort';

/** `list` (a collection's games) in the collection's own sort. */
export function sortedByCollection(
  c: CollectionView,
  list: readonly Game[],
  view: LibraryView,
  facts: Readonly<Record<string, GameFactsView>>,
): Game[] {
  if (c.sort.field === 'manual') return [...list];
  const byEntry = new Map(list.map((g) => [g.entry.id, g]));
  return sortEntries(
    list.map((g) => g.entry),
    { key: sortKeyOfField(c.sort.field), dir: c.sort.dir },
    view.systems.map((s) => s.name),
    undefined,
    {
      yearOf: (e) => (e.game_id ? facts[e.game_id]?.year : undefined),
      playOf: (e) => (e.game_id ? facts[e.game_id]?.play : undefined),
    },
  ).flatMap((e) => {
    const g = byEntry.get(e.id);
    return g ? [g] : [];
  });
}

/** The games a tile shows: the chosen cover, else the first four. */
export function tileGames(
  c: CollectionView,
  sorted: readonly Game[],
): { cover: Game | null; mosaic: Game[] } {
  if (c.cover_game_id) {
    const one = new Set([c.cover_game_id]);
    const cover = sorted.find((g) => memberIdOf(g, one) !== undefined);
    if (cover) return { cover, mosaic: [] };
  }
  return { cover: null, mosaic: sorted.slice(0, 4) };
}
