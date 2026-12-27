import { describe, expect, it } from 'vitest';

import type { JobTotals, JobView, SourceId, SourceTrouble } from '@/ipc/types';

import {
  couldNotSearch,
  keySources,
  partlyFinished,
  pendingWork,
  resultLines,
} from './fillOutcome';

type Kind = SourceTrouble['kind'];

function done(
  result: Partial<JobTotals>,
  troubles: Partial<Record<SourceId, Kind>> = {},
): JobView {
  return {
    id: 1,
    generation: 1,
    state: 'done',
    progress: null,
    paused: null,
    plan: {
      totals: { auto: 0, review: 0, none: 0, not_searched: 0 },
      per_system: [],
      warnings: [],
      offline: [],
      troubles: Object.entries(troubles).map(([source, kind]) => ({
        source: source as SourceId,
        kind,
      })),
      search: {
        outcome: 'partial',
        sources: [],
        not_searched: 0,
        not_offered: 0,
      },
    },
    decided: 0,
    skipped: 0,
    ready: 0,
    journals: [],
    locations: [],
    locations_written: [],
    result: {
      filled: 0,
      from: [],
      replaced: 0,
      not_searched: [],
      not_searched_in: [],
      review: 0,
      failed: 0,
      no_art: 0,
      with_key: [],
      not_offered: 0,
      skipped: 0,
      existing: 0,
      not_done: 0,
      ...result,
    },
    error: null,
  };
}

const LIBRETRO: SourceId[] = ['libretro'];
const SGDB: SourceId[] = ['steamgriddb'];
const DOWN = { libretro: 'not-responding' } as const;
const NO_KEY = { steamgriddb: 'missing-key' } as const;

describe('resultLines', () => {
  it('leaves out what is at 0, except what was filled', () => {
    expect(resultLines(done({}))).toEqual([{ kind: 'filled', n: 0 }]);
  });

  it('has one line per count, and they add up', () => {
    const lines = resultLines(
      done(
        {
          filled: 1,
          replaced: 2,
          not_searched: [{ sources: SGDB, count: 3 }],
          not_searched_in: [{ sources: LIBRETRO, count: 4 }],
          review: 5,
          failed: 6,
          no_art: 7,
          with_key: [{ sources: SGDB, count: 7 }],
          not_offered: 8,
          skipped: 9,
          existing: 10,
          not_done: 11,
          covers: { games: 20, filled: 1 },
        },
        { ...DOWN, ...NO_KEY },
      ),
    );
    expect(lines.map((l) => l.kind)).toEqual([
      'filled',
      'replaced',
      'not_searched',
      'not_searched_in',
      'review',
      'failed',
      'no_art',
      'not_offered',
      'skipped',
      'existing',
      'not_done',
    ]);
    expect(lines.map((l) => l.n)).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11]);
  });

  it('says who was down and who alone has the rest (the reported case)', () => {
    const job = done(
      {
        not_searched: [
          { sources: ['libretro', 'steamgriddb'], count: 316 },
          { sources: LIBRETRO, count: 316 },
          { sources: SGDB, count: 632 },
        ],
        not_offered: 948,
      },
      { ...DOWN, ...NO_KEY },
    );
    expect(resultLines(job)).toEqual([
      { kind: 'filled', n: 0 },
      { kind: 'not_searched', n: 1264, down: LIBRETRO, stuck: SGDB },
      { kind: 'not_offered', n: 948 },
    ]);
  });

  it('one source to blame for both counts gives one line', () => {
    const result = {
      not_searched: [{ sources: LIBRETRO, count: 4 }],
      not_searched_in: [{ sources: LIBRETRO, count: 3 }],
    };
    expect(resultLines(done(result, DOWN))).toEqual([
      { kind: 'filled', n: 0 },
      { kind: 'not_searched_in', n: 7, sources: LIBRETRO },
    ]);
  });
});

describe('what can still be done', () => {
  const both = done(
    {
      not_searched: [{ sources: SGDB, count: 3 }],
      not_searched_in: [{ sources: LIBRETRO, count: 4 }],
      no_art: 5,
      with_key: [{ sources: SGDB, count: 5 }],
    },
    { ...DOWN, ...NO_KEY },
  );

  it('a repeat asks the source that was down, not the one without a key', () => {
    expect(pendingWork(both, [])).toEqual({
      sources: LIBRETRO,
      n: 4,
      keySaved: false,
    });
    expect(keySources(both)).toEqual(SGDB);
  });

  it('a key saved since brings its images in', () => {
    expect(pendingWork(both, ['steamgriddb', 'libretro'])).toEqual({
      sources: ['steamgriddb', 'libretro'],
      n: 12,
      keySaved: true,
    });
  });

  it('nothing waits when only a key or another build could help', () => {
    const job = done(
      { not_searched: [{ sources: ['screenscraper'], count: 2 }] },
      { screenscraper: 'not-in-build' },
    );
    expect(pendingWork(job, ['screenscraper']).n).toBe(0);
    expect(keySources(job)).toEqual([]);
  });

  it('a source that asked to wait is worth a repeat; one that refuses this version is not', () => {
    const gap = { not_searched_in: [{ sources: SGDB, count: 3 }] };
    for (const kind of ['limited', 'closed', 'offline'] as const) {
      const job = done(gap, { steamgriddb: kind });
      expect(pendingWork(job, []).n).toBe(3);
      expect(partlyFinished(job)).toBe(true);
    }
    const job = done(gap, { steamgriddb: 'app-rejected' });
    expect(pendingWork(job, []).n).toBe(0);
    expect(partlyFinished(job)).toBe(false);
  });

  it('a missing key alone does not make a job partial; a limit does', () => {
    const gap = { not_searched: [{ sources: SGDB, count: 3 }] };
    expect(partlyFinished(done(gap, NO_KEY))).toBe(false);
    expect(partlyFinished(done(gap, { steamgriddb: 'exhausted' }))).toBe(true);
    expect(partlyFinished(both)).toBe(true);
  });

  it('a job with images to review did search', () => {
    const job = done({ review: 1 });
    job.plan!.search.outcome = 'none';
    expect(couldNotSearch(job)).toBe(false);
    job.result!.review = 0;
    expect(couldNotSearch(job)).toBe(true);
  });
});
