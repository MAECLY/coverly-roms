// «Almacenamiento» (storage spec §7): pure pieces of the screen.
import type {
  GameStorage,
  LocationStorage,
  PartSize,
  StoragePart,
} from '@/ipc/types';
import { STORAGE_PARTS } from '@/ipc/types';

export interface Segments {
  games: number;
  other: number;
  free: number;
}

/** What each part of the disk's bar takes, as fractions that sum to 1;
 * null when the disk's size is unknown. */
export function segments(
  loc: Pick<LocationStorage, 'disk' | 'games_bytes'>,
): Segments | null {
  const total = loc.disk?.total ?? 0;
  if (!loc.disk || total <= 0) return null;
  const free = Math.min(1, Math.max(0, loc.disk.free / total));
  const games = Math.min(1 - free, Math.max(0, loc.games_bytes / total));
  return { games, other: Math.max(0, 1 - free - games), free };
}

/** The other files on the disk, when it can be told. */
export function otherBytes(loc: LocationStorage): number | null {
  if (loc.other_bytes !== null) return loc.other_bytes;
  return loc.disk
    ? Math.max(0, loc.disk.total - loc.disk.free - loc.games_bytes)
    : null;
}

/** A part as the screen names it: mods and cheats are one line. */
export type ShownPart = Exclude<StoragePart, 'cheats'>;
export const SHOWN_PARTS = STORAGE_PARTS.filter(
  (p): p is ShownPart => p !== 'cheats',
);
export type ShownPartSize = Omit<PartSize, 'part'> & { part: ShownPart };

/** The parts with something in them, in order, mods with cheats. */
export function shownParts(parts: readonly PartSize[]): ShownPartSize[] {
  return SHOWN_PARTS.flatMap((part): ShownPartSize[] => {
    const own = parts.filter(
      (p) => p.part === part || (part === 'mods' && p.part === 'cheats'),
    );
    const sum = own.reduce<ShownPartSize>(
      (s, p) => ({
        part,
        bytes: s.bytes + p.bytes,
        files: s.files + p.files,
        shared: s.shared + p.shared,
      }),
      { part, bytes: 0, files: 0, shared: 0 },
    );
    return sum.bytes > 0 ? [sum] : [];
  });
}

export type StorageSortKey = 'title' | 'system' | 'location' | 'size';
export interface StorageSort {
  key: StorageSortKey;
  dir: 'asc' | 'desc';
}
export const DEFAULT_STORAGE_SORT: StorageSort = { key: 'size', dir: 'desc' };

/** The next sort after a click on `key`: sizes start with the biggest. */
export function nextSort(sort: StorageSort, key: StorageSortKey): StorageSort {
  if (sort.key === key)
    return { key, dir: sort.dir === 'asc' ? 'desc' : 'asc' };
  return { key, dir: key === 'size' ? 'desc' : 'asc' };
}

export interface StorageFilter {
  query: string;
  system: string | null;
  location: string | null;
}

/** What a query and a title are compared by: no case, no accents. */
export function fold(text: string): string {
  return text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();
}

export function filterGames(
  games: readonly GameStorage[],
  f: StorageFilter,
): GameStorage[] {
  const words = fold(f.query).split(/\s+/).filter(Boolean);
  return games.filter((g) => {
    if (f.system !== null && g.system_id !== f.system) return false;
    if (f.location !== null && g.root_id !== f.location) return false;
    if (words.length === 0) return true;
    const title = fold(g.title);
    return words.every((w) => title.includes(w));
  });
}

export interface StorageNames {
  system(id: string): string;
  location(id: string): string;
}

/** `games` in order; ties by title, so the list never jumps. */
export function sortGames(
  games: readonly GameStorage[],
  sort: StorageSort,
  names: StorageNames,
  locale: string,
): GameStorage[] {
  const { compare } = new Intl.Collator(locale, {
    sensitivity: 'base',
    numeric: true,
  });
  // Systems and locations are few: compare their place, not their names.
  const rank = (ids: string[], name: (id: string) => string) =>
    new Map(
      [...new Set(ids)]
        .sort((a, b) => compare(name(a), name(b)))
        .map((id, i) => [id, i]),
    );
  const systems =
    sort.key === 'system'
      ? rank(
          games.map((g) => g.system_id),
          names.system,
        )
      : null;
  const places =
    sort.key === 'location'
      ? rank(
          games.map((g) => g.root_id),
          names.location,
        )
      : null;
  const sign = sort.dir === 'asc' ? 1 : -1;
  const main = (a: GameStorage, b: GameStorage) => {
    if (systems) return systems.get(a.system_id)! - systems.get(b.system_id)!;
    if (places) return places.get(a.root_id)! - places.get(b.root_id)!;
    return sort.key === 'size' ? a.bytes - b.bytes : compare(a.title, b.title);
  };
  return [...games].sort(
    (a, b) =>
      sign * main(a, b) || compare(a.title, b.title) || (a.id < b.id ? -1 : 1),
  );
}

/** The label of a counted noun: `{key}One` for exactly one. */
export function counted(
  t: (key: string, vars?: Record<string, string | number>) => string,
  key: string,
  n: number,
  locale: string,
  vars: Record<string, string | number> = {},
): string {
  return n === 1
    ? t(`${key}One`, vars)
    : t(key, { ...vars, n: new Intl.NumberFormat(locale).format(n) });
}

const HEAD = 28;
const LINE = 26;
const FOOT = 48;

/** The height of an opened row's breakdown: the list is virtual, so it is
 * worked out instead of measured. */
export function breakdownHeight(game: GameStorage): number {
  if (!game.measured) return LINE + FOOT;
  const parts = shownParts(game.parts);
  const shared = parts.filter((p) => p.shared > 0).length;
  return HEAD + (parts.length + shared) * LINE + FOOT;
}

/** «PS3, PS4 y Switch», sorted by name. */
export function nameList(names: readonly string[], locale: string): string {
  const sorted = [...names].sort((a, b) => a.localeCompare(b, locale));
  return new Intl.ListFormat(locale, { type: 'conjunction' }).format(sorted);
}
