/**
 * «Almacenamiento» of the mock backend (storage spec §6): the games of the
 * mock library with their sizes by part, moves between its locations, old
 * updates and demos to set aside. `?mockLibrary=` picks the scenario:
 * `two-locations` (two disks), `one-disk-two-locations`, `all-offline`,
 * `unmeasured`, `twelve-thousand`, `pause-on-move`.
 */
import type { Backend } from '../backend';
import { BackendError } from '../errors';
import type {
  GameStorage,
  HugeItem,
  JobHistoryItem,
  LibraryRoot,
  LocationProblems,
  LocationStorage,
  MovedUnit,
  MovePreview,
  OrganizeItemOutcome,
  OrganizeJobView,
  OrganizePlan,
  OrganizeProgressEvent,
  OrganizeReport,
  OrganizeUndoReport,
  OrganizeUndoView,
  PartSize,
  ReclaimItem,
  RefusedGame,
  RuleLeg,
  StoragePart,
  StorageView,
} from '../types';
import { STORAGE_PARTS } from '../types';
import { generateLibrary } from './fixture';
import {
  MOCK_LIBRARY_FIXTURE,
  MOCK_LIBRARY_HOME,
  mockHash,
  type MockLibraryScenario,
} from './mockLibraryDb';

const GB = 1_000_000_000;
const MB = 1_000_000;
const LARGE = 10 * GB;
const MAIN_ID = 'root-main';
const ARCADE_ID = 'root-arcade';

export interface MockStorageHost {
  scenario: MockLibraryScenario;
  /** Unix seconds. */
  now: number;
  tick(): Promise<void>;
  /** The library's roots now; empty without a library. */
  roots(): LibraryRoot[];
  setMain(id: string): void;
  /** Takes the root out, games or not. */
  removeRoot(id: string): void;
  /** Another job writes. */
  busy(): boolean;
}

export type MockStorageApi = Pick<
  Backend,
  | 'removeLibraryLocation'
  | 'libraryStorage'
  | 'setMainLocation'
  | 'setLocationRule'
  | 'clearLocationRule'
  | 'dismissDiskNotice'
  | 'locationProblems'
  | 'planMove'
  | 'applyMove'
  | 'reclaimSuggestions'
  | 'applyReclaim'
  | 'onOrganizeProgress'
  | 'onOrganizeChanged'
> & {
  isMoving(): boolean;
  owns(job: string): boolean;
  /** The rules per system, for an import. */
  rules(): Map<string, string>;
  history(): JobHistoryItem[];
  resume(job: string): Promise<OrganizeJobView>;
  undo(job: string): OrganizeUndoView;
  cancel(): void;
};

/** `organize::plan::rule_legs`: what an import left for each location. */
export function ruleLegs(plan: OrganizePlan): RuleLeg[] {
  const legs = new Map<string, RuleLeg>();
  for (const item of plan.items) {
    if (item.action !== 'left' || item.reason.kind !== 'other-location')
      continue;
    const id = item.reason.root_id;
    if (!id) continue;
    const leg = legs.get(id) ?? {
      root_id: id,
      systems: [],
      items: 0,
      bytes: 0,
    };
    leg.items += 1;
    leg.bytes += item.size;
    if (item.system_id && !leg.systems.includes(item.system_id))
      leg.systems.push(item.system_id);
    legs.set(id, leg);
  }
  return [...legs.values()];
}

interface Game extends GameStorage {
  /** Its place in the list, so an undo gives the same view. */
  pos: number;
  /** Files that can be set aside, by the suggestion that names them. */
  old?: { file: string; version: string; bytes: number; kept: string }[];
  demoOf?: string;
  licence?: string;
  /** Something is at its place in every other location. */
  taken?: boolean;
}

interface Journal {
  job: string;
  createdAt: number;
  kind: 'move' | 'reclaim';
  root: string;
  from?: string;
  to?: string;
  done: MovedUnit[];
  rest: { unit: MovedUnit; from: string }[];
  /** What each finished game was, for the undo. */
  before: Game[];
  complete: boolean;
  undone: boolean;
  /** Suggestions set aside (`reclaim`). */
  setAside: number;
  pausedOnce: boolean;
  location: string;
}

const part = (p: StoragePart, bytes: number, files = 1): PartSize => ({
  part: p,
  bytes: Math.round(bytes),
  files,
  shared: 0,
});

/** Folder games every view of the screen needs, invented. */
function special(): Game[] {
  const game = (
    root: string,
    system: string,
    folder: string,
    title: string,
    parts: PartSize[],
    extra: Partial<Game> = {},
  ): Game => ({
    id: `g-${mockHash(`${root}:${folder}/${title}`).toString(36)}`,
    title,
    system_id: system,
    root_id: root,
    rel_path: `${folder}/${title}`,
    kind: 'folder',
    bytes: parts.reduce((n, p) => n + p.bytes, 0),
    parts,
    measured: true,
    pos: 0,
    ...extra,
  });
  const up = (title: string, v: string) => `Updates/${title} [v${v}].nsp`;
  return [
    game(
      MAIN_ID,
      'switch',
      'Switch',
      'Aurora Tales',
      [
        part('base', 14.1 * GB),
        part('updates', 2.6 * GB, 3),
        part('dlc', 1.2 * GB, 4),
        part('mods', 140 * MB, 12),
        part('cheats', 20_000, 1),
        part('extras', 160 * MB, 31),
        part('art', 4 * MB, 3),
      ],
      {
        old: ['65536', '131072'].map((v) => ({
          file: up('Aurora Tales', v),
          version: v,
          bytes: 800 * MB,
          kept: up('Aurora Tales', '196608'),
        })),
      },
    ),
    game(MAIN_ID, 'ps3', 'PS3', 'Bright Circuit', [
      part('base', 11.8 * GB, 1204),
      part('updates', 900 * MB, 1),
      part('dlc', 200 * MB, 2),
      part('art', 2 * MB, 2),
    ]),
    game(
      MAIN_ID,
      'ps3',
      'PS3',
      'Night Harbor',
      [part('base', 7.4 * GB, 612), part('art', 2 * MB, 2)],
      { licence: 'Night Harbor.rap' },
    ),
    game(
      MAIN_ID,
      'switch',
      'Switch',
      'Paper Lanterns',
      [part('base', 3.1 * GB), part('art', 1 * MB)],
      { taken: true },
    ),
    game(MAIN_ID, 'ps4', 'PS4', 'Glass Orchard and the Long Road Home', [
      part('base', 48.7 * GB, 86),
      part('updates', 6.2 * GB, 1),
      part('dlc', 3.3 * GB, 2),
      part('art', 6 * MB, 3),
    ]),
    game(ARCADE_ID, 'ps3', 'PS3', 'Copper Valley', [
      part('base', 21.6 * GB, 2310),
      part('extras', 80 * MB, 6),
      part('art', 3 * MB, 2),
    ]),
    game(
      ARCADE_ID,
      'ps3',
      'PS3',
      'Copper Valley Demo',
      [part('demo', 1.4 * GB, 88)],
      { demoOf: 'PS3/Copper Valley' },
    ),
  ];
}

/** The fixture's games as storage rows; their ids are the library's. */
function fixtureGames(count: number, now: number): Game[] {
  const lib = generateLibrary({
    seed: MOCK_LIBRARY_FIXTURE.seed,
    count,
    root: MOCK_LIBRARY_HOME,
    generation: 0,
    now,
  });
  return lib.entries
    .filter((e) => lib.systems[e.system]?.system_id)
    .map((e) => {
      const parts = [part('base', e.size)];
      if (e.art.cover === 'present') parts.push(part('art', 240_000));
      return {
        id: `g-${mockHash(`${MAIN_ID}:${e.rel_path}`).toString(36)}`,
        title: e.name,
        system_id: lib.systems[e.system]!.system_id!,
        root_id: MAIN_ID,
        rel_path: e.rel_path,
        kind: 'file' as const,
        bytes: parts.reduce((n, p) => n + p.bytes, 0),
        parts,
        measured: true,
        pos: 0,
      };
    });
}

const ARCADE: [string, string, string, number][] = [
  ['mame', 'MAME/pacman.zip', 'pacman', 22_000],
  ['mame', 'MAME/galaga.zip', 'galaga', 38_000],
  ['neogeo', 'NEOGEO/mslug.zip', 'mslug', 9_400_000],
];

function sum(games: readonly Game[]): PartSize[] {
  const by = new Map<StoragePart, PartSize>();
  for (const p of games.flatMap((g) => g.parts)) {
    const s = by.get(p.part) ?? part(p.part, 0, 0);
    s.bytes += p.bytes;
    s.files += p.files;
    by.set(p.part, s);
  }
  return STORAGE_PARTS.flatMap((p) => by.get(p) ?? []);
}

export function createMockStorage(host: MockStorageHost): MockStorageApi {
  const { scenario, now } = host;
  let games: Game[] | null = null;
  /** The library as the scenario starts; made on first need. */
  function all(): Game[] {
    if (games) return games;
    if (scenario === 'none' || scenario === 'fresh') return (games = []);
    const count =
      scenario === 'twelve-thousand' ? 12_400 : MOCK_LIBRARY_FIXTURE.count;
    games = [
      ...special(),
      ...fixtureGames(count, now),
      ...ARCADE.map(([system_id, rel_path, title, bytes]): Game => ({
        id: `g-${mockHash(`${ARCADE_ID}:${rel_path}`).toString(36)}`,
        title,
        system_id,
        root_id: ARCADE_ID,
        rel_path,
        kind: 'file',
        bytes,
        parts: [part('base', bytes)],
        measured: true,
        pos: 0,
      })),
    ];
    const parts = scenario !== 'unmeasured';
    games = games.map((g, pos) => ({
      ...g,
      pos,
      ...(!parts && { parts: [], measured: false }),
    }));
    return games;
  }

  const oneDisk = scenario === 'one-disk-two-locations';
  let noticeSeen = false;
  const rules = new Map<string, string>();
  const plans = new Map<number, { preview: MovePreview; to: string }>();
  /** Far from the organise plans' ids: both share their events. */
  let seq = 1_000_000;
  const journals: Journal[] = [];
  let applying: { view: OrganizeJobView; cancel: boolean } | null = null;
  const progress = new Set<(e: OrganizeProgressEvent) => void>();
  const changed = new Set<(v: OrganizeJobView) => void>();
  const listen = <T>(set: Set<(v: T) => void>, cb: (v: T) => void) => {
    set.add(cb);
    return Promise.resolve(() => void set.delete(cb));
  };

  const labelOf = (r: LibraryRoot) => r.label ?? r.path.split('/').pop()!;
  const volumeOf = (r: LibraryRoot) => `uuid:${labelOf(r)}`;
  const ordered = () =>
    [...host.roots()].sort((a, b) => Number(b.main) - Number(a.main));
  /** Two locations of one disk are told apart by their folder. */
  function names(roots: readonly LibraryRoot[]): string[] {
    return roots.map((r) =>
      roots.filter((o) => labelOf(o) === labelOf(r)).length > 1
        ? `${labelOf(r)} (${r.path.split('/').pop()})`
        : labelOf(r),
    );
  }
  const nameOf = (id: string) => {
    const roots = ordered();
    return names(roots)[roots.findIndex((r) => r.id === id)] ?? id;
  };
  function root(id: string): LibraryRoot {
    const r = host.roots().find((x) => x.id === id);
    if (!r) throw new BackendError('bad-request', 'no such location');
    return r;
  }
  function online(id: string): LibraryRoot {
    const r = root(id);
    if (r.state !== 'online')
      throw new BackendError('location-offline', labelOf(r));
    return r;
  }

  /** Total and what other files take, fixed; the rest follows the games. */
  function disk(r: LibraryRoot, used: number) {
    const total = labelOf(r) === 'Macintosh HD' ? 994 * GB : 2_000 * GB;
    const other = labelOf(r) === 'Macintosh HD' ? 610 * GB : 1_100 * GB;
    return { total, other, free: total - other - used };
  }

  function location(r: LibraryRoot, label: string, position: number) {
    const roots = host.roots();
    const same = roots.filter((o) => volumeOf(o) === volumeOf(r));
    const own = all().filter((g) => g.root_id === r.id);
    const onDisk = all().filter((g) => same.some((o) => o.id === g.root_id));
    const bytes = own.reduce((n, g) => n + g.bytes, 0);
    const d = disk(
      r,
      onDisk.reduce((n, g) => n + g.bytes, 0),
    );
    const view: LocationStorage = {
      root: {
        id: r.id,
        position,
        main: r.main,
        state: r.state,
        path: r.state === 'online' ? r.path : null,
        last_path: r.path,
        label: r.label ?? null,
        volume_id: volumeOf(r),
        weak: false,
        candidates: r.candidates ?? [],
        games: own.length,
        bytes,
        last_scan_at: r.last_scan_at,
      },
      label,
      games: own.length,
      games_bytes: bytes,
      other_bytes: d.total - d.free - bytes,
      disk: { total: d.total, free: d.free },
      disk_seen_at: r.state === 'online' ? null : now - 3 * 86_400,
      shares_disk_with: same.filter((o) => o.id !== r.id).map((o) => o.id),
      parts: sum(own),
      unmeasured: own.filter((g) => !g.measured).length,
      writable: r.state === 'online' && r.writable,
    };
    return view;
  }

  function view(): StorageView {
    const roots = ordered();
    if (roots.length === 0) throw new BackendError('bad-request', 'no library');
    const ids = new Set(roots.map((r) => r.id));
    const mine = all().filter((g) => ids.has(g.root_id));
    const labels = names(roots);
    const bySystem = new Map<string, Game[]>();
    for (const g of mine) {
      const key = `${g.system_id}\n${g.root_id}`;
      bySystem.set(key, [...(bySystem.get(key) ?? []), g]);
    }
    const misplaced = [...rules].flatMap(([system_id, to]) => {
      const away = mine.filter(
        (g) => g.system_id === system_id && g.root_id !== to,
      );
      return away.length > 0
        ? [{ system_id, to, games: away.map((g) => g.id) }]
        : [];
    });
    return {
      locations: roots.map((r, i) => location(r, labels[i]!, i)),
      games: mine.map((g) => ({
        id: g.id,
        title: g.title,
        system_id: g.system_id,
        root_id: g.root_id,
        rel_path: g.rel_path,
        kind: g.kind,
        bytes: g.bytes,
        parts: g.parts.map((p) => ({ ...p })),
        measured: g.measured,
      })),
      systems: [...bySystem.values()].map((list) => ({
        system_id: list[0]!.system_id,
        root_id: list[0]!.root_id,
        games: list.length,
        bytes: list.reduce((n, g) => n + g.bytes, 0),
        parts: sum(list),
      })),
      notices:
        oneDisk && !noticeSeen && roots.length > 1
          ? [{ volume_id: volumeOf(roots[0]!), roots: roots.map((r) => r.id) }]
          : [],
      rules: [...rules].map(([system_id, root_id]) => ({ system_id, root_id })),
      misplaced,
    };
  }

  function refusal(g: Game, to: string): RefusedGame | null {
    const why = (reason: RefusedGame['reason'], more = {}): RefusedGame => ({
      game_id: g.id,
      title: g.title,
      reason,
      ...more,
    });
    const from = root(g.root_id);
    if (g.root_id === to) return why('same-location');
    if (from.state !== 'online')
      return why('offline', { label: labelOf(from) });
    if (!from.writable) return why('read-only', { label: labelOf(from) });
    if (g.licence && volumeOf(from) !== volumeOf(root(to)))
      return why('licence', { files: [g.licence] });
    if (g.taken) return why('taken', { path: g.rel_path });
    return null;
  }

  function largeOf(
    units: readonly MovedUnit[],
    to: LibraryRoot,
    free: number,
  ): MovePreview['large'] {
    const huge: HugeItem[] = units
      .filter((u) => u.size >= LARGE)
      .map((u) => {
        const g = all().find((x) => x.id === u.game_id)!;
        return {
          item: u.item,
          name: g.title,
          system: g.system_id,
          bytes: u.size,
          extract: false,
          followers: [],
        };
      });
    const bytes = units.reduce((n, u) => n + u.size, 0);
    const rest = bytes - huge.reduce((n, h) => n + h.bytes, 0);
    if (huge.length === 0 && rest < LARGE) return undefined;
    return {
      bytes,
      items: units.length,
      copies: false,
      free,
      volume: labelOf(to),
      huge,
      rest,
    };
  }

  function notBusy() {
    if (applying || host.busy()) throw new BackendError('job-running');
  }

  const emit = (v: OrganizeJobView) => changed.forEach((cb) => cb(v));

  const reportOf = (
    j: Journal,
    items: OrganizeItemOutcome[],
  ): OrganizeReport => ({
    job: j.job,
    moved: items.filter((i) => i.status === 'moved').length,
    copied: 0,
    extracted: 0,
    skipped: items.filter((i) => i.status === 'skipped').length,
    failed: 0,
    set_aside: items.filter(
      (i) => i.status === 'trashed' || i.status === 'quarantined',
    ).length,
    items,
    paused: null,
    pause_reason: null,
    resumable_items: [],
  });

  function begin(planId: number, target: string): OrganizeJobView {
    const v: OrganizeJobView = {
      job: null,
      plan_id: planId,
      state: 'applying',
      progress: null,
      report: null,
      target_root: target,
      layout: 'coverly-library',
      error: null,
    };
    applying = { view: v, cancel: false };
    return { ...v };
  }

  async function runMove(j: Journal, planId: number) {
    const own = applying!;
    const work = [...j.rest];
    const total = work.length;
    const out: OrganizeItemOutcome[] = [];
    let state: OrganizeJobView['state'] = 'done';
    const say = (done: number) =>
      progress.forEach((cb) =>
        cb({ plan_id: planId, phase: 'apply', done, total }),
      );
    say(0);
    for (const [done, w] of work.entries()) {
      await host.tick();
      if (own.cancel) {
        state = 'cancelled';
        break;
      }
      if (
        scenario === 'pause-on-move' &&
        !j.pausedOnce &&
        j.done.length === 1
      ) {
        j.pausedOnce = true;
        state = 'paused';
        break;
      }
      const g = all().find((x) => x.id === w.unit.game_id)!;
      j.before.push({ ...g });
      g.root_id = j.to!;
      j.done.push(w.unit);
      j.rest.shift();
      out.push({
        item: w.unit.item,
        status: 'moved',
        targets: [`${root(j.to!).path}/${w.unit.to_rel}`],
      });
      say(done + 1);
    }
    const r = reportOf(j, out);
    if (state === 'paused') {
      r.paused = 'volume';
      r.pause_reason = 'volume-gone';
      r.resumable_items = j.rest.map((x) => x.unit.item);
    } else {
      for (const x of j.rest)
        r.items.push({
          item: x.unit.item,
          status: 'skipped',
          reason: 'cancelled',
          targets: [],
        });
      r.skipped = j.rest.length;
      j.rest = [];
      j.complete = true;
    }
    applying = null;
    emit({ ...own.view, job: j.job, state, progress: null, report: r });
  }

  const newJournal = (j: Pick<Journal, 'kind' | 'root' | 'location'>) => {
    const journal: Journal = {
      job: `storage-${String(journals.length + 1).padStart(4, '0')}`,
      createdAt: now + 60 * (journals.length + 1),
      done: [],
      rest: [],
      before: [],
      complete: false,
      undone: false,
      setAside: 0,
      pausedOnce: false,
      ...j,
    };
    journals.push(journal);
    return journal;
  };

  const suggestions = (): ReclaimItem[] =>
    all()
      .filter((g) => host.roots().some((r) => r.id === g.root_id && r.writable))
      .flatMap((g) => {
        const of = {
          root_id: g.root_id,
          game_id: g.id,
          title: g.title,
          system_id: g.system_id,
        };
        const updates = (g.old ?? []).map((o): ReclaimItem => ({
          ...of,
          id: `update-${g.id}-${o.version}`,
          kind: 'old-update',
          files: [`${g.rel_path}/${o.file}`],
          bytes: o.bytes,
          folder: false,
          version: o.version,
          kept: `${g.rel_path}/${o.kept}`,
          licences: [],
        }));
        return g.demoOf
          ? [
              ...updates,
              {
                ...of,
                id: `demo-${g.id}`,
                kind: 'demo' as const,
                files: [g.rel_path],
                bytes: g.bytes,
                folder: true,
                version: null,
                kept: g.demoOf,
                licences: [],
              },
            ]
          : updates;
      });

  return {
    isMoving: () => applying !== null,
    rules: () => new Map(rules),
    owns: (job) => journals.some((j) => j.job === job),
    cancel() {
      if (applying) applying.cancel = true;
    },
    onOrganizeProgress: (cb) => listen(progress, cb),
    onOrganizeChanged: (cb) => listen(changed, cb),
    history: () =>
      [...journals].reverse().map((j) => ({
        job: j.job,
        root: j.root,
        created_at: new Date(j.createdAt * 1000)
          .toISOString()
          .replace(/\.\d{3}Z$/, 'Z'),
        entries: j.before.length,
        complete: j.complete,
        undone: j.undone,
        kind: 'organize' as const,
        undoable: true,
        location: { id: j.location, label: nameOf(j.location) },
        ...(j.kind === 'move' && {
          moved: {
            from: nameOf(j.from!),
            to: nameOf(j.to!),
            games: j.done.length,
          },
        }),
        ...(j.kind === 'reclaim' && { reclaimed: j.setAside }),
      })),
    async libraryStorage() {
      await host.tick();
      return view();
    },
    async setMainLocation(id) {
      root(id);
      host.setMain(id);
      return Promise.resolve(view());
    },
    async setLocationRule(system, id) {
      root(id);
      rules.set(system, id);
      return Promise.resolve(view());
    },
    async clearLocationRule(system) {
      rules.delete(system);
      return Promise.resolve(view());
    },
    async dismissDiskNotice() {
      noticeSeen = true;
      return Promise.resolve(view());
    },
    async removeLibraryLocation(id, forgetGames) {
      await Promise.resolve();
      root(id);
      notBusy();
      if (!forgetGames && all().some((g) => g.root_id === id))
        throw new BackendError('root-has-games');
      games = all().filter((g) => g.root_id !== id);
      for (const [system, to] of rules) if (to === id) rules.delete(system);
      host.removeRoot(id);
      // The backend adds what the library is now.
      return { library: null, roots: [], systems: [], recent_imports: [] };
    },
    async locationProblems(id): Promise<LocationProblems> {
      await Promise.resolve();
      root(id);
      const g = all().find((x) => x.root_id === id && x.kind === 'folder');
      if (!g || id === MAIN_ID) return { missing: [], changed: [] };
      const file = (rel: string, size: number, days: number) => ({
        game_id: g.id,
        title: g.title,
        rel_path: `${g.rel_path}/${rel}`,
        size,
        since: now - days * 86_400,
      });
      return {
        missing: [file('Extras/Map.png', 2 * MB, 3)],
        changed: [file('USRDIR/data01.pak', 640 * MB, 1)],
      };
    },
    async planMove(ids, to) {
      await host.tick();
      const target = online(to);
      if (!target.writable)
        throw new BackendError('location-read-only', labelOf(target));
      const refused: RefusedGame[] = [];
      const legs = new Map<string, MovedUnit[]>();
      let item = 0;
      let needed = 0;
      for (const id of ids) {
        const g = all().find((x) => x.id === id);
        if (!g) throw new BackendError('bad-request', 'no such game');
        const why = refusal(g, to);
        if (why) {
          refused.push(why);
          continue;
        }
        if (volumeOf(root(g.root_id)) !== volumeOf(target)) needed += g.bytes;
        const unit: MovedUnit = {
          game_id: g.id,
          item: item++,
          from_rel: g.rel_path,
          to_rel: g.rel_path,
          unit_from: g.rel_path,
          unit_to: g.rel_path,
          size: g.bytes,
        };
        legs.set(g.root_id, [...(legs.get(g.root_id) ?? []), unit]);
      }
      const units = [...legs.values()].flat();
      const free = location(target, '', 0).disk!.free;
      const large = needed > 0 ? largeOf(units, target, free) : undefined;
      const preview: MovePreview = {
        plan_id: (seq += 1),
        to,
        legs: [...legs].map(([from, list]) => ({ from, games: list })),
        refused,
        along: [],
        bytes: units.reduce((n, u) => n + u.size, 0),
        free,
        needed,
        enough: needed <= free,
        gamelist_systems: units.some((u) => u.from_rel.startsWith('SFC/'))
          ? ['snes']
          : [],
        ...(large && { large }),
      };
      plans.set(preview.plan_id, { preview, to });
      return preview;
    },
    async applyMove(planId, confirm) {
      await Promise.resolve();
      const plan = plans.get(planId);
      if (!plan) throw new BackendError('no-plan');
      const { preview, to } = plan;
      const large = preview.large;
      if (
        large &&
        !(
          confirm &&
          confirm.bytes >= large.bytes &&
          large.huge.every((h) => confirm.items.includes(h.item))
        )
      )
        throw new BackendError('large-transfer', undefined, large);
      notBusy();
      const target = online(to);
      if (!preview.enough) throw new BackendError('no-space');
      plans.clear();
      // One bar for every leg; the mock keeps them in one journal.
      const j = newJournal({ kind: 'move', root: target.path, location: to });
      j.from = preview.legs[0]?.from ?? to;
      j.to = to;
      j.rest = preview.legs.flatMap((l) =>
        l.games.map((unit) => ({ unit, from: l.from })),
      );
      const v = begin(planId, target.path);
      void runMove(j, planId);
      return v;
    },
    async resume(job) {
      await Promise.resolve();
      const j = journals.find((x) => x.job === job)!;
      if (j.complete || j.undone)
        throw new BackendError(
          'bad-request',
          `job ${job} has nothing left to resume`,
        );
      notBusy();
      online(j.to!);
      const planId = (seq += 1);
      const v = begin(planId, j.root);
      applying!.view.job = job;
      void runMove(j, planId);
      return { ...v, job };
    },
    undo(job) {
      notBusy();
      const j = journals.find((x) => x.job === job)!;
      if (j.undone) throw new BackendError('nothing-to-undo');
      for (const id of new Set([j.location, ...(j.from ? [j.from] : [])]))
        online(id);
      const was = new Map(j.before.map((g) => [g.id, g]));
      const kept = all().map((g) => was.get(g.id) ?? g);
      const present = new Set(kept.map((g) => g.id));
      games = [...kept, ...j.before.filter((g) => !present.has(g.id))].sort(
        (a, b) => a.pos - b.pos,
      );
      j.undone = true;
      j.rest = [];
      const report: OrganizeUndoReport = {
        job,
        removed: [],
        restored: j.before.map((g) => `${root(g.root_id).path}/${g.rel_path}`),
        skipped_modified: [],
        skipped_occupied: [],
        dirs_removed: [],
        archive_lost: [],
      };
      return { report: [report], later_jobs: [] };
    },
    async reclaimSuggestions() {
      await host.tick();
      return suggestions();
    },
    async applyReclaim(ids, trash) {
      await Promise.resolve();
      const items = suggestions().filter((s) => ids.includes(s.id));
      if (items.length !== ids.length || items.length === 0)
        throw new BackendError('bad-request', 'no such suggestion');
      notBusy();
      const at = root(items[0]!.root_id);
      const j = newJournal({ kind: 'reclaim', root: at.path, location: at.id });
      const planId = (seq += 1);
      const v = begin(planId, at.path);
      void (async () => {
        const own = applying!;
        const out: OrganizeItemOutcome[] = [];
        for (const [i, s] of items.entries()) {
          await host.tick();
          const g = all().find((x) => x.id === s.game_id)!;
          if (!j.before.some((b) => b.id === g.id))
            j.before.push({ ...g, parts: g.parts.map((p) => ({ ...p })) });
          if (s.kind === 'demo') games = all().filter((x) => x !== g);
          else {
            g.old = g.old!.filter((o) => o.version !== s.version);
            g.bytes -= s.bytes;
            g.parts = g.parts.map((p) =>
              p.part === 'updates'
                ? { ...p, bytes: p.bytes - s.bytes, files: p.files - 1 }
                : p,
            );
          }
          j.setAside += 1;
          out.push({
            item: i,
            status: trash && !s.folder ? 'trashed' : 'quarantined',
            targets: [],
          });
          progress.forEach((cb) =>
            cb({
              plan_id: planId,
              phase: 'apply',
              done: i + 1,
              total: items.length,
            }),
          );
        }
        j.complete = true;
        applying = null;
        emit({
          ...own.view,
          job: j.job,
          state: 'done',
          progress: null,
          report: reportOf(j, out),
        });
      })();
      return v;
    },
  };
}
