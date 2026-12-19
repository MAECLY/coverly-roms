import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import { setBackend } from '@/ipc/backend';
import {
  createMockBackend,
  MOCK_LIBRARY_ARCADE,
  MOCK_LIBRARY_HOME,
} from '@/ipc/mock/mockBackend';

import { resetLibraryStore, useLibraryStore } from './libraryStore';
import { resetMyLibraryStore, useMyLibraryStore } from './myLibraryStore';
import { viewOffline } from '@/lib/locations';

const NOW = 1_766_052_000;

function use(library: 'none' | 'two-roots' | 'corrupt') {
  setBackend(
    createMockBackend({ delayMs: 0, now: NOW, storage: null, library }),
  );
}

describe('my library store', () => {
  beforeEach(() => {
    resetMyLibraryStore();
    resetLibraryStore();
  });
  afterEach(() => setBackend(null));

  it('loads the library with its roots and system names', async () => {
    use('two-roots');
    await useMyLibraryStore.getState().load();
    const s = useMyLibraryStore.getState();
    expect(s.status).toBe('ready');
    expect(s.home?.library?.name).toBe('Mi biblioteca');
    expect(s.home?.roots.map((r) => r.state)).toEqual(['online', 'offline']);
    expect(Object.keys(s.systemNames).length).toBeGreaterThan(0);
  });

  it('creates the library, and keeps a refusal as an error', async () => {
    use('none');
    const store = useMyLibraryStore.getState();
    await store.load();
    expect(useMyLibraryStore.getState().home?.library).toBeNull();
    expect(
      await store.create('Mi biblioteca', 'coverly-library', [
        MOCK_LIBRARY_HOME,
        `${MOCK_LIBRARY_HOME}/GBA`,
      ]),
    ).toBe(false);
    expect(useMyLibraryStore.getState().error?.code).toBe('root-invalid');
    expect(
      await store.create('Mi biblioteca', 'coverly-library', [
        MOCK_LIBRARY_HOME,
      ]),
    ).toBe(true);
    const s = useMyLibraryStore.getState();
    expect(s.error).toBeNull();
    expect(s.home?.library?.name).toBe('Mi biblioteca');
  });

  it('reports a corrupt database and restores its backup', async () => {
    use('corrupt');
    await useMyLibraryStore.getState().load();
    const s = useMyLibraryStore.getState();
    expect(s.status).toBe('error');
    expect(s.error?.code).toBe('library-corrupt');
    const name = s.error!.backup!.name;
    expect(await s.restore(name)).toBe(true);
    await useMyLibraryStore.getState().load();
    expect(useMyLibraryStore.getState().home?.library).not.toBeNull();
  });

  it('opens the whole library with the offline location from its snapshot', async () => {
    use('two-roots');
    await useMyLibraryStore.getState().load();
    const arcade = useMyLibraryStore
      .getState()
      .home!.roots.find((r) => r.path === MOCK_LIBRARY_ARCADE)!;
    await useMyLibraryStore.getState().openRoot(arcade.id);
    const lib = useLibraryStore.getState();
    expect(lib.status).toBe('ready');
    expect(lib.view?.library?.name).toBe('Mi biblioteca');
    expect(lib.view?.locations[1]?.state).toBe('offline');
    expect(viewOffline(lib.view)).toBeNull();
  });
});

describe('my library store: «Actualizar ruta» (A.2 D48)', () => {
  beforeEach(() => {
    resetMyLibraryStore();
    resetLibraryStore();
  });
  afterEach(() => setBackend(null));

  it('checks a path without changing anything, then updates it', async () => {
    use('two-roots');
    await useMyLibraryStore.getState().load();
    const s = useMyLibraryStore.getState();
    const got = await s.checkPath('root-arcade', '/Volumes/NO NAME/Arcade');
    expect(got.accepted).toBe(true);
    expect(
      useMyLibraryStore
        .getState()
        .home?.roots.find((r) => r.id === 'root-arcade')?.state,
    ).toBe('offline');
    expect(await s.updatePath('root-arcade', '/Volumes/NO NAME/Arcade')).toBe(
      true,
    );
    const moved = useMyLibraryStore
      .getState()
      .home?.roots.find((r) => r.id === 'root-arcade');
    expect(moved).toMatchObject({
      path: '/Volumes/NO NAME/Arcade',
      state: 'online',
    });
  });

  it('a known offline folder added again is location-matches', async () => {
    use('two-roots');
    await useMyLibraryStore.getState().load();
    expect(
      await useMyLibraryStore.getState().addLocation(MOCK_LIBRARY_ARCADE),
    ).toBe(false);
    expect(useMyLibraryStore.getState().error).toMatchObject({
      code: 'location-matches',
      detail: 'TinyExt',
    });
  });
});
