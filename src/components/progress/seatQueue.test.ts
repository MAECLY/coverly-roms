import { describe, expect, it } from 'vitest';

import type { Ending, JobProgressEvent } from '@/ipc/types';
import { NO_TALLY } from '@/test/fill';

import { show, stageAfter, TRAIL, type FillStage } from './seatQueue';

const event = (over: Partial<JobProgressEvent> = {}): JobProgressEvent => ({
  job: 1,
  phase: 'gather',
  done: 0,
  total: 100,
  label: '',
  tally: NO_TALLY,
  ...over,
});
const many = (n: number, e: Ending = 'found') => Array<Ending>(n).fill(e);
const after = (...all: JobProgressEvent[]) =>
  all.reduce<FillStage | null>(stageAfter, null)!;

describe('stageAfter', () => {
  it('keeps the last endings of every event', () => {
    const s = after(
      event({ done: 2, landed: ['found', 'nothing'] }),
      event({ done: 3, landed: ['not-searched'], label: 'Moss Harbor' }),
    );
    expect(s.trail).toEqual(['found', 'nothing', 'not-searched']);
    expect(s.label).toBe('Moss Harbor');
    const long = after(event({ done: 500, landed: many(32) }));
    expect(long.trail).toHaveLength(TRAIL);
  });

  it('starts again with another job, the write, or a second pass', () => {
    const seen = event({ done: 9, landed: many(9) });
    for (const next of [
      event({ job: 2, done: 9 }),
      event({ phase: 'apply', done: 9 }),
      event({ done: 0, total: 3 }),
    ])
      expect(after(seen, next).trail).toEqual([]);
  });

  it('stays as it was while a source is waited for', () => {
    const s = after(event({ done: 2, landed: many(2) }));
    const asking = event({ asking: 'libretro', total: 0 });
    expect(stageAfter(s, asking)).toBe(s);
    expect(stageAfter(s, event({ total: 0 }))).toBe(s);
    expect(stageAfter(null, asking)).toBeNull();
  });
});

describe('show', () => {
  const at = (done: number, trail: Ending[], total = 100) =>
    after(event({ done, total, landed: trail }));

  it('draws at once what was over before it opened, and moves nothing', () => {
    const s = show(null, at(40, many(12)), false);
    expect(s.seats).toHaveLength(11);
    expect(s.fresh).toBe(0);
  });

  it('moves what has just ended, three pieces at most', () => {
    const one = show(null, at(4, many(4)), false);
    const next = show(one, at(6, [...many(5), 'nothing']), false);
    expect(next.fresh).toBe(2);
    expect(next.seats.at(-1)).toEqual({ id: 5, ending: 'nothing' });
    const jump = show(next, at(90, many(12, 'not-searched')), false);
    expect(jump.fresh).toBe(3);
    expect(jump.at - next.at).toBe(4);
    expect(jump.seats.slice(-4).map((x) => x.ending)).toEqual(
      many(4, 'not-searched'),
    );
  });

  it('has the same places without motion', () => {
    const from = show(null, at(4, many(4)), true);
    const moving = show(from, at(6, many(6)), false);
    const still = show(from, at(6, many(6)), true);
    expect(still).toEqual({ ...moving, fresh: 0 });
  });

  it('has no place left to wait for at the end, nor without games', () => {
    expect(show(null, at(98, []), false).waiting).toBe(2);
    expect(show(null, at(100, many(4)), false).waiting).toBe(0);
  });
});
