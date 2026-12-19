import { describe, expect, it } from 'vitest';

import type { LibraryView, LocationView, RootState } from '@/ipc/types';

import { duplicatesRoot, looseFilesRoot } from './locations';

const loc = (
  index: number,
  state: RootState,
  loose: number,
  main = false,
): LocationView => ({
  index,
  id: `r${index}`,
  label: `L${index}`,
  path: `/L${index}`,
  main,
  state,
  read_at: null,
  games: 1,
  loose_files: loose,
  writable: state === 'online',
});

const library = (locations: LocationView[]): LibraryView =>
  ({
    root: '/L0',
    loose_files: locations.reduce((n, l) => n + l.loose_files, 0),
    library: { id: 'lib', name: 'Mi biblioteca' },
    locations,
  }) as unknown as LibraryView;

describe('looseFilesRoot', () => {
  it('opens the connected location that holds the loose files', () => {
    const v = library([loc(0, 'offline', 0, true), loc(1, 'online', 3)]);
    expect(looseFilesRoot(v)).toBe('/L1');
  });

  it('is null when only an away location has loose files', () => {
    const v = library([loc(0, 'online', 0, true), loc(1, 'offline', 3)]);
    expect(looseFilesRoot(v)).toBeNull();
  });
});

describe('duplicatesRoot', () => {
  it('prefers the main location, else the first connected one', () => {
    expect(
      duplicatesRoot(library([loc(0, 'online', 0, true), loc(1, 'online', 0)])),
    ).toBe('/L0');
    expect(
      duplicatesRoot(
        library([loc(0, 'offline', 0, true), loc(1, 'online', 0)]),
      ),
    ).toBe('/L1');
  });

  it('is null when no location is connected', () => {
    expect(duplicatesRoot(library([loc(0, 'offline', 0, true)]))).toBeNull();
  });
});
