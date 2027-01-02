import { describe, expect, it } from 'vitest';

import type { LibraryHome, LibraryRoot } from '@/ipc/types';

import { holdsLibrary, importBlocked, importRoot } from './home';

function root(over: Partial<LibraryRoot>): LibraryRoot {
  return {
    id: 'r',
    path: '/Volumes/TinyExt/ROMS',
    state: 'online',
    main: false,
    games: 0,
    bytes: 0,
    last_scan_at: null,
    writable: true,
    ...over,
  };
}

function home(roots: LibraryRoot[]): LibraryHome {
  return {
    library: { id: 'l', name: 'Mi biblioteca', layout: 'coverly-library' },
    roots,
    systems: [],
    recent_imports: [],
  };
}

describe('importBlocked', () => {
  it('names the drive to connect, the main root first', () => {
    const h = home([
      root({ id: 'a', state: 'offline', label: 'Arcade' }),
      root({ id: 'b', state: 'offline', label: 'TinyExt', main: true }),
    ]);
    expect(importRoot(h)).toBeNull();
    expect(importBlocked(h)).toEqual({
      key: 'importNeedsVolume',
      values: { name: 'TinyExt' },
    });
  });

  it('says a connected root is read-only before asking for a drive', () => {
    const h = home([
      root({ id: 'a', state: 'offline', label: 'TinyExt', main: true }),
      root({ id: 'b', path: '/Users/ana/ROMS', writable: false }),
    ]);
    expect(importBlocked(h)).toEqual({
      key: 'importReadOnly',
      values: { name: 'ROMS' },
    });
  });

  it('asks to pick between two identical drives', () => {
    const h = home([root({ state: 'ambiguous', label: 'SD' })]);
    expect(importBlocked(h).key).toBe('importAmbiguous');
  });
});

describe('holdsLibrary', () => {
  it.each([
    ['/Volumes/TinyExt', '/Volumes/TinyExt/ROMS', true],
    ['/Volumes/Tiny', '/Volumes/TinyExt/ROMS', false],
    // Windows lists a drive without the prefix of a folder's real path.
    ['E:\\', '\\\\?\\E:\\ROMS', true],
    ['E:\\', '\\\\?\\C:\\ROMS', false],
  ])('%s with the library in %s: %s', (drive, path, held) => {
    const volume = { path: drive, name: 'SD' };
    expect(holdsLibrary(volume, home([root({ path })]))).toBe(held);
  });
});
