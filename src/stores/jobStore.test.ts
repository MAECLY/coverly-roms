import { afterEach, describe, expect, it, vi } from 'vitest';
import { waitFor } from '@testing-library/react';

import { setBackend, type Backend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, MOCK_LIBRARIES } from '@/ipc/mock/mockBackend';
import type { JobState, JobView } from '@/ipc/types';
import { DEFAULT_REGION_ORDER } from '@/lib/fill';
import { twoLocationView } from '@/test/twoLocations';

import { blocksUpdate, useJobStore } from './jobStore';
import { resetLibraryStore, useLibraryStore } from './libraryStore';

describe('job store', () => {
  afterEach(() => {
    setBackend(null);
    useJobStore.getState().reset();
  });

  // React StrictMode mounts, unmounts and mounts again in dev: the first
  // connection is dropped after the second one is made.
  it('keeps_job_events_after_a_superseded_connection_is_dropped', async () => {
    setBackend(createMockBackend({ delayMs: 0, now: FIXTURE_NOW }));
    resetLibraryStore();
    useJobStore.getState().reset();
    await useLibraryStore.getState().open(MOCK_LIBRARIES[1].path);
    const first = await useJobStore.getState().connect();
    const second = await useJobStore.getState().connect();
    first();
    const view = useLibraryStore.getState().view!;
    await useJobStore.getState().start(view.generation, {
      entry_ids: null,
      media: ['cover'],
      strategy: 'rom-region',
      regions: [...DEFAULT_REGION_ORDER],
      overwrite: 'never',
    });
    await waitFor(() =>
      expect(useJobStore.getState().job?.state).toBe('planned'),
    );
    second();
  });
});

describe('blocksUpdate', () => {
  it('holds an update for a running or paused job only (Rust job_blocks_update)', () => {
    const at = (state: JobState) => ({ id: 1, state }) as unknown as JobView;
    expect(blocksUpdate(null)).toBe(false);
    const held = (
      [
        'gathering',
        'planned',
        'applying',
        'paused',
        'cancelled',
        'done',
        'failed',
      ] as const
    ).filter((st) => blocksUpdate(at(st)));
    expect(held).toEqual(['gathering', 'applying', 'paused']);
  });
});

describe('covers a frontend does not see', () => {
  afterEach(() => {
    useJobStore.getState().reset();
    resetLibraryStore();
    setBackend(null);
  });

  const offer = (pictures: number) => ({
    profile: 'ES-DE',
    games: pictures,
    pictures,
    left: 0,
    bytes: 1,
    from: 'a',
    to: 'b',
    more_folders: 0,
    fitted: false,
  });
  const base = twoLocationView();
  const at = (pictures: number | null) => [
    {
      ...base.locations[0]!,
      ...(pictures === null ? {} : { misplaced: offer(pictures) }),
    },
    base.locations[1]!,
  ];
  const count = () =>
    useLibraryStore.getState().view?.locations[0]?.misplaced?.pictures;

  it('are counted again when a job ends, not while it writes', async () => {
    let changed: ((v: JobView) => void) | null = null;
    const off = () => Promise.resolve(() => undefined);
    const refreshArtPlaces = vi
      .fn()
      .mockResolvedValue({ entries: [], locations: at(5) });
    setBackend({
      onJobChanged: (cb: (v: JobView) => void) => {
        changed = cb;
        return off();
      },
      onJobProgress: off,
      onEntriesUpdated: off,
      fillJob: () => Promise.resolve(null),
      refreshArtPlaces,
    } as unknown as Backend);
    useLibraryStore.setState({ view: { ...base, locations: at(7) } });
    await useJobStore.getState().connect();
    const job = (state: JobState) =>
      ({
        id: 1,
        state,
        generation: base.generation,
        locations_written: [],
      }) as unknown as JobView;
    changed!(job('gathering'));
    changed!(job('planned'));
    changed!(job('applying'));
    expect(refreshArtPlaces).not.toHaveBeenCalled();
    changed!(job('done'));
    await waitFor(() => expect(count()).toBe(5));
    expect(refreshArtPlaces).toHaveBeenCalledTimes(1);
  });

  it('are not looked for when there were none', async () => {
    const refreshArtPlaces = vi.fn();
    setBackend({ refreshArtPlaces } as unknown as Backend);
    useLibraryStore.setState({ view: { ...base, locations: at(null) } });
    await useLibraryStore.getState().recountMisplaced();
    expect(refreshArtPlaces).not.toHaveBeenCalled();
  });

  it('keep the last number when the disk cannot be read', async () => {
    const refreshArtPlaces = vi.fn().mockRejectedValue(new Error('gone'));
    setBackend({ refreshArtPlaces } as unknown as Backend);
    useLibraryStore.setState({ view: { ...base, locations: at(7) } });
    await useLibraryStore.getState().recountMisplaced();
    expect(count()).toBe(7);
  });
});

describe('job store across locations (library A.2)', () => {
  afterEach(() => {
    useJobStore.getState().reset();
    resetLibraryStore();
    setBackend(null);
  });

  it('stale_generation_refreshes_written_locations', async () => {
    // A job that ran on generation 1 while the view was refreshed to 2
    // (its drive came back): what it wrote is read again at its end.
    let changed: ((v: JobView) => void) | null = null;
    const off = () => Promise.resolve(() => undefined);
    const fake = {
      onJobProgress: off,
      onEntriesUpdated: off,
      onJobChanged: (cb: (v: JobView) => void) => {
        changed = cb;
        return Promise.resolve(() => undefined);
      },
      fillJob: () => Promise.resolve(null),
    };
    setBackend(fake as unknown as Backend);
    const view = { ...twoLocationView({ tiny: 'online' }), generation: 2 };
    const refreshLocation = vi.fn((_id: string) => Promise.resolve());
    useLibraryStore.setState({ view, refreshLocation });
    const release = await useJobStore.getState().connect();
    const job = {
      id: 9,
      generation: 1,
      state: 'applying',
      locations_written: ['loc-main', 'loc-tiny'],
    } as unknown as JobView;
    changed!(job);
    expect(refreshLocation).not.toHaveBeenCalled();
    changed!({ ...job, state: 'done' });
    expect(refreshLocation.mock.calls.map((c) => c[0])).toEqual([
      'loc-main',
      'loc-tiny',
    ]);
    // The same generation needs nothing.
    refreshLocation.mockClear();
    changed!({ ...job, id: 10, generation: 2, state: 'applying' });
    changed!({ ...job, id: 10, generation: 2, state: 'done' });
    expect(refreshLocation).not.toHaveBeenCalled();
    release();
  });
});
