import { describe, expect, it } from 'vitest';

import { translate } from '@/i18n/core';
import type { DeviceRow, DeviceRows } from '@/ipc/types';

import {
  canDo,
  isRowTicked,
  isTicked,
  NO_TICKS,
  setTicks,
  spaceParts,
  tickAll,
  ticksAfter,
  ticksSince,
  tickCount,
  tickedBring,
  willText,
  type Ticks,
} from './deviceChoice';

const row = (id: string, goes: DeviceRow['goes']) =>
  ({ library: { id }, goes }) as unknown as DeviceRow;
const table = (rows: DeviceRow[], takeable: number) =>
  ({ rows, takeable, stamp: 's' }) as unknown as DeviceRows;

describe('ticks', () => {
  it('the ones that came after the press are left', () => {
    const none = (...ids: string[]) => setTicks(NO_TICKS, ids, true);
    const left = (now: Ticks, then: Ticks) => ticksSince(now, then);
    expect([...left(none('a', 'b'), none('a')).ids]).toEqual(['b']);
    const all = setTicks(tickAll(table([], 3)), ['a'], false);
    // Of a whole filter, the one that was left out and is ticked again.
    expect(left(setTicks(all, ['a'], true), all)).toEqual({
      all: null,
      ids: new Set(['a']),
    });
    expect(tickCount(left(setTicks(all, ['b'], false), all))).toBe(0);
    // All of them after one: that one went already.
    expect([...left(tickAll(table([], 3)), none('a')).ids]).toEqual(['a']);
  });

  it('after one of them, the ones that are not ticked go on so', () => {
    const held = { ...row('h', 'no'), will: 'held' } as DeviceRow;
    const before = table([row('a', 'no'), row('b', 'no'), held], 5);
    const all = setTicks(tickAll(before), ['a'], false);
    // The one that was left out went: it is no longer of the filter.
    const gone = table([row('b', 'no'), held], 4);
    expect(tickCount(ticksAfter(all, before, gone))).toBe(4);
    // A removed one was not ticked, and still is not.
    const back = table([row('a', 'no'), row('b', 'no'), row('h', 'no')], 6);
    const next = ticksAfter(all, before, back);
    expect([tickCount(next), [...next.ids]]).toEqual([4, ['a', 'h']]);
    expect(ticksAfter(tickAll(before), before, table([], 0))).toBe(NO_TICKS);
  });

  it('of a filter, the ones that are taken off are kept apart', () => {
    let t = tickAll(table([], 3));
    expect([tickCount(t), isTicked(t, 'far')]).toEqual([3, true]);
    t = setTicks(t, ['a', 'b'], false);
    expect([tickCount(t), isTicked(t, 'a')]).toEqual([1, false]);
    t = setTicks(t, ['a'], true);
    expect([tickCount(t), isTicked(t, 'a')]).toEqual([2, true]);
    expect(setTicks(t, ['a', 'c'], false)).toBe(NO_TICKS);
  });

  it('say what can be done with them', () => {
    const rows = table([row('a', 'picked'), row('b', 'as-is')], 9);
    const some = (...ids: string[]) => setTicks(NO_TICKS, ids, true);
    expect(canDo(some('a'), rows)).toEqual({ take: false, stop: true });
    expect(canDo(some('b'), rows)).toEqual({ take: true, stop: false });
    // Of the pages that were not read nothing is known.
    expect(canDo(tickAll(rows), rows)).toEqual({ take: true, stop: true });
  });
});

it('what a filter brings leaves out the ones that were taken off', () => {
  const item = { part: 'dlc', fit: { kind: 'extract-first' } };
  const one = (id: string, alone = false) =>
    ({
      ...row(id, 'no'),
      alone,
      brings: { updates: 2, dlc: 1, mods: 0 },
      stays: [item],
      all_updates: true,
    }) as unknown as DeviceRow;
  const rows = {
    ...table([one('a'), one('b'), one('u', true)], 9),
    brings: { updates: 20, dlc: 10, mods: 0 },
    stays: { 'extract-first': { updates: 0, dlc: 9, mods: 0 } },
    all_updates: 9,
  } as unknown as DeviceRows;
  const all = tickAll(rows);
  expect(tickedBring(setTicks(all, ['a'], false), rows)).toEqual({
    brings: { updates: 18, dlc: 9, mods: 0 },
    stays: { 'extract-first': { updates: 0, dlc: 8, mods: 0 } },
    all_updates: 8,
  });
  // What the core said is not changed.
  expect(rows.brings.updates).toBe(20);
  expect(tickedBring(setTicks(NO_TICKS, ['b'], true), rows)).toEqual({
    brings: { updates: 2, dlc: 1, mods: 0 },
    stays: { 'extract-first': { updates: 0, dlc: 1, mods: 0 } },
    all_updates: 1,
  });
  // An update without its game is not in it.
  expect(rows.rows.map((r) => isRowTicked(all, r))).toEqual([
    true,
    true,
    false,
  ]);
});

it('the bar never goes past its end', () => {
  const space = {
    adds: 90,
    art: 5,
    free: 40,
    total: 100,
  } as unknown as DeviceRows['space'];
  const parts = spaceParts(space)!;
  expect(parts.used + parts.adds).toBeCloseTo(1);
  expect(spaceParts({ ...space, free: null })).toBeNull();
});

it('a game that stays as it was says only the mods that it gets', () => {
  const missing = ['updates', 'dlc', 'mods'].map((part) => ({ part }));
  const of = (will: DeviceRow['will'], goes: DeviceRow['goes'] = 'as-is') =>
    willText(
      (k, v) => translate('es', k, v),
      { ...row('a', goes), will, missing, instead: null } as DeviceRow,
      'es',
    );
  expect(of('complete')).toMatch(/1 mod/);
  expect(of('complete')).not.toMatch(/DLC/);
  expect(of('complete', 'picked')).toMatch(/1 actualización, 1 DLC y 1 mod/);
});
