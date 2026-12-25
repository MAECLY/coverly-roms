/**
 * Pictures a frontend does not see, in the mock (`?mockLibrary=`):
 * `misplaced-covers` opens any folder as an ES-DE card filled with an
 * earlier Coverly; `muos-new-card`, as a muOS card without a catalogue.
 */
import { BackendError } from '../errors';
import type {
  ArtPlaces,
  CoversProgress,
  JobHistoryItem,
  LibraryView,
  LocationView,
  MisplacedCovers,
  MovedCovers,
} from '../types';
import type { MockLibraryScenario } from './mockLibraryDb';

export const MOCK_MISPLACED: MisplacedCovers = {
  profile: 'ES-DE',
  games: 640,
  pictures: 1812,
  left: 3,
  bytes: 214_000_000,
  from: 'downloaded_media/a2600/covers',
  to: 'downloaded_media/atari2600/covers',
  more_folders: 7,
  fitted: false,
};

const STEPS = 12;

export interface MockMisplacedHost {
  scenario: MockLibraryScenario;
  current(): LibraryView | null;
  setLocations(locations: LocationView[]): void;
  tick(): Promise<void>;
  busy(): boolean;
}

export function createMockMisplaced(host: MockMisplacedHost) {
  const listeners = new Set<(e: CoversProgress) => void>();
  const jobs: JobHistoryItem[] = [];
  let cancelled = false;
  let moving = false;

  const open = (generation: number): LibraryView => {
    const view = host.current();
    if (!view) throw new BackendError('no-library');
    if (view.generation !== generation) throw new BackendError('stale-library');
    return view;
  };
  const live = (root: string) =>
    jobs.some((j) => j.root === root && !j.undone && j.complete);
  /** `view` with its offer, unless its pictures have been moved. */
  const locate = (view: LibraryView): LocationView[] =>
    view.locations.map(({ misplaced: _, new_catalogue: __, ...l }) => ({
      ...l,
      ...(host.scenario === 'misplaced-covers' && !live(l.path)
        ? { misplaced: MOCK_MISPLACED }
        : {}),
      ...(host.scenario === 'muos-new-card' ? { new_catalogue: true } : {}),
    }));
  const places = (view: LibraryView): ArtPlaces => {
    const locations = locate(view);
    host.setLocations(locations);
    return { entries: [], locations };
  };

  return {
    /** The opened folder as the scenario has it. */
    dress: (view: LibraryView): LibraryView => ({
      ...view,
      locations: locate(view),
    }),
    async moveMisplacedCovers(
      generation: number,
      location: number,
    ): Promise<MovedCovers> {
      const view = open(generation);
      const at = view.locations[location];
      if (!at?.misplaced) throw new BackendError('bad-request');
      if (moving || host.busy()) throw new BackendError('job-running');
      moving = true;
      cancelled = false;
      const total = at.misplaced.pictures;
      let done = 0;
      try {
        for (let i = 1; i <= STEPS && !cancelled; i += 1) {
          await host.tick();
          done = Math.round((total * i) / STEPS);
          listeners.forEach((cb) => cb({ done, total }));
        }
      } finally {
        moving = false;
      }
      const job = `20261224T10150${jobs.length}Z-c0fe-0000`;
      jobs.push({
        job,
        root: at.path,
        created_at: `2026-12-24T10:15:0${jobs.length}Z`,
        entries: done,
        complete: true,
        undone: false,
        kind: 'covers',
        undoable: true,
      });
      return {
        job,
        moved: done,
        left: at.misplaced.left,
        cancelled,
        stopped: null,
        places: places(view),
      };
    },
    cancelMisplacedCovers(): Promise<void> {
      cancelled = true;
      return Promise.resolve();
    },
    onCoversProgress(cb: (e: CoversProgress) => void): Promise<() => void> {
      listeners.add(cb);
      return Promise.resolve(() => void listeners.delete(cb));
    },
    async refreshArtPlaces(generation: number): Promise<ArtPlaces> {
      await host.tick();
      return places(open(generation));
    },
    history: (): JobHistoryItem[] => jobs.map((j) => ({ ...j })),
    owns: (job: string) => jobs.some((j) => j.job === job),
    isMoving: () => moving,
    undo(job: string) {
      const j = jobs.find((x) => x.job === job && !x.undone);
      if (!j) throw new BackendError('nothing-to-undo');
      j.undone = true;
      return {
        report: [
          {
            job,
            removed: [],
            restored: Array.from({ length: j.entries }, (_, i) => `${i}.png`),
            skipped_modified: [],
            skipped_occupied: [],
            archive_lost: [],
            dirs_removed: [],
          },
        ],
        later_jobs: [],
      };
    },
  };
}
