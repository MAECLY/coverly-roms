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

/** The library has two or more locations: the location tab, facet and
 * grouping are offered (library A.2 D46/D47). */
export function multiLocation(view: LibraryView | null | undefined): boolean {
  return Boolean(view?.library) && (view?.locations.length ?? 0) >= 2;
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

/** One place with loose files «Organizar sueltos» can start from. */
export interface LooseFilesPlace {
  path: string;
  /** The location's label; the folder's path in folder mode. */
  label: string;
  count: number;
}

/**
 * Every connected location holding loose files, in location order
 * (library A.2 D58): two or more make «Organizar sueltos» a menu. In
 * folder mode, the folder itself when it has some.
 */
export function looseFilesLocations(
  view: LibraryView | null | undefined,
): LooseFilesPlace[] {
  if (!view) return [];
  if (!view.library)
    return view.loose_files > 0
      ? [{ path: view.root, label: view.root, count: view.loose_files }]
      : [];
  return view.locations
    .filter((l) => l.state === 'online' && l.loose_files > 0)
    .map((l) => ({ path: l.path, label: l.label, count: l.loose_files }));
}

/**
 * Where «Duplicados» looks: the main location when it is connected, else
 * the first connected one (duplicates across locations come later); the
 * folder itself in folder mode. `null` when no location is connected.
 */
export function duplicatesRoot(
  view: LibraryView | null | undefined,
): string | null {
  if (!view) return null;
  if (!view.library) return view.root;
  const online = view.locations.filter((l) => l.state === 'online');
  const at = online.find((l) => l.main) ?? online[0];
  return at ? at.path : null;
}
