import { describe, expect, it } from 'vitest';

import type { DeviceRow, DeviceRows } from '@/ipc/types';

import {
  canDo,
  isTicked,
  NO_TICKS,
  setTicks,
  spaceParts,
  tickAll,
  tickCount,
} from './deviceChoice';

const row = (id: string, goes: DeviceRow['goes']) =>
  ({ library: { id }, goes }) as unknown as DeviceRow;
const table = (rows: DeviceRow[], takeable: number) =>
  ({ rows, takeable, stamp: 's' }) as unknown as DeviceRows;

describe('ticks', () => {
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
