import type { CollectionSortField } from '@/ipc/collectionTypes';
import type { PlayFactsView } from '@/ipc/playerTypes';
import type { EntryView } from '@/ipc/types';

import { compareVersions } from './versions';

export type SortKey =
  | 'library'
  | 'name'
  | 'system'
  | 'size'
  | 'mtime'
  /** Details' Versión column (addon views §8.4): display order only. */
  | 'version'
  /** Details' Contenido column: how much a game holds (updates, DLC,
   *  other revisions, demos). */
  | 'content'
  /** When the library first saw the game (tanda 3.3). */
  | 'added'
  /** The sheet's year; unknown years stay last both ways. */
  | 'year'
  /** A manual collection's own order (its scope only). */
  | 'manual'
  /** Last played (tanda C); never played stays last both ways. */
  | 'lastPlayed'
  /** The person's stars; unrated stays last both ways. */
  | 'rating'
  /** Not played, played, completed. */
  | 'status';
export interface Sort {
  key: SortKey;
  dir: 'asc' | 'desc';
}
export const DEFAULT_SORT: Sort = { key: 'library', dir: 'asc' };

const collator = new Intl.Collator(undefined, {
  sensitivity: 'base',
  numeric: true,
});

/** A sorted copy; ties keep library (scan) order. `contentOf` counts
 *  what a game holds for Contenido (its games know its other revisions
 *  and demos); without it, the entry's updates and DLC. */
export interface SortOptions {
  /** The sheet year of an entry, when known. */
  yearOf?: (e: EntryView) => number | undefined;
  /** Position in the open manual collection (entry id → rank); entries
   * not in it go last in library order. */
  manualOrder?: ReadonlyMap<number, number>;
  /** The player state of an entry, when known (tanda C). */
  playOf?: (e: EntryView) => PlayFactsView | undefined;
}

const STATUS_RANK = { 'not-played': 0, played: 1, completed: 2 } as const;

/** A collection's sort field as a view sort key. */
export function sortKeyOfField(f: CollectionSortField): SortKey {
  return f === 'last-played' ? 'lastPlayed' : f;
}

/** A view sort key as a collection's sort field, when it has one. */
export function fieldOfSortKey(k: SortKey): CollectionSortField | null {
  switch (k) {
    case 'name':
    case 'system':
    case 'year':
    case 'added':
    case 'manual':
      return k;
    case 'lastPlayed':
      return 'last-played';
    default:
      return null;
  }
}

export function sortEntries(
  entries: readonly EntryView[],
  sort: Sort,
  systemNames: readonly string[],
  contentOf: (e: EntryView) => number = (e) => e.children?.length ?? 0,
  opts: SortOptions = {},
): EntryView[] {
  if (sort.key === 'library') {
    return sort.dir === 'asc' ? [...entries] : [...entries].reverse();
  }
  const sign = sort.dir === 'asc' ? 1 : -1;
  if (sort.key === 'version') {
    // A game without a version stays last in both directions.
    const keyed = entries.map((e) => [e, versionKey(e)] as const);
    keyed.sort(
      ([a, ka], [b, kb]) =>
        (ka === undefined ? 1 : 0) - (kb === undefined ? 1 : 0) ||
        sign * compareVersions(ka, kb) ||
        collator.compare(a.name, b.name) ||
        a.id - b.id,
    );
    return keyed.map(([e]) => e);
  }
  if (
    sort.key === 'year' ||
    sort.key === 'manual' ||
    sort.key === 'lastPlayed' ||
    sort.key === 'rating'
  ) {
    // Unknown values stay last in both directions.
    const rank = (e: EntryView): number | undefined =>
      sort.key === 'year'
        ? opts.yearOf?.(e)
        : sort.key === 'lastPlayed'
          ? opts.playOf?.(e)?.last_played
          : sort.key === 'rating'
            ? opts.playOf?.(e)?.rating
            : opts.manualOrder?.get(e.id);
    const keyed = entries.map((e) => [e, rank(e)] as const);
    keyed.sort(
      ([a, ka], [b, kb]) =>
        (ka === undefined ? 1 : 0) - (kb === undefined ? 1 : 0) ||
        (ka !== undefined && kb !== undefined ? sign * (ka - kb) : 0) ||
        (sort.key !== 'manual' ? collator.compare(a.name, b.name) : 0) ||
        a.id - b.id,
    );
    return keyed.map(([e]) => e);
  }
  const compare = (a: EntryView, b: EntryView): number => {
    switch (sort.key) {
      case 'name':
        return collator.compare(a.name, b.name);
      case 'system':
        return (
          collator.compare(
            systemNames[a.system] ?? '',
            systemNames[b.system] ?? '',
          ) || collator.compare(a.name, b.name)
        );
      case 'size':
        return a.size - b.size;
      case 'content':
        return contentOf(a) - contentOf(b);
      case 'added':
        return (a.added ?? 0) - (b.added ?? 0);
      case 'status':
        return (
          STATUS_RANK[opts.playOf?.(a)?.status ?? 'not-played'] -
            STATUS_RANK[opts.playOf?.(b)?.status ?? 'not-played'] ||
          collator.compare(a.name, b.name)
        );
      case 'year':
      case 'manual':
      case 'lastPlayed':
      case 'rating':
        return 0;
      case 'mtime':
      case 'library':
      case 'version':
        return a.mtime - b.mtime;
    }
  };
  return [...entries].sort((a, b) => sign * compare(a, b) || a.id - b.id);
}

/** What the Versión column shows first: the installed version, the
 *  entry's own, or its revision. */
function versionKey(e: EntryView): string | undefined {
  return e.installed ?? e.version ?? e.revision;
}
