import { describe, expect, it } from 'vitest';

import type { EntryView } from '@/ipc/types';

import {
  dateBucket,
  inScope,
  resolveScope,
  sameScope,
  firstScanEnd,
  FIRST_SCAN_GRACE,
} from './scope';

const DAY = 86_400;
const NOW = 1_000_000_000;
const e = (dir: string, system = 0, mtime = NOW) =>
  ({ dir, system, mtime }) as EntryView;

describe('scopes', () => {
  it('buckets dates by age', () => {
    expect(dateBucket(NOW - DAY, NOW)).toBe('week');
    expect(dateBucket(NOW + DAY, NOW)).toBe('week');
    expect(dateBucket(NOW - 10 * DAY, NOW)).toBe('month');
    expect(dateBucket(NOW - 100 * DAY, NOW)).toBe('year');
    expect(dateBucket(NOW - 400 * DAY, NOW)).toBe('older');
  });

  it('matches folders by path prefix on whole segments', () => {
    const folder = { kind: 'folder', path: 'ROMS/SFC' } as const;
    expect(inScope(e('ROMS/SFC'), folder, NOW)).toBe(true);
    expect(inScope(e('ROMS/SFC/Hacks'), folder, NOW)).toBe(true);
    expect(inScope(e('ROMS/SFC2'), folder, NOW)).toBe(false);
    expect(inScope(e('anything'), { kind: 'folder', path: '' }, NOW)).toBe(
      true,
    );
  });

  it('matches systems, dates and all', () => {
    expect(inScope(e('x', 2), { kind: 'system', system: 2 }, NOW)).toBe(true);
    expect(inScope(e('x', 1), { kind: 'system', system: 2 }, NOW)).toBe(false);
    expect(
      inScope(
        e('x', 0, NOW - 400 * DAY),
        { kind: 'date', bucket: 'older' },
        NOW,
      ),
    ).toBe(true);
    expect(inScope(e('x'), { kind: 'all' }, NOW)).toBe(true);
    expect(
      sameScope({ kind: 'system', system: 1 }, { kind: 'system', system: 1 }),
    ).toBe(true);
    expect(sameScope({ kind: 'system', system: 1 }, { kind: 'all' })).toBe(
      false,
    );
  });

  it('the orphans scope lists only add-ons without their game', () => {
    const orphans = { kind: 'orphans' } as const;
    const lone = { ...e('SWITCH/x'), orphan: 'update' } as EntryView;
    expect(inScope(lone, orphans, NOW)).toBe(true);
    expect(inScope(e('SWITCH/x'), orphans, NOW)).toBe(false);
  });

  it('falls back to all when the last orphan disappears', () => {
    const orphans = { kind: 'orphans' } as const;
    expect(resolveScope(orphans, 2)).toBe(orphans);
    expect(resolveScope(orphans, 0)).toEqual({ kind: 'all' });
    const system = { kind: 'system', system: 1 } as const;
    expect(resolveScope(system, 0)).toBe(system);
  });
});

describe('location scopes (library A.2 D46)', () => {
  const at = (dir: string, location: number) =>
    ({ dir, system: 0, mtime: NOW, location }) as EntryView;

  it('a location scope keeps that location only', () => {
    const scope = { kind: 'location', location: 1 } as const;
    expect(inScope(at('PS4', 1), scope, NOW)).toBe(true);
    expect(inScope(at('PS4', 0), scope, NOW)).toBe(false);
    expect(inScope(e('PS4'), { kind: 'location', location: 0 }, NOW)).toBe(
      true,
    );
  });

  it('a folder pinned to a location ignores the same folder elsewhere', () => {
    const scope = { kind: 'folder', path: 'PS4/Game', location: 0 } as const;
    expect(inScope(at('PS4/Game', 0), scope, NOW)).toBe(true);
    expect(inScope(at('PS4/Game', 1), scope, NOW)).toBe(false);
  });
});

describe('collection scopes (tanda 3.3)', () => {
  it('a collection scope reads its members', () => {
    const entry = { ...e('x'), id: 4 } as EntryView;
    const members = (id: string) => (id === 'c-1' ? new Set([4]) : undefined);
    expect(
      inScope(entry, { kind: 'collection', id: 'c-1' }, NOW, members),
    ).toBe(true);
    expect(
      inScope(entry, { kind: 'collection', id: 'c-2' }, NOW, members),
    ).toBe(false);
    expect(inScope(entry, { kind: 'collection', id: 'c-1' }, NOW)).toBe(false);
  });

  it('recent is thirty days of «added»', () => {
    const at = (added?: number) => ({ ...e('x'), added }) as EntryView;
    expect(inScope(at(NOW - 29 * DAY), { kind: 'recent' }, NOW)).toBe(true);
    expect(inScope(at(NOW - 30 * DAY), { kind: 'recent' }, NOW)).toBe(true);
    expect(inScope(at(NOW - 31 * DAY), { kind: 'recent' }, NOW)).toBe(false);
    expect(inScope(at(undefined), { kind: 'recent' }, NOW)).toBe(false);
  });

  it('recent leaves out the library first scan (Miguel, Q-K6)', () => {
    const at = (added?: number) => ({ ...e('x'), added }) as EntryView;
    const first = NOW - 10 * DAY;
    const pool = [at(first), at(first + 600), at(NOW - DAY), at(undefined)];
    const end = firstScanEnd(pool);
    expect(end).toBe(first + FIRST_SCAN_GRACE);
    const recent = (x: EntryView) =>
      inScope(x, { kind: 'recent' }, NOW, undefined, end);
    expect(recent(at(first))).toBe(false);
    expect(recent(at(first + 600))).toBe(false);
    expect(recent(at(NOW - DAY))).toBe(true);
    expect(firstScanEnd([at(undefined)])).toBeUndefined();
  });
});
