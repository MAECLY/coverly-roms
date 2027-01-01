import { describe, expect, it } from 'vitest';

import type { LibraryImage } from '@/ipc/imageTypes';
import type { EntryView } from '@/ipc/types';

import {
  GAP,
  NO_FILTERS,
  UNKNOWN,
  countBy,
  dayOf,
  filterImages,
  gameColumns,
  gameRows,
  groupImages,
  wallRows,
  withGames,
  type ImageFilters,
} from './images';

const es = new Intl.Collator('es', { numeric: true, sensitivity: 'base' });
const at = (iso: string) => new Date(iso).getTime() / 1000;
const entry = (id: number, system = 0) => ({ id, system }) as EntryView;
const TITLES = ['Zelda', 'Pokémon Azul', 'Advance Wars'];
const title = (e: EntryView) => TITLES[e.id]!;

const list: LibraryImage[] = [
  // prettier-ignore
  { entry: 0, slot: 'cover', mine: true, source: 'libretro', added_at: at('2026-12-26T10:00'), width: 700, height: 1000 },
  // prettier-ignore
  { entry: 0, slot: 'logo', mine: true, source: 'steamgriddb', added_at: at('2026-12-26T23:30'), width: 800, height: 200 },
  // prettier-ignore
  { entry: 1, slot: 'cover', mine: true, source: 'upload', added_at: at('2026-12-25T10:00'), width: 500, height: 500 },
  { entry: 2, slot: 'cover', mine: false },
  // Not in the library any more.
  { entry: 9, slot: 'cover', mine: true },
];
const images = withGames(list, [entry(0), entry(1, 1), entry(2, 1)], title);
const mine: ImageFilters = { ...NO_FILTERS, scope: 'mine' };
const all: ImageFilters = { ...NO_FILTERS, scope: 'all' };
const keys = (x: readonly { key: string }[]) => x.map((i) => i.key);

describe('the images of the library', () => {
  it('take their game, and a shape when their size is not known', () => {
    expect(keys(images)).toEqual(['0:cover', '0:logo', '1:cover', '2:cover']);
    expect(images[0]!.ratio).toBeCloseTo(0.7);
    expect(images[3]!.ratio).toBeCloseTo(0.7);
  });

  it('are the user’s, or every one, and pass every filter', () => {
    expect(keys(filterImages(images, mine))).toEqual([
      '0:cover',
      '0:logo',
      '1:cover',
    ]);
    expect(filterImages(images, all)).toHaveLength(4);
    // Without accents and by words in any order.
    expect(
      keys(filterImages(images, { ...all, search: 'azul POKEMON' })),
    ).toEqual(['1:cover']);
    expect(keys(filterImages(images, { ...all, source: UNKNOWN }))).toEqual([
      '2:cover',
    ]);
    expect(
      keys(filterImages(images, { ...all, slot: 'cover', system: 1 })),
    ).toEqual(['1:cover', '2:cover']);
  });

  it('are counted by a filter with the others as they are', () => {
    const f: ImageFilters = { ...all, slot: 'logo', system: 0 };
    expect([...countBy(images, f, 'slot', (i) => i.slot)]).toEqual([
      ['cover', 1],
      ['logo', 1],
    ]);
    expect([...countBy(images, f, 'system', (i) => i.system)]).toEqual([
      [0, 1],
    ]);
  });
});

describe('the groups', () => {
  it('by day: the newest first, those without a date at the end', () => {
    const g = groupImages(images, 'day', es);
    expect(g.map((x) => [x.day, keys(x.images)])).toEqual([
      [dayOf(at('2026-12-26T00:00')), ['0:logo', '0:cover']],
      [dayOf(at('2026-12-25T12:00')), ['1:cover']],
      [null, ['2:cover']],
    ]);
  });

  it('by game in order of title, by type in the usual order', () => {
    expect(groupImages(images, 'game', es).map((x) => x.title)).toEqual([
      'Advance Wars',
      'Pokémon Azul',
      'Zelda',
    ]);
    expect(groupImages(images, 'type', es).map((x) => x.slot)).toEqual([
      'cover',
      'logo',
    ]);
    expect(groupImages([], 'none', es)).toEqual([]);
  });
});

describe('the rows of the wall', () => {
  const many = withGames(
    Array.from({ length: 23 }, (_, i) => ({
      entry: 0,
      slot: 'cover' as const,
      mine: true,
      width: 500 + (i % 3) * 250,
      height: 1000,
    })),
    [entry(0)],
    title,
  );
  const rows = wallRows(groupImages(many, 'none', es), 900, 150, false);
  const wide = (r: (typeof rows)[number]) =>
    r.kind === 'tiles'
      ? r.tiles.reduce((s, x) => s + x.width, GAP * (r.tiles.length - 1))
      : 0;

  it('fill the width and never pass it, with every image once', () => {
    for (const r of rows) expect(wide(r)).toBeLessThanOrEqual(900);
    for (const r of rows.slice(0, -1)) {
      expect(wide(r)).toBeGreaterThan(900 - 12);
      expect(r.height).toBeLessThanOrEqual(150);
    }
    const n = rows.reduce(
      (s, r) => s + (r.kind === 'tiles' ? r.tiles.length : 0),
      0,
    );
    expect(n).toBe(23);
  });

  it('leave a short last row at its size', () => {
    const [head, row] = wallRows(
      groupImages(images.slice(0, 1), 'day', es),
      900,
      150,
      true,
    );
    expect(head).toMatchObject({ kind: 'head' });
    expect(row).toMatchObject({ height: 150, tiles: [{ width: 105 }] });
  });

  it('are nothing without room', () => {
    expect(wallRows(groupImages(images, 'day', es), 0, 150, true)).toEqual([]);
  });

  it('take 5000 images in a moment', () => {
    const lots = Array.from({ length: 5000 }, (_, i) => ({
      ...images[i % 3]!,
      key: String(i),
      added_at: 1_700_000_000 + i * 900,
    }));
    const t = performance.now();
    wallRows(groupImages(lots, 'day', es), 1100, 150, true);
    // Far under a second even on a loaded machine; measured in the PR.
    expect(performance.now() - t).toBeLessThan(1000);
  });
});

describe('by game', () => {
  it('a row per game with what passes, a column per type', () => {
    const rows = gameRows(filterImages(images, mine), es);
    expect(rows.map((r) => [r.title, [...r.images.keys()]])).toEqual([
      ['Pokémon Azul', ['cover']],
      ['Zelda', ['cover', 'logo']],
    ]);
    expect(gameColumns(images, ['cover', 'screenshot'], null)).toEqual([
      'cover',
      'logo',
      'screenshot',
    ]);
    expect(gameColumns(images, ['cover'], 'logo')).toEqual(['logo']);
  });
});
