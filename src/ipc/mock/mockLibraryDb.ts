/**
 * The library database of the mock backend (library spec §7.2): one
 * library with roots in every state, imports recorded through the mock
 * organise, and a corrupt database to restore. `?mockLibrary=none |
 * two-roots | two-locations | fresh | all-offline | corrupt | newer` picks the
 * scenario (default `two-roots`); `all-offline` disconnects the main root
 * too, so nothing can take an import; `two-locations` has TinyExt
 * connected (a fill spans both, library A.2 D53); `fresh` is a library
 * just made with «Empiezo de cero»: system folders and no game (D52).
 */
import type { Backend } from '../backend';
import { BackendError } from '../errors';
import type {
  ImportCounts,
  ImportMode,
  ImportSummary,
  LibraryBackup,
  LibraryHome,
  LibraryRoot,
  LibraryView,
  LocationView,
  LocationsEvent,
  OrganizeJobView,
  PathCheck,
  RootState,
  StructureUndo,
  SystemView,
  OrganizeRequest,
  RootInvalidWhy,
} from '../types';
import { FIXTURE_SYSTEMS, generateLibrary } from './fixture';
import { MOCK_DEVICE } from './mockOrganize';

export type MockLibraryScenario =
  | 'none'
  | 'two-roots'
  | 'two-locations'
  /** As `two-roots`, with covers kept in a device's layout. */
  | 'device-covers'
  /** Folders open with pictures their frontend does not see, or as a
   * muOS card without a catalogue (`mockMisplaced.ts`). */
  | 'misplaced-covers'
  | 'muos-new-card'
  | 'fresh'
  | 'all-offline'
  | 'corrupt'
  | 'newer'
  // «Almacenamiento» (`mockStorage.ts`): two connected locations.
  | 'one-disk-two-locations'
  | 'unmeasured'
  | 'twelve-thousand'
  | 'pause-on-move';
export const MOCK_LIBRARY_SCENARIOS: readonly MockLibraryScenario[] = [
  'none',
  'two-roots',
  'two-locations',
  'device-covers',
  'misplaced-covers',
  'muos-new-card',
  'fresh',
  'all-offline',
  'corrupt',
  'newer',
  'one-disk-two-locations',
  'unmeasured',
  'twelve-thousand',
  'pause-on-move',
];

/** Where «Empiezo de cero» proposes the library in the mock. */
export const MOCK_FRESH_LOCATION = '/Users/me/Documents/ROMs';
/** The system folders of the `fresh` scenario (no game in them). */
export const MOCK_FRESH_SYSTEMS = ['snes', 'gba', 'ps4'] as const;

/** The main root: the owner's library on the startup disk. */
export const MOCK_LIBRARY_HOME = '/Users/demo/Documents/ROMS';
/** The second root, on a drive that is not connected. */
export const MOCK_LIBRARY_ARCADE = '/Volumes/TinyExt/Arcade';
/** The main root's fixture (seed, count): what it opens with. */
export const MOCK_LIBRARY_FIXTURE = { seed: 21, count: 1_200 } as const;
export { MOCK_DEVICE };

const HOME_DIR = '/Users/demo';
const LIBRARY_ID = 'lib-mock-1';
const MAIN_ID = 'root-main';
const ARCADE_ID = 'root-arcade';

/** A small stable hash (FNV-1a) for mock game ids. */
export function mockHash(text: string): number {
  let h = 0x811c9dc5;
  for (let i = 0; i < text.length; i += 1) {
    h ^= text.charCodeAt(i);
    h = Math.imul(h, 0x01000193) >>> 0;
  }
  return h;
}

/** `?mockLibrary=`, else `two-roots`. */
export function readMockLibrary(): MockLibraryScenario {
  try {
    const v = new URLSearchParams(window.location.search).get('mockLibrary');
    return (MOCK_LIBRARY_SCENARIOS as readonly (string | null)[]).includes(v)
      ? (v as MockLibraryScenario)
      : 'two-roots';
  } catch {
    return 'two-roots';
  }
}

export interface MockLibraryHost {
  /** Unix seconds that dates are relative to. */
  now: number;
  /** Opens a connected root like «Abrir carpeta». */
  open(path: string): Promise<LibraryView>;
  /** Drops the open library and answers the new generation. */
  closeSession(): number;
  /** Installs `view` as the open library (the merged view of every
   * location, like Rust's session). */
  install?(view: LibraryView): void;
  /** The connected locations changed (the open library's view follows). */
  locationsChanged?(generation: number, locations: LocationView[]): void;
}

export type MockLibraryApi = Pick<
  Backend,
  | 'libraryHome'
  | 'createLibrary'
  | 'addLibraryRoot'
  | 'removeLibraryRoot'
  | 'locateLibraryRoot'
  | 'pickLibraryRoot'
  | 'openLibraryRoot'
  | 'openMyLibrary'
  | 'refreshLocation'
  | 'onLibraryLocations'
  | 'probeLibraryFolder'
  | 'createLibraryStructure'
  | 'addLibraryLocation'
  | 'updateLocationPath'
  | 'checkLocationPath'
  | 'undoLibraryStructure'
  | 'defaultFreshLocation'
  | 'libraryBackups'
  | 'restoreLibraryBackup'
> & {
  /** Like Rust (D23): an import request with the library's layout,
   * target and preset; throws the refusals. Other requests pass as they
   * are. */
  importRequest(req: OrganizeRequest): OrganizeRequest;
  /** Like Rust's claim: records the import of plan `planId`'s apply. */
  claimImport(planId: number): void;
  /** Remembers that plan `planId` is an import. */
  notePlan(planId: number, req: OrganizeRequest): void;
  /** An organise apply ended: its import row follows. */
  applyEnded(view: OrganizeJobView): void;
  /** An organise job was undone: its import row follows. */
  undone(job: string): void;
  /** Plugs or unplugs the location labelled `label` (E2E and
   * screenshots: `window.__coverlyMock.setLocation`), announced like
   * the backend's monitor. */
  setLocation(label: string, state: 'online' | 'offline', path?: string): void;
  /** The roots as they are now; empty without a library. */
  roots(): LibraryRoot[];
  setMainRoot(id: string): void;
  /** Takes root `id` out, games or not. */
  dropRoot(id: string): void;
  /** Whether location `id` is connected now (jobs check it between
   * items, like Rust's monitor). */
  locationState(id: string): RootState | undefined;
  /** Structure jobs written by «Empiezo de cero», for the history. */
  structureJobs(): {
    job: string;
    root: string;
    created_at: number;
    entries: number;
    undone: boolean;
  }[];
};

interface Row {
  summary: ImportSummary;
  planId: number | null;
}

interface PlanImport {
  rootId: string;
  mode: ImportMode;
  source: string;
}

/** A root's snapshot, for the offline view. */
interface SnapshotGame {
  system: string;
  folder: string;
  name: string;
  ext: string;
  size: number;
}

const ARCADE_SNAPSHOT: readonly SnapshotGame[] = [
  { system: 'mame', folder: 'MAME', name: 'pacman', ext: 'zip', size: 22_000 },
  { system: 'mame', folder: 'MAME', name: 'galaga', ext: 'zip', size: 38_000 },
  {
    system: 'neogeo',
    folder: 'NEOGEO',
    name: 'mslug',
    ext: 'zip',
    size: 9_400_000,
  },
];

const ZERO_COUNTS: ImportCounts = {
  copied: 0,
  moved: 0,
  in_library: 0,
  skipped: 0,
  failed: 0,
};

/** The coverly-library folder of system `id` in the mock. */
function folderOf(id: string): string {
  return (
    FIXTURE_SYSTEMS.find((s) => s.id === id)?.folder ??
    { ps4: 'PS4', snes: 'SFC', gba: 'GBA' }[id] ??
    id.toUpperCase()
  );
}

/** The system a coverly-library folder holds in the mock. */
function systemOf(folder: string): { id: string; name: string } {
  const f = FIXTURE_SYSTEMS.find((s) => s.folder === folder);
  if (f) return { id: f.id, name: f.name };
  if (folder === 'PS4') return { id: 'ps4', name: 'PlayStation 4' };
  if (folder === 'SFC') return { id: 'snes', name: 'Super Nintendo' };
  return { id: folder.toLowerCase(), name: folder };
}

/** Path `p` is `root` or inside it. */
const within = (p: string, root: string) =>
  p === root || p.startsWith(`${root.replace(/\/+$/, '')}/`);

export function createMockLibraryDb(
  host: MockLibraryHost,
  scenario: MockLibraryScenario = readMockLibrary(),
): MockLibraryApi {
  const now = host.now;
  const day = 86_400;
  let corrupt = scenario === 'corrupt' || scenario === 'newer';
  let library: LibraryHome['library'] = null;
  let roots: LibraryRoot[] = [];
  const rows: Row[] = [];
  const plans = new Map<number, PlanImport>();
  /** Games per system of the main root's fixture. */
  const fixtureShelf = (() => {
    const lib = generateLibrary({
      seed: MOCK_LIBRARY_FIXTURE.seed,
      count: MOCK_LIBRARY_FIXTURE.count,
      root: MOCK_LIBRARY_HOME,
      generation: 0,
      now,
    });
    return lib.systems
      .filter((s) => s.system_id)
      .map((s) => ({ id: s.system_id!, games: s.roms }));
  })();
  /** Games added to the shelf by imports, per system. */
  const imported = new Map<string, number>();

  const backups: LibraryBackup[] = [
    {
      name: 'library-20261218-091500.sqlite3',
      created_at: now - 2 * 3600,
      bytes: 409_600,
    },
    {
      name: 'library-20261217-090000.sqlite3',
      created_at: now - day - 3600,
      bytes: 401_408,
    },
  ];

  function seedTwoRoots() {
    library = {
      id: LIBRARY_ID,
      name: 'Mi biblioteca',
      layout: 'coverly-library',
    };
    const mainGames = fixtureShelf.reduce((n, s) => n + s.games, 0);
    roots = [
      {
        id: MAIN_ID,
        label: 'Macintosh HD',
        path: MOCK_LIBRARY_HOME,
        state: 'online',
        main: true,
        games: mainGames,
        bytes: mainGames * 18_000_000,
        last_scan_at: now - 3600,
        writable: true,
      },
      {
        id: ARCADE_ID,
        label: 'TinyExt',
        path: MOCK_LIBRARY_ARCADE,
        state: 'offline',
        main: false,
        games: ARCADE_SNAPSHOT.length,
        bytes: ARCADE_SNAPSHOT.reduce((n, g) => n + g.size, 0),
        last_scan_at: now - 3 * day,
        writable: false,
      },
    ];
    rows.length = 0;
    rows.push({
      planId: null,
      summary: {
        id: 'import-mock-1',
        mode: 'copy',
        status: 'done',
        job: null,
        root_id: MAIN_ID,
        source: MOCK_DEVICE,
        counts: { ...ZERO_COUNTS, copied: 41, in_library: 3 },
        started_at: now - 2 * day,
        finished_at: now - 2 * day + 60,
      },
    });
  }
  /** System folders made by «Empiezo de cero» (or the `fresh` seed),
   * by root id: listed with no game (A.2 D52). */
  const emptyFolders = new Map<string, string[]>();
  /** «Empiezo de cero» jobs, for the history and their undo. */
  const structures: {
    job: string;
    root: string;
    rootId: string;
    created_at: number;
    folders: string[];
    undone: boolean;
  }[] = [];
  if (
    [
      'two-roots',
      'device-covers',
      'misplaced-covers',
      'muos-new-card',
    ].includes(scenario)
  )
    seedTwoRoots();
  if (
    scenario === 'two-locations' ||
    scenario === 'one-disk-two-locations' ||
    scenario === 'unmeasured' ||
    scenario === 'twelve-thousand' ||
    scenario === 'pause-on-move'
  ) {
    seedTwoRoots();
    const oneDisk = scenario === 'one-disk-two-locations';
    roots = roots.map((r) =>
      r.id === ARCADE_ID
        ? {
            ...r,
            state: 'online',
            writable: true,
            ...(oneDisk && {
              label: 'Macintosh HD',
              path: `${HOME_DIR}/Arcade`,
            }),
          }
        : r,
    );
  }
  if (scenario === 'fresh') {
    library = {
      id: LIBRARY_ID,
      name: 'Mi biblioteca',
      layout: 'coverly-library',
    };
    roots = [
      {
        id: MAIN_ID,
        label: 'Macintosh HD',
        path: MOCK_FRESH_LOCATION,
        state: 'online',
        main: true,
        games: 0,
        bytes: 0,
        last_scan_at: now - 60,
        writable: true,
      },
    ];
    emptyFolders.set(MAIN_ID, MOCK_FRESH_SYSTEMS.map(folderOf));
  }
  if (scenario === 'all-offline') {
    seedTwoRoots();
    roots = roots.map((r) => ({ ...r, state: 'offline', writable: false }));
  }

  function home(): LibraryHome {
    if (corrupt) {
      const [newest] = backups;
      throw new BackendError(
        scenario === 'newer' ? 'library-newer' : 'library-corrupt',
        undefined,
        undefined,
        newest
          ? { name: newest.name, created_at: newest.created_at }
          : undefined,
      );
    }
    if (!library) {
      return {
        library: null,
        roots: [],
        systems: [],
        recent_imports: [],
        suggestion: MOCK_LIBRARY_HOME,
      };
    }
    const shelf = new Map<string, number>();
    if (roots.some((r) => r.id === MAIN_ID)) {
      for (const s of fixtureShelf) shelf.set(s.id, s.games);
    }
    if (roots.some((r) => r.id === ARCADE_ID)) {
      for (const g of ARCADE_SNAPSHOT)
        shelf.set(g.system, (shelf.get(g.system) ?? 0) + 1);
    }
    for (const [id, n] of imported) shelf.set(id, (shelf.get(id) ?? 0) + n);
    return {
      library: { ...library },
      roots: roots.map((r) => ({ ...r })),
      systems: [...shelf]
        .filter(([, n]) => n > 0)
        .map(([id, games]) => ({ id, games }))
        .sort((a, b) => b.games - a.games || a.id.localeCompare(b.id)),
      recent_imports: rows
        .map((r) => ({ ...r.summary }))
        .sort((a, b) => b.started_at - a.started_at)
        .slice(0, 5),
    };
  }

  function invalid(why: RootInvalidWhy): never {
    throw new BackendError('root-invalid', why);
  }

  /** Like Rust's `check_folder` (D10), on mock paths. */
  function checkRoot(path: string, others: readonly string[]) {
    if (!path.startsWith('/') || path.endsWith('.gba')) invalid('not-a-folder');
    if (path.split('/').filter(Boolean).length === 0) invalid('system-root');
    if (path === HOME_DIR) invalid('home');
    if (path.includes('/Library/Application Support/')) invalid('app-dir');
    if (others.some((o) => within(path, o) || within(o, path)))
      invalid('nested');
  }

  function requireLibrary() {
    if (corrupt) home();
    if (!library) throw new BackendError('bad-request', 'no library');
    return library;
  }

  function root(id: string): LibraryRoot {
    const r = roots.find((x) => x.id === id);
    if (!r) throw new BackendError('bad-request', 'unknown root');
    return r;
  }

  /** The drive a mock path is on. */
  const driveOf = (path: string) =>
    path.startsWith('/Volumes/') ? path.split('/')[2]! : 'Macintosh HD';

  /** Like Rust: one location per disk (storage spec S1). */
  function checkDisk(path: string) {
    const taken = roots.find((r) => (r.label ?? '') === driveOf(path));
    if (!taken) return;
    const label = taken.label ?? taken.path;
    throw new BackendError(
      'disk-has-location',
      label,
      undefined,
      undefined,
      taken.id,
      taken.path,
    );
  }

  let nextRoot = 1;
  let nextImport = 1;

  const newRoot = (path: string, main: boolean): LibraryRoot => ({
    id: `root-new-${nextRoot++}`,
    path,
    state: 'online',
    main,
    games: 0,
    bytes: 0,
    last_scan_at: null,
    writable: true,
    label: driveOf(path),
  });

  function snapshotView(r: LibraryRoot, generation: number): LibraryView {
    const folders = [...new Set(ARCADE_SNAPSHOT.map((g) => g.folder))];
    const systems = folders.map((folder, index) => {
      const games = ARCADE_SNAPSHOT.filter((g) => g.folder === folder);
      return {
        index,
        folder,
        dir: folder,
        system_id: games[0]!.system,
        name: folder === 'MAME' ? 'Arcade (MAME)' : 'Neo Geo',
        roms: games.length,
      };
    });
    return {
      generation,
      root: r.path,
      name: r.path.split('/').pop() ?? r.path,
      profile: {
        id: library!.layout,
        name: 'Coverly library',
        media: [],
        detected: false,
        evidence: [],
        fitted: false,
        gamelist: false,
      },
      systems,
      entries: ARCADE_SNAPSHOT.map((g, id) => ({
        id,
        system: folders.indexOf(g.folder),
        rel_path: `${g.folder}/${g.name}.${g.ext}`,
        dir: g.folder,
        name: g.name,
        ext: g.ext,
        size: g.size,
        mtime: (r.last_scan_at ?? now) - day,
        regions: [],
        // A connected location's games can take a cover (a fill across
        // locations writes there); an offline one shows what was read.
        art: {
          cover: r.state === 'online' ? 'missing' : 'unsupported',
          screenshot: 'unsupported',
          title: 'unsupported',
        },
      })),
      warnings: [],
      scan_ms: 0,
      loose_files: 0,
      library: { id: library!.id, name: library!.name },
      locations: [rootLocation(r, ARCADE_SNAPSHOT.length)],
    };
  }

  /** A root as the one location of a view (the merged view of every
   * location comes with `open_my_library`). */
  function rootLocation(r: LibraryRoot, games: number): LocationView {
    return {
      index: 0,
      id: r.id,
      label: r.label ?? r.path.split('/').pop() ?? r.path,
      path: r.path,
      main: r.main,
      state: r.state,
      read_at: r.state === 'online' ? null : (r.last_scan_at ?? 0),
      games,
      loose_files: 0,
      writable: r.state === 'online' && r.writable,
    };
  }

  /** An empty location made by «Empiezo de cero»: its system folders,
   * no game (A.2 D52). */
  function emptyView(r: LibraryRoot, generation: number): LibraryView {
    const folders = emptyFolders.get(r.id) ?? [];
    const systems: SystemView[] = folders.map((folder, index) => {
      const sys = systemOf(folder);
      return {
        index,
        folder,
        dir: folder,
        system_id: sys.id,
        name: sys.name,
        roms: 0,
      };
    });
    return {
      generation,
      root: r.path,
      name: r.path.split('/').pop() ?? r.path,
      profile: {
        id: library!.layout,
        name: 'Coverly library',
        media: ['cover', 'screenshot', 'title'],
        detected: false,
        evidence: [],
        fitted: false,
        gamelist: false,
      },
      systems,
      entries: [],
      warnings: [],
      scan_ms: 0,
      loose_files: 0,
      library: { id: library!.id, name: library!.name },
      locations: [rootLocation(r, 0)],
    };
  }

  /** The view last opened with `openMyLibrary`, for live events. */
  let merged: LibraryView | null = null;
  const locationListeners = new Set<(e: LocationsEvent) => void>();

  /** Like Rust's merge (A.2 D27): the connected locations scanned, the
   * others from their snapshot; systems merged by id, ids offset. */
  async function openMy(): Promise<LibraryView> {
    const lib = requireLibrary();
    const ordered = [...roots].sort((a, b) => Number(b.main) - Number(a.main));
    const first = ordered.find((r) => r.state === 'online');
    let view: LibraryView;
    if (first && emptyFolders.has(first.id)) {
      view = emptyView(first, host.closeSession());
    } else if (first) {
      const opened = await host.open(first.path);
      view = {
        ...opened,
        entries: opened.entries.map((e) => ({ ...e, location: 0 })),
        locations: [],
      };
    } else {
      view = {
        ...snapshotView(ordered[0]!, host.closeSession()),
        entries: [],
        systems: [],
      };
    }
    const locations: LocationView[] = [];
    const parts = first
      ? [first, ...ordered.filter((r) => r !== first)]
      : ordered;
    parts.forEach((r, index) => {
      if (index === 0 && first) {
        locations.push({
          ...rootLocation(r, view.entries.length),
          index,
          loose_files: view.loose_files,
          ...(scenario === 'device-covers'
            ? {
                other_covers: {
                  layout: 'anbernic-stock',
                  name: 'Anbernic (stock)',
                  games: 812,
                },
              }
            : {}),
        });
        return;
      }
      const snap = snapshotView(r, view.generation);
      const offset = view.entries.length;
      const map = snap.systems.map((s) => {
        const i = view.systems.findIndex(
          (m) => m.system_id !== null && m.system_id === s.system_id,
        );
        if (i >= 0) {
          view.systems[i] = {
            ...view.systems[i]!,
            roms: view.systems[i]!.roms + s.roms,
          };
          return i;
        }
        view.systems.push({ ...s, index: view.systems.length });
        return view.systems.length - 1;
      });
      view.entries.push(
        ...snap.entries.map((e) => ({
          ...e,
          id: e.id + offset,
          system: map[e.system] ?? e.system,
          location: index,
        })),
      );
      locations.push({ ...rootLocation(r, snap.entries.length), index });
    });
    // Like Rust (tanda 3.3 §7.1): every entry carries its library game
    // id and when the library first saw it.
    const rootIds = parts.map((r) => r.id);
    view.entries = view.entries.map((e) => {
      const key = `${rootIds[e.location ?? 0] ?? MAIN_ID}:${e.rel_path}`;
      const h = mockHash(key);
      return {
        ...e,
        game_id: `g-${h.toString(36)}`,
        added: host.now - (h % 120) * 86_400 - (h % 3_600),
      };
    });
    merged = {
      ...view,
      name: lib.name,
      library: { id: lib.id, name: lib.name },
      locations,
    };
    host.install?.(merged);
    return merged;
  }

  // `path`: the drive came back at another mount point (`/Volumes/X 1`),
  // re-associated by its volume like Rust's monitor (A.2 §29).
  function setLocation(
    label: string,
    state: 'online' | 'offline',
    path?: string,
  ) {
    const r = roots.find((x) => x.label === label);
    if (!r || r.state === state) return;
    const from = r.state;
    const at = path ?? r.path;
    roots = roots.map((x) =>
      x.id === r.id
        ? { ...x, state, path: at, writable: state === 'online' }
        : x,
    );
    const locations = (merged?.locations ?? []).map((l) =>
      l.id === r.id
        ? {
            ...l,
            state,
            path: path ?? l.path,
            writable: state === 'online' && l.writable,
          }
        : l,
    );
    if (merged) {
      merged = { ...merged, locations };
      host.locationsChanged?.(merged.generation, locations);
    }
    const event: LocationsEvent = {
      generation: merged?.generation ?? null,
      locations,
      changed: [{ id: r.id, from, to: state }],
    };
    for (const cb of locationListeners) cb(event);
  }

  return {
    setLocation,
    roots: () => (library ? roots.map((r) => ({ ...r })) : []),
    setMainRoot(id) {
      roots = roots.map((r) => ({ ...r, main: r.id === id }));
    },
    dropRoot(id) {
      const main = roots.find((r) => r.id === id)?.main;
      roots = roots.filter((r) => r.id !== id);
      if (main && roots[0]) roots[0] = { ...roots[0], main: true };
    },
    locationState: (id) => roots.find((r) => r.id === id)?.state,
    structureJobs: () =>
      structures.map((x) => ({
        job: x.job,
        root: x.root,
        created_at: x.created_at,
        entries: x.folders.length,
        undone: x.undone,
      })),
    async checkLocationPath(id, path): Promise<PathCheck> {
      await Promise.resolve();
      requireLibrary();
      const r = root(id);
      if (r.state === 'online')
        throw new BackendError('location-online', r.path);
      if (!path.startsWith('/')) invalid('not-a-folder');
      // Like Rust: the last snapshot's games looked for at the new folder.
      // The mock finds them when the folder keeps the location's name.
      const name = r.path.split('/').pop() ?? '';
      const sampled = r.id === ARCADE_ID ? ARCADE_SNAPSHOT.length : r.games;
      const found = path.split('/').pop() === name ? sampled : 0;
      const drive = path.startsWith('/Volumes/')
        ? (path.split('/')[2] ?? null)
        : 'Macintosh HD';
      return {
        found,
        sampled,
        accepted: sampled === 0 || found * 100 >= sampled * 80,
        old_path: r.path,
        new_path: path,
        same_volume: drive === (r.label ?? null),
        volume_label: drive,
      };
    },
    async undoLibraryStructure(job): Promise<StructureUndo> {
      await Promise.resolve();
      const x = structures.find((s) => s.job === job && !s.undone);
      if (!x)
        throw new BackendError(
          'bad-request',
          `${job} is not a structure job to undo`,
        );
      x.undone = true;
      // Folders the mock filled since (an import) are kept.
      const r = roots.find((y) => y.id === x.rootId);
      const kept = r && r.games > 0 ? 1 : 0;
      emptyFolders.delete(x.rootId);
      return { removed: x.folders.length - kept, kept };
    },
    openMyLibrary: openMy,
    async refreshLocation(generation, id) {
      if (!merged || merged.generation !== generation)
        throw new BackendError('stale-library');
      const r = root(id);
      if (r.state !== 'online')
        throw new BackendError('location-offline', r.label ?? r.path);
      return openMy();
    },
    onLibraryLocations(cb) {
      locationListeners.add(cb);
      return Promise.resolve(() => {
        locationListeners.delete(cb);
      });
    },
    async probeLibraryFolder(path) {
      await Promise.resolve();
      const known = within(path, MOCK_LIBRARY_HOME);
      return {
        path,
        games: known ? fixtureShelf.reduce((n, x) => n + x.games, 0) : 0,
        systems: known ? fixtureShelf.map((x) => ({ ...x })) : [],
      };
    },
    async createLibraryStructure(name, layout, location, systems) {
      // Like Rust: a folder with files is refused (the mock's own
      // library folder is the one with files).
      if (
        within(location, MOCK_LIBRARY_HOME) ||
        within(MOCK_LIBRARY_HOME, location)
      )
        throw new BackendError('structure-exists', location);
      const made = await this.createLibrary(name, layout, [location]);
      const main = roots.find((r) => r.main)!;
      const folders = [...new Set(systems.map(folderOf))].sort((a, b) =>
        a.localeCompare(b),
      );
      emptyFolders.set(main.id, folders);
      const job = `structure-mock-${structures.length + 1}`;
      structures.push({
        job,
        root: location,
        rootId: main.id,
        created_at: now + structures.length + 1,
        folders,
        undone: false,
      });
      return { home: made, job };
    },
    async addLibraryLocation(path) {
      const match = roots.find(
        (r) => r.state !== 'online' && within(path, r.path),
      );
      if (match)
        throw new BackendError(
          'location-matches',
          match.label ?? match.path,
          undefined,
          undefined,
          match.id,
        );
      return this.addLibraryRoot(path);
    },
    async updateLocationPath(id, path) {
      requireLibrary();
      const r = root(id);
      if (r.state === 'online')
        throw new BackendError('location-online', r.path);
      roots = roots.map((x) =>
        x.id === id ? { ...x, path, state: 'online', writable: true } : x,
      );
      return Promise.resolve().then(home);
    },
    defaultFreshLocation: () => Promise.resolve('/Users/me/Documents/ROMs'),
    libraryHome: () => Promise.resolve().then(home),
    async createLibrary(name, layout, paths) {
      if (corrupt) home();
      if (library) throw new BackendError('library-exists');
      const trimmed = name.trim();
      if (!trimmed || trimmed.length > 80)
        throw new BackendError('bad-request', 'name');
      if (paths.length === 0) invalid('not-a-folder');
      if (layout !== 'coverly-library')
        throw new BackendError('unknown-profile', layout);
      const accepted: string[] = [];
      for (const p of paths) {
        checkRoot(p, accepted);
        const same = accepted.find((o) => driveOf(o) === driveOf(p));
        if (same) throw new BackendError('disk-has-location', driveOf(same));
        accepted.push(p);
      }
      library = { id: LIBRARY_ID, name: trimmed, layout };
      roots = accepted.map((p, i) => newRoot(p, i === 0));
      return home();
    },
    async addLibraryRoot(path) {
      requireLibrary();
      checkRoot(
        path,
        roots.map((r) => r.path),
      );
      checkDisk(path);
      roots = [...roots, newRoot(path, false)];
      return home();
    },
    async removeLibraryRoot(id) {
      requireLibrary();
      const r = root(id);
      if (r.games > 0) throw new BackendError('root-has-games');
      roots = roots.filter((x) => x.id !== id);
      if (r.main && roots[0]) roots[0] = { ...roots[0], main: true };
      return home();
    },
    async locateLibraryRoot(id, path) {
      requireLibrary();
      const r = root(id);
      if (
        !path
          .split('/')
          .pop()
          ?.includes(r.path.split('/').pop() ?? '')
      )
        throw new BackendError('root-mismatch');
      roots = roots.map((x) =>
        x.id === id
          ? { ...x, path, state: 'online', writable: true, last_scan_at: now }
          : x,
      );
      return home();
    },
    async pickLibraryRoot(id, path) {
      requireLibrary();
      const r = root(id);
      if (!(r.candidates ?? []).includes(path))
        throw new BackendError('root-mismatch');
      roots = roots.map((x) =>
        x.id === id
          ? { ...x, path, state: 'online', candidates: [], writable: true }
          : x,
      );
      return home();
    },
    async openLibraryRoot(id) {
      requireLibrary();
      const r = root(id);
      if (r.state === 'missing') throw new BackendError('root-missing');
      if (r.state === 'ambiguous') throw new BackendError('root-ambiguous');
      if (r.state === 'offline') return snapshotView(r, host.closeSession());
      const view = await host.open(r.path);
      roots = roots.map((x) => (x.id === id ? { ...x, last_scan_at: now } : x));
      return {
        ...view,
        library: { id: library!.id, name: library!.name },
        locations: [
          {
            ...rootLocation(r, view.entries.length),
            loose_files: view.loose_files,
          },
        ],
      };
    },
    libraryBackups: () => Promise.resolve(backups.map((b) => ({ ...b }))),
    async restoreLibraryBackup(name) {
      if (!backups.some((b) => b.name === name))
        throw new BackendError('bad-request', 'unknown backup');
      corrupt = false;
      seedTwoRoots();
      return home();
    },
    importRequest(req) {
      if (!req.import) return req;
      const lib = requireLibrary();
      const r = root(req.import.root_id);
      if (r.state === 'ambiguous') throw new BackendError('root-ambiguous');
      if (r.state !== 'online') throw new BackendError('root-missing');
      for (const x of roots) {
        if (within(req.source, x.path))
          throw new BackendError('source-inside-library');
        if (within(x.path, req.source))
          throw new BackendError('library-inside-source');
      }
      if (!r.writable) throw new BackendError('root-read-only');
      const mode: ImportMode = req.mode === 'move' ? 'move' : 'copy';
      return {
        ...req,
        layout: lib.layout,
        target: r.path,
        flat: true,
        mode,
        duplicates: mode === 'copy' ? 'report' : (req.duplicates ?? null),
        game_folders: null,
      };
    },
    notePlan(planId, req) {
      if (!req.import) return;
      plans.set(planId, {
        rootId: req.import.root_id,
        mode: req.mode === 'move' ? 'move' : 'copy',
        source: req.source,
      });
    },
    claimImport(planId) {
      const p = plans.get(planId);
      if (!p) return;
      if (rows.some((r) => r.summary.status === 'applying'))
        throw new BackendError('import-running');
      rows.push({
        planId,
        summary: {
          id: `import-mock-${++nextImport}`,
          mode: p.mode,
          status: 'applying',
          job: null,
          root_id: p.rootId,
          source: p.source,
          counts: null,
          started_at: now + nextImport,
          finished_at: null,
        },
      });
    },
    applyEnded(view) {
      const row = rows.find(
        (r) => r.planId === view.plan_id && r.summary.status === 'applying',
      );
      if (!row || view.state === 'applying') return;
      const report = view.report;
      const counts: ImportCounts = report
        ? {
            copied: report.copied,
            moved: report.moved,
            in_library: 0,
            skipped: report.skipped,
            failed: report.failed,
          }
        : ZERO_COUNTS;
      row.summary = {
        ...row.summary,
        job: view.job,
        status:
          view.state === 'paused'
            ? 'paused'
            : view.state === 'done'
              ? 'done'
              : 'failed',
        counts,
        finished_at: now + nextImport + 30,
      };
      const added = counts.copied + counts.moved;
      roots = roots.map((r) =>
        r.id === row.summary.root_id
          ? { ...r, games: r.games + added, last_scan_at: now }
          : r,
      );
      if (added > 0) imported.set('gba', (imported.get('gba') ?? 0) + added);
    },
    undone(job) {
      const row = rows.find((r) => r.summary.job === job);
      if (!row || row.summary.status === 'undone') return;
      const added =
        (row.summary.counts?.copied ?? 0) + (row.summary.counts?.moved ?? 0);
      row.summary = { ...row.summary, status: 'undone' };
      roots = roots.map((r) =>
        r.id === row.summary.root_id
          ? { ...r, games: Math.max(0, r.games - added) }
          : r,
      );
      imported.set('gba', Math.max(0, (imported.get('gba') ?? 0) - added));
    },
  };
}
