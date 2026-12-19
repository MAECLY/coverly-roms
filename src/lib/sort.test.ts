import { describe, expect, it } from 'vitest';

import type { EntryView } from '@/ipc/types';

import { sortEntries } from './sort';

const e = (
  id: number,
  name: string,
  system: number,
  size: number,
  mtime: number,
) => ({ id, name, system, size, mtime }) as EntryView;
const list = [e(0, 'b10', 1, 30, 1), e(1, 'B2', 0, 10, 3), e(2, 'a', 1, 20, 2)];
const names = ['Super Nintendo', 'Game Boy'];
const ids = (xs: EntryView[]) => xs.map((x) => x.id);

describe('sortEntries', () => {
  it('keeps library order by default', () => {
    expect(
      ids(sortEntries(list, { key: 'library', dir: 'asc' }, names)),
    ).toEqual([0, 1, 2]);
  });
  it('sorts names naturally and case-insensitively', () => {
    expect(ids(sortEntries(list, { key: 'name', dir: 'asc' }, names))).toEqual([
      2, 1, 0,
    ]);
  });
  it('sorts by system name, size and date, both directions', () => {
    expect(
      ids(sortEntries(list, { key: 'system', dir: 'asc' }, names)),
    ).toEqual([2, 0, 1]);
    expect(ids(sortEntries(list, { key: 'size', dir: 'desc' }, names))).toEqual(
      [0, 2, 1],
    );
    expect(
      ids(sortEntries(list, { key: 'mtime', dir: 'desc' }, names)),
    ).toEqual([1, 2, 0]);
  });
  it('never mutates its input', () => {
    sortEntries(list, { key: 'name', dir: 'asc' }, names);
    expect(ids(list)).toEqual([0, 1, 2]);
  });
});

describe('sortEntries by Versión and Contenido (addon views §8.4)', () => {
  const v = (id: number, over: Partial<EntryView>): EntryView => ({
    ...e(id, `g${id}`, 0, 1, 1),
    ...over,
  });
  const child = (index: number) => ({
    index,
    rel_path: `x/${index}`,
    name: `c${index}`,
    role: 'dlc' as const,
    size: 1,
    mtime: 0,
    art: { icon: false, banner: false },
  });

  it('orders versions naturally, a game without one last', () => {
    const list = [
      v(0, { installed: '1.0.10' }),
      v(1, {}),
      v(2, { installed: '1.0.2' }),
      v(3, { revision: 'Rev 1' }),
    ];
    expect(
      ids(sortEntries(list, { key: 'version', dir: 'asc' }, names)),
    ).toEqual([2, 0, 3, 1]);
  });

  it('orders by how many updates and DLC a game holds', () => {
    const list = [
      v(0, { children: [child(0), child(1)] }),
      v(1, {}),
      v(2, { children: [child(0)] }),
    ];
    expect(
      ids(sortEntries(list, { key: 'content', dir: 'desc' }, names)),
    ).toEqual([0, 2, 1]);
  });

  it('orders by what the Contenido cell counts, when told', () => {
    // A retro game with two revisions and a game with a demo hold
    // content the entry's children do not show.
    const list = [v(0, {}), v(1, { children: [child(0)] }), v(2, {}), v(3, {})];
    const held = new Map([
      [1, 1],
      [2, 3],
      [3, 2],
    ]);
    expect(
      ids(
        sortEntries(
          list,
          { key: 'content', dir: 'desc' },
          names,
          (e) => held.get(e.id) ?? 0,
        ),
      ),
    ).toEqual([2, 3, 1, 0]);
  });
});

describe('collection sorts (tanda 3.3)', () => {
  it('sorts_by_added_year_manual', () => {
    const a = { ...e(0, 'a', 0, 1, 1), added: 300 } as EntryView;
    const b = { ...e(1, 'b', 0, 1, 1), added: 100 } as EntryView;
    const c = { ...e(2, 'c', 0, 1, 1), added: 200 } as EntryView;
    expect(
      ids(sortEntries([a, b, c], { key: 'added', dir: 'desc' }, names)),
    ).toEqual([0, 2, 1]);
    const years = new Map([
      [0, 1995],
      [2, 1990],
    ]);
    const yearOf = (x: EntryView) => years.get(x.id);
    // Unknown years stay last both ways.
    expect(
      ids(
        sortEntries([a, b, c], { key: 'year', dir: 'asc' }, names, undefined, {
          yearOf,
        }),
      ),
    ).toEqual([2, 0, 1]);
    expect(
      ids(
        sortEntries([a, b, c], { key: 'year', dir: 'desc' }, names, undefined, {
          yearOf,
        }),
      ),
    ).toEqual([0, 2, 1]);
    const manualOrder = new Map([
      [2, 0],
      [0, 1],
    ]);
    expect(
      ids(
        sortEntries(
          [a, b, c],
          { key: 'manual', dir: 'asc' },
          names,
          undefined,
          {
            manualOrder,
          },
        ),
      ),
    ).toEqual([2, 0, 1]);
  });
});
