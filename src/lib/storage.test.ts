import { describe, expect, it } from 'vitest';

import type { GameStorage, PartSize } from '@/ipc/types';

import {
  filterGames,
  nextSort,
  segments,
  shownParts,
  sortGames,
  type StorageSort,
} from './storage';

const game = (over: Partial<GameStorage>): GameStorage => ({
  id: over.title ?? 'x',
  title: 'x',
  system_id: 'snes',
  root_id: 'a',
  rel_path: 'x',
  kind: 'file',
  bytes: 1,
  parts: [],
  measured: true,
  ...over,
});
const part = (p: PartSize['part'], bytes: number, files = 1): PartSize => ({
  part: p,
  bytes,
  files,
  shared: 0,
});
const names = {
  system: (id: string) => ({ snes: 'Super Nintendo', gba: 'Advance' })[id]!,
  location: (id: string) => id,
};
const titles = (list: GameStorage[], sort: StorageSort) =>
  sortGames(list, sort, names, 'es').map((g) => g.title);

describe('storage helpers', () => {
  it('segments are fractions of the disk that sum to 1', () => {
    expect(
      segments({ games_bytes: 25, disk: { total: 100, free: 50 } }),
    ).toEqual({ games: 0.25, other: 0.25, free: 0.5 });
    // More games than used space (compressed disks): never over the bar.
    const s = segments({ games_bytes: 90, disk: { total: 100, free: 50 } })!;
    expect(s.games + s.other + s.free).toBeCloseTo(1);
    expect(s.other).toBe(0);
    expect(segments({ games_bytes: 1, disk: null })).toBeNull();
    expect(
      segments({ games_bytes: 1, disk: { total: 0, free: 0 } }),
    ).toBeNull();
  });

  it('mods and cheats are one part, empty parts are left out', () => {
    expect(
      shownParts([
        part('base', 5),
        part('dlc', 0),
        part('mods', 2),
        part('cheats', 1, 3),
      ]),
    ).toEqual([part('base', 5), part('mods', 3, 4)]);
  });

  it('sorts by size, title and names, ties by title', () => {
    const list = [
      game({ title: 'Juego 10', bytes: 5 }),
      game({ title: 'juego 2', bytes: 5, system_id: 'gba' }),
      game({ title: 'Ábaco', bytes: 9 }),
    ];
    expect(titles(list, { key: 'size', dir: 'desc' })).toEqual([
      'Ábaco',
      'juego 2',
      'Juego 10',
    ]);
    expect(titles(list, { key: 'title', dir: 'desc' })[0]).toBe('Juego 10');
    expect(titles(list, { key: 'system', dir: 'asc' })[0]).toBe('juego 2');
  });

  it('a header click turns the order, or starts the new one', () => {
    const size: StorageSort = { key: 'size', dir: 'desc' };
    expect(nextSort(size, 'size').dir).toBe('asc');
    expect(nextSort(size, 'title')).toEqual({ key: 'title', dir: 'asc' });
    expect(nextSort({ key: 'title', dir: 'asc' }, 'size')).toEqual(size);
  });

  it('filters by words without accents, system and location', () => {
    const list = [
      game({ title: 'Canción de Hielo' }),
      game({ title: 'Hielo', root_id: 'b' }),
      game({ title: 'Hielo seco', system_id: 'gba' }),
    ];
    const f = { query: '', system: null, location: null };
    expect(filterGames(list, { ...f, query: 'HIELO cancion' })).toHaveLength(1);
    expect(filterGames(list, { ...f, location: 'b' })).toHaveLength(1);
    expect(
      filterGames(list, { ...f, system: 'snes', query: 'hielo' }),
    ).toHaveLength(2);
  });
});
