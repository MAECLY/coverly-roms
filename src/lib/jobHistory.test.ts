import { describe, expect, it } from 'vitest';

import type { JobHistoryItem } from '@/ipc/types';

import { foldHistory } from './jobHistory';

const row = (over: Partial<JobHistoryItem>): JobHistoryItem => ({
  job: 'j',
  root: '/r',
  created_at: '2026-12-19T10:00:00Z',
  entries: 1,
  complete: true,
  undone: false,
  kind: 'fill',
  undoable: true,
  ...over,
});

describe('foldHistory', () => {
  it('history_folds_a_group_into_one_row', () => {
    const rows = foldHistory([
      row({
        job: 'a',
        group: 'g1',
        entries: 3,
        location: { id: 'm', label: 'Macintosh HD' },
      }),
      row({
        job: 'b',
        group: 'g1',
        entries: 2,
        complete: false,
        location: { id: 't', label: 'TinyExt' },
      }),
      row({ job: 'c', entries: 5 }),
    ]);
    expect(rows).toHaveLength(2);
    expect(rows[0]).toMatchObject({
      job: 'a',
      entries: 5,
      complete: false,
      locations: 2,
    });
    expect(rows[1]).toMatchObject({ job: 'c', entries: 5, locations: 1 });
  });

  it('rows_without_a_group_stay_apart', () => {
    expect(foldHistory([row({ job: 'a' }), row({ job: 'b' })])).toHaveLength(2);
  });

  it('history_says_from_and_to', () => {
    const moved = (from: string, games: number) => ({ from, to: 'B', games });
    const [r] = foldHistory([
      row({ job: 'a', kind: 'organize', group: 'g', moved: moved('A', 3) }),
      row({ job: 'b', kind: 'organize', group: 'g', moved: moved('C', 2) }),
      row({ job: 'c', kind: 'organize', group: 'g', moved: moved('A', 1) }),
    ]);
    expect(r!.moved).toEqual({ from: 'A, C', to: 'B', games: 6 });
  });
});
