import { describe, expect, it } from 'vitest';

import type { BackendError } from '../errors';
import type { LocationsEvent, OrganizeJobView } from '../types';
import {
  createMockBackend,
  MOCK_DEVICE,
  MOCK_LIBRARY_ARCADE,
  MOCK_LIBRARY_HOME,
} from './mockBackend';
import { viewOffline } from '@/lib/locations';

const NOW = 1_766_052_000;

function backend(
  library: 'none' | 'two-roots' | 'two-locations' | 'fresh' | 'corrupt',
) {
  return createMockBackend({ delayMs: 0, now: NOW, storage: null, library });
}

async function rejection(p: Promise<unknown>): Promise<BackendError> {
  try {
    await p;
  } catch (e) {
    return e as BackendError;
  }
  throw new Error('expected a rejection');
}

describe('mock library database', () => {
  it('has no library and suggests a folder with `none`', async () => {
    const b = backend('none');
    const home = await b.libraryHome();
    expect(home.library).toBeNull();
    expect(home.roots).toEqual([]);
    expect(home.suggestion).toBe(MOCK_LIBRARY_HOME);
  });

  it('creates the library once', async () => {
    const b = backend('none');
    const home = await b.createLibrary('Mi biblioteca', 'coverly-library', [
      MOCK_LIBRARY_HOME,
    ]);
    expect(home.library?.name).toBe('Mi biblioteca');
    expect(home.roots).toHaveLength(1);
    expect(home.roots[0]).toMatchObject({ main: true, state: 'online' });
    expect((await b.libraryHome()).library?.layout).toBe('coverly-library');
    const err = await rejection(
      b.createLibrary('Otra', 'coverly-library', ['/Users/demo/Other']),
    );
    expect(err.code).toBe('library-exists');
  });

  it('refuses nested roots with their reason', async () => {
    const b = backend('none');
    const err = await rejection(
      b.createLibrary('Mi biblioteca', 'coverly-library', [
        MOCK_LIBRARY_HOME,
        `${MOCK_LIBRARY_HOME}/SFC`,
      ]),
    );
    expect(err.code).toBe('root-invalid');
    expect(err.detail).toBe('nested');
    expect((await b.libraryHome()).library).toBeNull();
  });

  it('opens an offline root from its snapshot', async () => {
    const b = backend('two-roots');
    const home = await b.libraryHome();
    const arcade = home.roots.find((r) => r.path === MOCK_LIBRARY_ARCADE)!;
    expect(arcade.state).toBe('offline');
    const view = await b.openLibraryRoot(arcade.id);
    expect(viewOffline(view)?.volume).toBe('TinyExt');
    expect(view.library?.name).toBe('Mi biblioteca');
    expect(view.locations[0]!.state).toBe('offline');
    expect(view.entries.every((e) => e.art.cover === 'unsupported')).toBe(true);
    const err = await rejection(b.readArt(view.generation, 0, 'cover'));
    expect(err.code).toBe('no-library');
  });

  it('opens the online root with its fixture', async () => {
    const b = backend('two-roots');
    const home = await b.libraryHome();
    const main = home.roots.find((r) => r.main)!;
    const view = await b.openLibraryRoot(main.id);
    expect(viewOffline(view)).toBeNull();
    expect(view.root).toBe(MOCK_LIBRARY_HOME);
    expect(view.entries.length).toBe(main.games);
    expect(home.systems[0]!.games).toBeGreaterThanOrEqual(
      home.systems.at(-1)!.games,
    );
  });

  it('rejects a corrupt database with its newest backup, then restores', async () => {
    const b = backend('corrupt');
    const err = await rejection(b.libraryHome());
    expect(err.code).toBe('library-corrupt');
    expect(err.backup?.name).toMatch(/^library-\d{8}-\d{6}\.sqlite3$/);
    const [newest] = await b.libraryBackups();
    const home = await b.restoreLibraryBackup(newest!.name);
    expect(home.library?.name).toBe('Mi biblioteca');
  });

  it('imports a device with the copy preset and records it', async () => {
    const b = backend('two-roots');
    const home = await b.libraryHome();
    const main = home.roots.find((r) => r.main)!;
    const plan = await b.organizePlan({
      source: MOCK_DEVICE,
      layout: 'anbernic-stock',
      target: '/elsewhere',
      import: { root_id: main.id },
    });
    expect(plan.plan.layout).toBe('coverly-library');
    expect(plan.plan.target_root).toBe(MOCK_LIBRARY_HOME);
    const ended = new Promise<OrganizeJobView>((resolve) => {
      void b.onOrganizeChanged((v) => {
        if (v.state !== 'applying') resolve(v);
      });
    });
    await b.organizeApply(plan.plan_id, []);
    const end = await ended;
    expect(end.state).toBe('done');
    const after = await b.libraryHome();
    const row = after.recent_imports[0]!;
    expect(row).toMatchObject({ mode: 'copy', status: 'done' });
    expect(row.counts?.copied).toBeGreaterThan(0);
    expect(after.roots.find((r) => r.main)!.games).toBe(
      main.games + row.counts!.copied,
    );
    await b.organizeUndo(row.job!, false);
    expect((await b.libraryHome()).recent_imports[0]!.status).toBe('undone');
  });

  it('refuses importing the library itself', async () => {
    const b = backend('two-roots');
    const main = (await b.libraryHome()).roots.find((r) => r.main)!;
    const err = await rejection(
      b.organizePlan({
        source: `${MOCK_LIBRARY_HOME}/SFC`,
        import: { root_id: main.id },
      }),
    );
    expect(err.code).toBe('source-inside-library');
  });
});

describe('the merged library (library A.2)', () => {
  it('opens every location in one view and plugs a drive back', async () => {
    const b = backend('two-roots');
    const view = await b.openMyLibrary();
    expect(view.locations.map((l) => l.state)).toEqual(['online', 'offline']);
    const away = view.entries.filter((e) => e.location === 1);
    expect(away.length).toBeGreaterThan(0);
    expect(away[0]!.id).toBeGreaterThanOrEqual(
      view.entries.length - away.length,
    );
    const events: LocationsEvent[] = [];
    await b.onLibraryLocations((e) => events.push(e));
    (
      window as unknown as {
        __coverlyMock: { setLocation(l: string, s: string): void };
      }
    ).__coverlyMock.setLocation('TinyExt', 'online');
    expect(events[0]?.changed[0]?.to).toBe('online');
    const next = await b.refreshLocation(
      view.generation,
      view.locations[1]!.id!,
    );
    expect(next.generation).toBeGreaterThan(view.generation);
  });

  it('refuses to add a folder that is an offline location', async () => {
    const b = backend('two-roots');
    const err = await rejection(b.addLibraryLocation(MOCK_LIBRARY_ARCADE));
    expect(err.code).toBe('location-matches');
  });
});

describe('mock library A.2 part 2', () => {
  it('check_location_path_mock_accepts_and_refuses_online', async () => {
    const b = backend('two-roots');
    const ok = await b.checkLocationPath(
      'root-arcade',
      '/Volumes/NO NAME/Arcade',
    );
    expect(ok).toMatchObject({
      accepted: true,
      same_volume: false,
      volume_label: 'NO NAME',
      old_path: MOCK_LIBRARY_ARCADE,
    });
    const low = await b.checkLocationPath(
      'root-arcade',
      '/Volumes/TinyExt/Other',
    );
    expect(low).toMatchObject({ accepted: false, found: 0, same_volume: true });
    const err = await rejection(
      b.checkLocationPath('root-main', '/Users/demo/X'),
    );
    expect(err.code).toBe('location-online');
    // Nothing changed.
    const home = await b.libraryHome();
    expect(home.roots.find((r) => r.id === 'root-arcade')?.state).toBe(
      'offline',
    );
  });

  it('fresh lists its empty system folders', async () => {
    const b = createMockBackend({
      delayMs: 0,
      now: NOW,
      storage: null,
      library: 'fresh',
    });
    const view = await b.openMyLibrary();
    expect(view.entries).toEqual([]);
    expect(view.systems.map((s) => [s.folder, s.roms])).toEqual([
      ['SFC', 0],
      ['GBA', 0],
      ['PS4', 0],
    ]);
  });

  it('a structure job is in the history and undoes once', async () => {
    const b = backend('none');
    const made = await b.createLibraryStructure(
      'Mi biblioteca',
      'coverly-library',
      '/Users/me/Documents/ROMs',
      ['snes', 'ps4'],
    );
    const row = (await b.jobHistory()).find((h) => h.job === made.job);
    expect(row).toMatchObject({ kind: 'structure', entries: 2, undone: false });
    expect(await b.undoLibraryStructure(made.job)).toEqual({
      removed: 2,
      kept: 0,
    });
    const err = await rejection(b.undoLibraryStructure(made.job));
    expect(err.code).toBe('bad-request');
  });

  it('a structure in the library folder with games is refused', async () => {
    const b = backend('none');
    const err = await rejection(
      b.createLibraryStructure(
        'Mi biblioteca',
        'coverly-library',
        MOCK_LIBRARY_HOME,
        ['snes'],
      ),
    );
    expect(err.code).toBe('structure-exists');
  });
});
