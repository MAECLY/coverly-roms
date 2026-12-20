/**
 * The Vitrina's shelves (tanda 3.3 K14, K15): which games each shows, in
 * its own sort, as sections Estantes can draw, and the hero.
 */
import type {
  CollectionView,
  ShelfInput,
  ShelfView,
} from '@/ipc/collectionTypes';
import type { PlayFactsView } from '@/ipc/playerTypes';
import type { EntryView, LibraryView } from '@/ipc/types';
import type { Membership } from '@/stores/collectionsStore';

import { artMark } from './artMarks';
import type { Section } from './grouping';
import { continuePlaying, firstScanEnd, isRecent } from './scope';
import { sortEntries, sortKeyOfField } from './sort';

export const BUILTIN = [
  'continue',
  'recent',
  'favorites',
  'missing-cover',
] as const;
export type Builtin = (typeof BUILTIN)[number];

export interface BuiltShelf {
  shelf: ShelfView;
  section: Section;
  entries: EntryView[];
  collection?: CollectionView;
}

export const present = (e: EntryView, media: 'background' | 'logo') => {
  const m = artMark(e, media);
  return m === 'present' || m === 'kept';
};

/** The section key a shelf's «Ver todo» understands (`seeAllTarget`). */
function sectionKey(sh: ShelfView, favoritesId: string | undefined): string {
  if (sh.key === 'recent') return 'recent';
  if (sh.key === 'continue') return 'continue';
  if (sh.key === 'missing-cover') return 'art:missingCover';
  if (sh.key === 'favorites') return `collection:${favoritesId ?? ''}`;
  return `collection:${sh.collection_id ?? sh.key.slice(2)}`;
}

/**
 * Builds the Vitrina's shelves (K15): «Seguir jugando» (played, not
 * completed; gone when none, tanda C C18), «Añadidos recientemente» (the
 * last 30 days, after the library's first scan), Favoritos, «Sin portada»
 * (online games; gone when none), and each pinned collection, each in its
 * own sort. Hidden games never reach here (the caller leaves them out).
 */
export function buildShelves(
  shelves: readonly ShelfView[],
  collections: readonly CollectionView[],
  entries: readonly EntryView[],
  view: LibraryView,
  membership: Membership,
  now: number,
  yearOf: (e: EntryView) => number | undefined,
  label: (sh: ShelfView, c: CollectionView | undefined) => string,
  playOf: (e: EntryView) => PlayFactsView | undefined = () => undefined,
): BuiltShelf[] {
  const favorites = collections.find((c) => c.system_key === 'favorites');
  const names = view.systems.map((s) => s.name);
  const out: BuiltShelf[] = [];
  let start = 0;
  const unique = [...new Map(entries.map((e) => [e.id, e])).values()];
  // The whole library, hidden games included, dates its first scan.
  const firstScan = firstScanEnd(view.entries);
  for (const sh of [...shelves].sort((a, b) => a.position - b.position)) {
    const collection =
      sh.key === 'favorites'
        ? favorites
        : sh.key.startsWith('c:')
          ? collections.find((c) => `c:${c.id}` === sh.key)
          : undefined;
    if (sh.key.startsWith('c:') && !collection) continue;
    let picked: EntryView[];
    if (sh.key === 'continue')
      picked = unique.filter((e) => continuePlaying(playOf(e)));
    else if (sh.key === 'recent')
      picked = unique.filter((e) => isRecent(e, now, firstScan));
    else if (sh.key === 'missing-cover')
      picked = unique.filter(
        (e) =>
          e.art.cover === 'missing' &&
          (view.locations[e.location ?? 0]?.state ?? 'online') === 'online',
      );
    else {
      const members = collection
        ? membership.members.get(collection.id)
        : undefined;
      picked = members ? unique.filter((e) => members.has(e.id)) : [];
    }
    if (
      (sh.key === 'missing-cover' || sh.key === 'continue') &&
      picked.length === 0
    )
      continue;
    const manualOrder =
      sh.sort.field === 'manual' && collection
        ? new Map(
            (membership.games.get(collection.id) ?? []).flatMap((g, i) =>
              (g.revisions.length > 0 ? g.revisions : [g.entry]).map(
                (e) => [e.id, i] as [number, number],
              ),
            ),
          )
        : undefined;
    const sorted = sortEntries(
      picked,
      { key: sortKeyOfField(sh.sort.field), dir: sh.sort.dir },
      names,
      undefined,
      { yearOf, playOf, ...(manualOrder ? { manualOrder } : {}) },
    );
    out.push({
      shelf: sh,
      ...(collection ? { collection } : {}),
      entries: sorted,
      section: {
        key: sectionKey(sh, favorites?.id),
        label: label(sh, collection),
        start,
        count: sorted.length,
      },
    });
    start += sorted.length;
  }
  return out;
}

/** The shelves as Rust takes them back. */
export function inputs(list: readonly ShelfView[]): ShelfInput[] {
  return list.map((sh) => ({
    key: sh.key,
    ...(sh.collection_id ? { collection_id: sh.collection_id } : {}),
    sort: sh.sort,
  }));
}

/** The newest game of the first shelf that has a background, if any. */
export function heroOf(built: readonly BuiltShelf[]): EntryView | null {
  for (const b of built) {
    const withBg = b.entries.filter((e) => present(e, 'background'));
    if (withBg.length === 0) continue;
    return withBg.reduce((a, e) => ((e.added ?? 0) > (a.added ?? 0) ? e : a));
  }
  return null;
}
