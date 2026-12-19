// The locations of the open library (library A.2 §10.1), as the webview
// reads them: which entries sit on a disconnected drive and what a
// fully offline view shows.
import type {
  EntryView,
  LibraryView,
  LocationView,
  OfflineInfo,
} from '@/ipc/types';

/** The one location of a folder opened with «Abrir carpeta». */
export function folderLocation(
  path: string,
  label: string,
  games: number,
  looseFiles = 0,
): LocationView {
  return {
    index: 0,
    id: null,
    label,
    path,
    main: true,
    state: 'online',
    read_at: null,
    games,
    loose_files: looseFiles,
    writable: true,
  };
}

/** The location an entry is on (0 when the fixture left it out). */
export function entryLocation(
  view: LibraryView,
  entry: EntryView,
): LocationView | undefined {
  return view.locations[entry.location ?? 0];
}

/** Whether `entry` is on a location whose files cannot be read now. */
export function entryOffline(view: LibraryView, entry: EntryView): boolean {
  const loc = entryLocation(view, entry);
  return loc !== undefined && loc.state !== 'online';
}

/** The locations of a library that are not connected now, in order. */
export function awayLocations(
  view: LibraryView | null | undefined,
): LocationView[] {
  if (!view?.library) return [];
  return view.locations.filter((l) => l.state !== 'online');
}

/** The view as a whole offline snapshot: every location of a library is
 * disconnected. The volume named is the first location's. */
export function viewOffline(
  view: LibraryView | null | undefined,
): OfflineInfo | null {
  if (!view?.library || view.locations.length === 0) return null;
  if (view.locations.some((l) => l.state === 'online')) return null;
  const first = view.locations[0]!;
  return { volume: first.label, read_at: first.read_at ?? 0 };
}
