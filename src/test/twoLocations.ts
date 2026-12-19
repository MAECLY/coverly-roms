// A library view on two locations for component tests (library A.2):
// the fixture's games split between «Macintosh HD» (main, connected) and
// «TinyExt» (away).
import { generateLibrary } from '@/ipc/mock/fixture';
import type { LibraryView, LocationView, RootState } from '@/ipc/types';

export function twoLocationView(
  opts: { tiny?: RootState; now?: number } = {},
): LibraryView {
  const now = opts.now ?? 1_760_000_000;
  const base = generateLibrary({
    seed: 7,
    count: 240,
    root: '/Users/me/ROMS',
    generation: 1,
    now,
  });
  const tiny = opts.tiny ?? 'offline';
  const entries = base.entries.map((e, i) => ({
    ...e,
    location: i % 3 === 0 ? 1 : 0,
  }));
  const count = (k: number) => entries.filter((e) => e.location === k).length;
  const locations: LocationView[] = [
    {
      index: 0,
      id: 'loc-main',
      label: 'Macintosh HD',
      path: '/Users/me/ROMS',
      main: true,
      state: 'online',
      read_at: null,
      games: count(0),
      loose_files: 0,
      writable: true,
    },
    {
      index: 1,
      id: 'loc-tiny',
      label: 'TinyExt',
      path: '/Volumes/TinyExt/Arcade',
      main: false,
      state: tiny,
      read_at: tiny === 'online' ? null : now - 86_400,
      games: count(1),
      loose_files: 0,
      writable: tiny === 'online',
    },
  ];
  return {
    ...base,
    entries,
    library: { id: 'lib-1', name: 'Mi biblioteca' },
    locations,
  };
}
