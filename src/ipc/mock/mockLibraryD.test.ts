import { describe, expect, it, vi } from 'vitest';

import type { BackendError } from '../errors';
import { RA_STATES, type CheckDoneEvent } from '../libraryDTypes';
import type { LibraryView } from '../types';
import { createMockBackend } from './mockBackend';
import { createMockLibraryD, type MockLibraryDHost } from './mockLibraryD';

const NOW = 1_766_052_000;

async function opened() {
  const b = createMockBackend({
    delayMs: 0,
    now: NOW,
    storage: null,
    library: 'two-roots',
  });
  const view = await b.openMyLibrary();
  return { b, view };
}

async function rejection(p: Promise<unknown>): Promise<BackendError> {
  try {
    await p;
  } catch (e) {
    return e as BackendError;
  }
  throw new Error('expected a rejection');
}

function host(view: LibraryView, account = true): MockLibraryDHost {
  return {
    view: () => view,
    account: async () => account,
    achievementSettings: async () => ({ enabled: true, showBadges: true }),
    setCredential: async () => undefined,
    recordConnected: async () => undefined,
    home: async () => ({
      library: null,
      roots: [],
      systems: [],
      recent_imports: [],
    }),
    devices: async () => 0,
  };
}

const games = (view: LibraryView) =>
  view.entries.map((e) => e.game_id).filter((g): g is string => Boolean(g));

describe('mock tanda D', () => {
  it('returns each RaState with ?mockRa=some', async () => {
    const { view } = await opened();
    const d = createMockLibraryD(host(view), 'some', 'some', () => NOW);
    const seen = new Set<string>();
    for (const g of games(view)) seen.add((await d.gameAchievements(g)).state);
    for (const s of RA_STATES) expect(seen).toContain(s);
    const facts = d.facts();
    expect(Object.values(facts).some((f) => f.ra?.pending)).toBe(true);
    expect(Object.values(facts).some((f) => f.ra?.complete)).toBe(true);
  });

  it('none and all scenarios', async () => {
    const { view } = await opened();
    const none = createMockLibraryD(host(view), 'none', 'none', () => NOW);
    expect(none.facts()).toEqual({});
    const all = createMockLibraryD(host(view), 'all', 'none', () => NOW);
    for (const g of games(view))
      expect((await all.gameAchievements(g)).state).toBe('has-achievements');
  });

  it('hides progress without an account and refuses a refresh', async () => {
    const { view } = await opened();
    const d = createMockLibraryD(host(view, false), 'all', 'none', () => NOW);
    const g = games(view)[0]!;
    const v = await d.gameAchievements(g);
    expect(v.account).toBe(false);
    expect(v.earned).toBeUndefined();
    expect((await rejection(d.refreshAchievements(g))).code).toBe(
      'no-ra-account',
    );
  });

  it('refresh lists the achievements with badges', async () => {
    vi.useFakeTimers();
    try {
      const { view } = await opened();
      const d = createMockLibraryD(host(view), 'all', 'none', () => NOW);
      const g = games(view)[0]!;
      const p = d.refreshAchievements(g);
      await vi.advanceTimersByTimeAsync(500);
      const v = await p;
      expect(v.achievements?.length).toBe(v.total);
      expect(v.achievements?.[0]?.badge_url).toMatch(/^data:image\/svg/);
    } finally {
      vi.useRealTimers();
    }
  });

  it('a check sends progress and done, one at a time', async () => {
    vi.useFakeTimers();
    try {
      const { b } = await opened();
      const done: CheckDoneEvent[] = [];
      let progress = 0;
      await b.onLibraryCheck(
        () => (progress += 1),
        (e) => done.push(e),
      );
      const { task } = await b.startLibraryCheck(
        { kind: 'all' },
        true,
        false,
        false,
      );
      expect(
        (
          await rejection(
            b.startLibraryCheck({ kind: 'all' }, true, false, false),
          )
        ).code,
      ).toBe('busy');
      await vi.advanceTimersByTimeAsync(60_000);
      expect(progress).toBeGreaterThan(0);
      expect(done).toHaveLength(1);
      expect(done[0]!.task).toBe(task);
      expect(done[0]!.summary.checked).toBeGreaterThan(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it('a cancelled check says so', async () => {
    vi.useFakeTimers();
    try {
      const { b } = await opened();
      const done: CheckDoneEvent[] = [];
      await b.onLibraryCheck(
        () => undefined,
        (e) => done.push(e),
      );
      const { task } = await b.startLibraryCheck(
        { kind: 'all' },
        true,
        false,
        false,
      );
      await b.cancelLibraryCheck(task);
      await vi.advanceTimersByTimeAsync(60_000);
      expect(done[0]!.summary.cancelled).toBe(true);
    } finally {
      vi.useRealTimers();
    }
  });

  it('integrity views: bad with CRCs, stale, unchecked', async () => {
    const { view } = await opened();
    const d = createMockLibraryD(host(view), 'none', 'some', () => NOW);
    const vs = await Promise.all(games(view).map((g) => d.gameIntegrity(g)));
    const bad = vs.find((v) => v.status === 'bad')!;
    expect(bad.files[0]).toMatchObject({ state: 'mismatch' });
    expect(vs.some((v) => v.stale)).toBe(true);
    expect(vs.some((v) => v.status === undefined)).toBe(true);
  });

  it('import only into an empty library, token once', async () => {
    const { view } = await opened();
    const full = createMockLibraryD(host(view), 'none', 'none', () => NOW);
    expect(
      (await rejection(full.inspectLibraryImport('/x/Mi.coverly-library')))
        .code,
    ).toBe('library-not-empty');
    const empty = createMockLibraryD(
      host({ ...view, entries: [] }),
      'none',
      'none',
      () => NOW,
    );
    expect(
      (await rejection(empty.inspectLibraryImport('/x/newer.coverly-library')))
        .code,
    ).toBe('library-newer');
    vi.useFakeTimers();
    try {
      const preview = await empty.inspectLibraryImport('/x/Mi.coverly-library');
      expect(preview.locations.map((l) => l.state)).toEqual([
        'connected',
        'found',
        'offline',
      ]);
      const p = empty.applyLibraryImport(preview.token);
      await vi.advanceTimersByTimeAsync(1000);
      expect((await p).aside).toContain('.replaced-');
      expect(
        (await rejection(empty.applyLibraryImport(preview.token))).code,
      ).toBe('import-expired');
      await empty.undoLibraryImport();
      expect((await rejection(empty.undoLibraryImport())).code).toBe(
        'undo-expired',
      );
    } finally {
      vi.useRealTimers();
    }
  });
});
