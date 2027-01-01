/**
 * Fake fill jobs for the browser mock (`pnpm dev`, tests): deterministic
 * plans, review items, failures and one rate-limit pause per job, drawer
 * writes and exports, so the whole fill flow runs end to end in Chrome.
 *
 * Sources (M6): when SteamGridDB is enabled and has a key
 * (`MockJobsHost.sgdbReady`), every review/auto cover item also gets two
 * SteamGridDB grids (votes `{up: 9 + id % 7, down: 1}` and `{up: 2,
 * down: 0}`). Under `popularity` the list is ranked like Rust's Popularity
 * (exact matches one tier, releases before betas, then net votes), so the
 * most voted grid is chosen with `reason: votes`; the other strategies
 * keep libretro first (a simplification: the mock does not rank by source
 * order or region). Index 0 carries the reason: `only` for one candidate,
 * `release` when a release beat a beta, `votes` when votes decided, else
 * `consensus` (popularity), `source-order` (priority) or `region`
 * (rom-region).
 *
 * A stored key that "Test key" calls invalid (one starting with `bad`)
 * is refused by the fake API: the fill skips SteamGridDB and the plan
 * carries Rust's one warning for it ([`MOCK_SGDB_REFUSED_WARNING`]).
 */
import { csvText } from '@/lib/csv';

import type { JobGap, NoneKind, PlanCounts } from '../types';
import type { Backend } from '../backend';
import { BackendError } from '../errors';
import {
  LEGACY_MEDIA,
  MEDIA,
  REGIONS,
  type SgdbGameView,
  type ActionKind,
  type ArtImage,
  type ArtMark,
  type ArtMarks,
  type CandidateView,
  type Decision,
  type EntriesUpdated,
  type EntryArtUpdate,
  type EntryView,
  type ItemErrorKind,
  type JobItemView,
  type JobPartState,
  type Ending,
  type JobProgressEvent,
  type JobTotals,
  type JobView,
  type LibraryView,
  type Media,
  type OfflineLocation,
  type OrganizeUndoReport,
  type Phase,
  type PickReason,
  type PlanSummary,
  type SearchSummary,
  type AskedId,
  type SourceId,
  type SourceTrouble,
  type Tally,
  type Region,
  type StrategyKind,
} from '../types';
import {
  MOCK_STYLES,
  mockGameId,
  mockSgdbAssets,
  mockSgdbGames,
  mockShapeImage,
  readMockSgdb,
} from './mockGallery';
import { labelSvg } from './svg';

export const MOCK_PAUSE_DETAIL =
  'rate limited by thumbnails.libretro.com (HTTP 429)';
const FAIL_KINDS: readonly ItemErrorKind[] = [
  'no-art',
  'network',
  'decode',
  'name-invalid',
];

/** How the fake art server behaves (`?mockSources=`): `down` = libretro
 * does not respond; `down-once` = only for the first search; `empty` = it
 * answers and has none of the art; `limited` = it asks to slow down and the
 * name catalogues do not respond; `closed` and `app-rejected` = SteamGridDB
 * answers like ScreenScraper does then. */
export const MOCK_SOURCES_SCENARIOS = [
  'down',
  'down-once',
  'empty',
  'limited',
  'closed',
  'app-rejected',
] as const;
/** Rust's `needs_more_than_time`, the other way round. */
const PASSING: readonly SourceTrouble['kind'][] = [
  'exhausted',
  'not-responding',
  'limited',
  'offline',
  'closed',
];
export type MockSourcesScenario = (typeof MOCK_SOURCES_SCENARIOS)[number];

/** What each online source has (Rust's `ArtSource::offers`, without the
 * systems: every mock system is known to all of them). */
const OFFERS: Partial<Record<SourceId, readonly Media[]>> = {
  libretro: ['cover', 'screenshot', 'title', 'logo'],
  steamgriddb: [
    'cover',
    'cover-wide',
    'cover-square',
    'background',
    'logo',
    'icon',
  ],
  screenscraper: [
    'cover',
    'screenshot',
    'title',
    'logo',
    'background',
    'cover-wide',
    'box-back',
    'box-spine',
    'box-3d',
    'physical',
    'bezel',
  ],
};

/** A stable number per media: the legacy three keep the seeds they had
 * before the art slots, so every mock outcome stays the same. */
const MEDIA_SEEDS: readonly Media[] = [
  'cover',
  'screenshot',
  'title',
  'cover-wide',
  'cover-square',
  'background',
  'logo',
  'icon',
  'marquee',
  'box-back',
  'box-spine',
  'box-3d',
  'physical',
  'bezel',
];
const mediaSeed = (media: Media) => MEDIA_SEEDS.indexOf(media);

/** auto (7 in 10), review (2 in 10) or none, per entry and media. */
export function mockClass(id: number, media: Media): ActionKind {
  const k = (id + mediaSeed(media)) % 10;
  return k < 7 ? 'auto' : k < 9 ? 'review' : 'none';
}

/** How an auto item of entry `id` fails when applied, if it does. */
export function mockFailure(id: number): ItemErrorKind | null {
  return id % 13 === 0 ? (FAIL_KINDS[id % FAIL_KINDS.length] ?? 'io') : null;
}

/** The name without `(…)` and `[…]` tags. */
export function mockTitle(name: string): string {
  return name.replace(/\s*[([][^)\]]*[)\]]/g, '').trim() || name;
}

function cand(
  index: number,
  name: string,
  regions: Region[],
  kind: CandidateView['kind'],
  score: number,
  extra: Partial<Pick<CandidateView, 'source' | 'votes' | 'origin'>> = {},
): CandidateView {
  const confidence =
    kind === 'canonical' || kind === 'name-exact'
      ? 1
      : kind === 'title-exact'
        ? 0.95
        : Math.min(score, 94) / 100;
  return {
    index,
    source: 'libretro',
    name,
    regions,
    kind,
    score,
    confidence,
    votes: null,
    origin: null,
    reason: null,
    ...extra,
  };
}

/** A beta/proto/demo/hack name (like `is_unreleased_variant`). */
const isVariant = (name: string) =>
  /[([](?:beta|proto|prototype|demo|sample|hack)\b[^)\]]*[)\]]/i.test(name);
const net = (c: CandidateView) => (c.votes ? c.votes.up - c.votes.down : 0);
const exact = (c: CandidateView) => (c.kind === 'fuzzy' ? 0 : 1);

/** The two SteamGridDB grids of entry `e` (no region, title match). */
function grids(e: EntryView): CandidateView[] {
  const t = mockTitle(e.name);
  const grid = (n: number, up: number, down: number) =>
    cand(0, t, [], 'title-exact', 95, {
      source: 'steamgriddb',
      votes: { up, down },
      origin: `game ${1000 + e.id} · grid ${e.id * 10 + n}`,
    });
  return [grid(1, 9 + (e.id % 7), 1), grid(2, 2, 0)];
}

/** Why index 0 beat index 1 (a simplified `matching::explain`). */
function reasonFor(
  list: readonly CandidateView[],
  strategy: StrategyKind,
  romRegions: readonly Region[],
): PickReason | null {
  const [a, b] = list;
  if (!a) return null;
  if (!b) return { why: 'only' };
  if (!isVariant(a.name) && isVariant(b.name)) return { why: 'release' };
  if (strategy === 'popularity' && net(a) !== net(b)) {
    return { why: 'votes', score: net(a), next: net(b) };
  }
  switch (strategy) {
    case 'popularity':
      return { why: 'consensus', count: 3, next: 1 };
    case 'priority':
      return { why: 'source-order', source: a.source };
    case 'rom-region':
      return {
        why: 'region',
        rom: a.regions.some((r) => romRegions.includes(r)),
      };
  }
}

function candidatesFor(
  e: EntryView,
  media: Media,
  strategy: StrategyKind,
  sgdb: boolean,
  libretro = true,
) {
  const t = mockTitle(e.name);
  const found = libretro || (sgdb && media === 'cover');
  const action = found ? mockClass(e.id, media) : 'none';
  const variant = (e.id + mediaSeed(media)) % 10 === 8;
  const candidates: CandidateView[] =
    action === 'auto'
      ? [
          cand(0, `${t} (USA)`, ['usa'], 'canonical', 100),
          cand(1, `${t} (Europe)`, ['europe'], 'title-exact', 95),
        ]
      : action === 'none'
        ? []
        : variant
          ? [
              cand(0, `${t} (USA) (Beta)`, ['usa'], 'title-exact', 95),
              cand(1, `${t} (Japan)`, ['japan'], 'fuzzy', 72),
            ]
          : [
              cand(0, `${t} (Europe)`, ['europe'], 'fuzzy', 82),
              cand(1, `${t} (Japan)`, ['japan'], 'fuzzy', 78),
              cand(2, `${t} (USA) (Beta)`, ['usa'], 'title-exact', 95),
            ];
  let ranked = libretro ? candidates : [];
  // SteamGridDB has covers only (D35).
  if (sgdb && media === 'cover' && action !== 'none') {
    ranked = [...ranked, ...grids(e)];
    if (strategy === 'popularity') {
      // Stable: equal candidates keep the libretro order.
      ranked = ranked
        .map((c, n) => ({ c, n }))
        .sort(
          (x, y) =>
            exact(y.c) - exact(x.c) ||
            Number(isVariant(x.c.name)) - Number(isVariant(y.c.name)) ||
            net(y.c) - net(x.c) ||
            x.n - y.n,
        )
        .map(({ c }) => c);
    }
  }
  const out: CandidateView[] = ranked.map((c, index) => ({
    ...c,
    index,
    reason: null,
  }));
  const reason = reasonFor(out, strategy, e.regions);
  if (out[0]) out[0].reason = reason;
  // The beta stays first only when nothing better ranked above it.
  const betaFirst = out[0] !== undefined && isVariant(out[0].name);
  return {
    action,
    candidates: out,
    note:
      action === 'review' && variant && betaFirst
        ? ('unreleased-variant' as const)
        : null,
  };
}

function iso(secs: number): string {
  return new Date(secs * 1000).toISOString().replace(/\.\d{3}Z$/, 'Z');
}

function svgImage(label: string, media: Media, hue: number): ArtImage {
  return {
    bytes: new TextEncoder().encode(labelSvg(label, media !== 'cover', hue)),
    mime: 'image/svg+xml',
  };
}

export interface MockExport {
  name: string;
  text: string;
}

/** Rust's warning when SteamGridDB refuses the key (`SourceError::Auth`). */
export const MOCK_SGDB_REFUSED_WARNING =
  'steamgriddb refused access (HTTP 401): check the key or account';

export interface MockJobsHost {
  /** The open library, with the latest art marks. */
  current(): LibraryView | null;
  /** Replaces the art marks of some entries of the open library. */
  patch(updates: readonly EntryArtUpdate[]): void;
  /** One fake unit of work (a macrotask, so callers see `gathering`). */
  tick(): Promise<void>;
  now: number;
  /** SteamGridDB is enabled and has a key (read when a fill starts). */
  sgdbReady(): boolean;
  /** SteamGridDB is enabled but its stored key is refused. */
  sgdbRefused(): boolean;
  /** SteamGridDB is enabled but has no key (forgotten after it was
   * turned on): the gather reports `missing-key`, like Rust's. */
  sgdbMissing?(): boolean;
  /** What a gather found about its sources (Rust's `note_troubles`): the
   * integration cards follow it. */
  noteTroubles?(
    troubles: readonly SourceTrouble[],
    answered: readonly SourceId[],
  ): void;
  /** The sources that are on, in the user's order (absent: libretro, and
   * SteamGridDB when one of the three above says so). */
  sourcesOn?(): readonly SourceId[];
  /** An organise apply runs: fills refuse to start (Rust's manual guard). */
  organizing?(): boolean;
  /** «Incluir imágenes animadas» is on (Fuentes › SteamGridDB). */
  sgdbAnimated?(): boolean;
  /** Library location `id` is connected now (absent: always). A part
   * checks it before it starts and between items, like Rust's monitor
   * (library A.2 D56). */
  locationOnline?(id: string): boolean;
  /** A gallery pick was applied: the library keeps it (tanda B). */
  artPicked?(
    generation: number,
    id: number,
    media: Media,
    c: CandidateView,
  ): void;
}

export interface MockJobsOptions {
  pauseAfter: number | null;
  pick: 'image' | 'cancel' | 'not-image';
  sources?: MockSourcesScenario | null;
}

type JobsApi = Pick<
  Backend,
  | 'startFill'
  | 'checkFillSources'
  | 'fillJob'
  | 'fillJobItems'
  | 'decideFill'
  | 'runFill'
  | 'resumeFill'
  | 'skipFillLocation'
  | 'cancelFill'
  | 'candidateArt'
  | 'undoLastJob'
  | 'jobHistory'
  | 'onJobProgress'
  | 'onJobChanged'
  | 'onEntriesUpdated'
  | 'entryCandidates'
  | 'entryCandidateArt'
  | 'setEntryArt'
  | 'setEntryArtFromFile'
  | 'removeEntryArt'
  | 'exportAudit'
  | 'exportJobReport'
  | 'searchEntryArt'
  | 'entrySearchArt'
  | 'setEntryArtFromSearch'
  | 'clearIdentityOverride'
  | 'sgdbGames'
  | 'setSgdbGame'
  | 'clearEntryChoice'
> & {
  readonly exports: MockExport[];
  /** A fill job an update must wait for (Rust `job_blocks_update`). */
  isBusy(): boolean;
  /** The manual identity ("Search by title" pick) of an entry, if any. */
  manualIdentity(generation: number, id: number): string | null;
  /** Undoes fill journal `job` (an organise undo taking later jobs with it). */
  undoJournal(job: string): OrganizeUndoReport | null;
};

/** Longest title "Search by title" accepts (`MAX_QUERY_CHARS` in Rust). */
export const MAX_QUERY_CHARS = 120;

/** Like `fill::clean_query`: trimmed, 1–120 characters, no control characters. */
function cleanQuery(q: string): string {
  const t = q.trim();
  if (!t || [...t].length > MAX_QUERY_CHARS || /\p{Cc}/u.test(t)) {
    throw new BackendError(
      'bad-request',
      `type a title of 1 to ${MAX_QUERY_CHARS} characters`,
    );
  }
  return t;
}

interface Journal {
  job: string;
  createdAt: number;
  root: string;
  undone: boolean;
  complete: boolean;
  changes: { id: number; media: Media; before: ArtMark }[];
  /** Every journal of one fill across locations shares it (A.2 D55). */
  group: string | null;
  location: { id: string; label: string } | null;
}

/** One location of a fill job (library A.2 D53), like Rust's `JobPart`. */
interface Part {
  /** Index in the view's `locations`. */
  location: number;
  id: string | null;
  label: string;
  root: string;
  state: JobPartState;
  journal: Journal | null;
}

/** Rust's `fill::Gap`. */
type Gap =
  | { kind: 'not-offered' }
  | { kind: 'not-searched'; sources: SourceId[]; answered: boolean }
  | { kind: 'no-art'; with_key: SourceId[] };

const noneReason = (g: Gap | undefined): NoneKind =>
  g === undefined || (g.kind === 'no-art' && g.with_key.length === 0)
    ? 'no-candidates'
    : g.kind === 'no-art'
      ? 'only-with-key'
      : g.kind;

interface Job {
  view: JobView;
  items: JobItemView[];
  /** The job's own view of its entries' marks (its session, like Rust). */
  marks: Map<number, ArtMarks>;
  cancel: boolean;
  pausedOnce: boolean;
  parts: Part[];
  /** Part index of each item. */
  partOf: number[];
  /** The part running, paused or next to run. */
  cursor: number;
  offline: OfflineLocation[];
  group: string;
  /** The journals of the runs before a review of the finished job. */
  earlier: Journal[];
  /** Why each item without candidates has none, by item index. */
  gaps: Map<number, Gap>;
  /** Said once per job, like Rust's source-wide errors. */
  warnings: string[];
  /** The same refusals as data (Rust's `PlanSummary.troubles`). */
  troubles: SourceTrouble[];
  /** The keyed sources that answered this run. */
  answered: SourceId[];
  /** The online sources that are on, and those among them that gave an
   * answer to this search. */
  online: readonly SourceId[];
  searched: readonly SourceId[];
  /** What is over so far, and what no event has said yet. */
  tally: Tally;
  landed: Ending[];
}

/** The count of each ending, as Rust's `Tally`. */
const TALLIED: Partial<Record<Ending, keyof Tally>> = {
  found: 'found',
  'found-partly': 'found',
  'not-searched': 'not_searched',
  filled: 'filled',
  replaced: 'replaced',
  'no-art': 'no_art',
  failed: 'failed',
};

const noTally = (): Tally => ({
  found: 0,
  not_searched: 0,
  filled: 0,
  replaced: 0,
  no_art: 0,
  failed: 0,
});

/** What the images of one game came to in the search. */
function endingOf(game: readonly JobItemView[]): Ending {
  const found = game.some((i) => i.action !== 'none');
  const missed = game.some((i) => i.none_reason === 'not-searched');
  if (found) return missed ? 'found-partly' : 'found';
  return missed ? 'not-searched' : 'nothing';
}

export function createMockJobs(
  host: MockJobsHost,
  opts: MockJobsOptions,
): JobsApi {
  const progress = new Set<(e: JobProgressEvent) => void>();
  const changed = new Set<(v: JobView) => void>();
  const updated = new Set<(e: EntriesUpdated) => void>();
  const journals: Journal[] = [];
  const exports: MockExport[] = [];
  let seq = 0;
  let job: Job | null = null;
  let picks: {
    generation: number;
    id: number;
    media: Media;
    candidates: CandidateView[];
    /** Listed against a slot the layout lacks (D26): kept, never written. */
    kept?: boolean;
    pages?: number;
  } | null = null;
  /** The SteamGridDB game the user picked, by ROM. */
  const sgdbPicks = new Map<string, SgdbGameView>();
  /** The pins of each ROM and slot (only whether one exists, for undo). */
  const pins = new Map<string, number>();
  let searches: {
    generation: number;
    id: number;
    media: Media;
    candidates: CandidateView[];
  } | null = null;
  /** Manual identities by ROM (library root + relative path), like
   * Rust's `identity-overrides.json` keyed by the ROM's path. */
  const manual = new Map<string, string>();
  const romKey = (generation: number, id: number) => {
    const view = library(generation);
    const e = entry(generation, id);
    return `${view.root}\u0000${e.rel_path}`;
  };
  const searched = (generation: number, id: number, media: Media) => {
    const s = searches;
    return s && s.generation === generation && s.id === id && s.media === media
      ? s.candidates
      : [];
  };

  const running = () =>
    job !== null &&
    (job.view.state === 'gathering' || job.view.state === 'applying');
  const snapshot = (j: Job): JobView => ({
    ...j.view,
    decided: j.items.filter((i) => i.decision !== null).length,
    skipped: j.items.filter((i) => i.decision?.choice === 'skip').length,
    ready: j.items.filter(isReady).length,
    journals: [
      ...j.earlier,
      ...j.parts.flatMap((p) => (p.journal ? [p.journal] : [])),
    ].map((x) => x.job),
    locations: j.parts.map((p) => ({
      id: p.id,
      label: p.label,
      state: p.state,
    })),
    locations_written: j.parts.flatMap((p) =>
      p.id !== null && p.journal && p.journal.changes.length > 0 ? [p.id] : [],
    ),
  });
  const emitChanged = (j: Job) => {
    const v = snapshot(j);
    changed.forEach((cb) => cb(v));
  };
  const emitProgress = (
    j: Job,
    phase: Phase,
    done: number,
    total: number,
    label: string,
    asking?: SourceId,
  ) => {
    const now = { phase, done, total, label, ...(asking && { asking }) };
    j.view.progress = now;
    // The ones without a key are no news of this run.
    const down = j.troubles.filter((t) => PASSING.includes(t.kind));
    const e: JobProgressEvent = {
      job: j.view.id,
      ...now,
      tally: { ...j.tally },
      ...(j.landed.length > 0 && { landed: j.landed.slice(-32) }),
      ...(down.length > 0 && { troubles: down }),
    };
    j.landed = [];
    progress.forEach((cb) => cb(e));
  };
  /** One game or image is over: said with the next event, as Rust does. */
  const ended = (j: Job, ending: Ending) => {
    j.landed.push(ending);
    const k = TALLIED[ending];
    if (k) j.tally[k] += 1;
  };

  function library(generation: number): LibraryView {
    const view = host.current();
    if (!view) throw new BackendError('no-library');
    if (view.generation !== generation) throw new BackendError('stale-library');
    return view;
  }
  function entry(generation: number, id: number): EntryView {
    const e = library(generation).entries[id];
    if (!e) throw new BackendError('unknown-entry', String(id));
    return e;
  }
  function fresh(id: number): EntryView | undefined {
    return host.current()?.entries[id];
  }
  function current(id: number): Job {
    if (!job) throw new BackendError('no-job');
    if (job.view.id !== id) throw new BackendError('stale-job');
    return job;
  }
  function notRunning() {
    if (running()) throw new BackendError('job-running');
  }
  function newJournal(
    root: string,
    group: string | null = null,
    location: { id: string; label: string } | null = null,
  ): Journal {
    const n = journals.length + 1;
    const j: Journal = {
      job: `mock-${String(n).padStart(4, '0')}`,
      createdAt: host.now + n * 60,
      root,
      undone: false,
      complete: false,
      changes: [],
      group,
      location,
    };
    journals.push(j);
    return j;
  }
  /** Marks `journal` undone and puts back the marks it changed; the art
   * files it removed and restored (paths are illustrative). */
  function revert(journal: Journal) {
    journal.undone = true;
    const updates: (EntryArtUpdate | null)[] = [];
    const removed: string[] = [];
    const restored: string[] = [];
    for (const c of [...journal.changes].reverse()) {
      const e = fresh(c.id);
      const path = `${journal.root}/${e ? `${e.dir}/${e.name}` : c.id}.${c.media}.png`;
      if (c.before === 'present') restored.push(path);
      else removed.push(path);
      if (e) {
        const update = { id: c.id, art: { ...e.art, [c.media]: c.before } };
        host.patch([update]);
        updates.push(update);
      }
    }
    return { removed, restored, updates };
  }
  /**
   * Sets one mark of entry `id` (whose marks were `art` in library
   * `generation`), journaled; returns the entry's new marks. The open
   * library is patched only when it is that same generation: a library
   * opened since is another session and keeps its own marks.
   */
  function write(
    journal: Journal,
    generation: number,
    art: ArtMarks | undefined,
    id: number,
    media: Media,
    mark: ArtMark,
  ): EntryArtUpdate | null {
    if (!art) return null;
    journal.changes.push({ id, media, before: art[media] ?? 'unsupported' });
    const update = { id, art: { ...art, [media]: mark } };
    if (host.current()?.generation === generation) host.patch([update]);
    return update;
  }
  /** One update per entry (the last one wins). */
  function merged(updates: (EntryArtUpdate | null)[]): EntryArtUpdate[] {
    const byId = new Map<number, EntryArtUpdate>();
    for (const u of updates) if (u) byId.set(u.id, u);
    return [...byId.values()];
  }
  /** Rust's `SearchFacts::summary`. */
  function search(j: Job): SearchSummary {
    const wanted = new Map<Media, number>();
    for (const i of j.items)
      wanted.set(i.media, (wanted.get(i.media) ?? 0) + 1);
    const offers = (id: SourceId) =>
      [...wanted.keys()].some((m) => OFFERS[id]?.includes(m));
    const offering = j.online.filter(offers);
    let not_searched = 0;
    let not_offered = 0;
    for (const [m, n] of wanted) {
      const who = offering.filter((id) => OFFERS[id]?.includes(m));
      if (who.length === 0) not_offered += n;
      else if (!who.some((id) => j.searched.includes(id))) not_searched += n;
    }
    const done = offering.filter((id) => j.searched.includes(id)).length;
    return {
      outcome:
        j.items.length === 0
          ? 'nothing'
          : j.online.length === 0
            ? 'no-source'
            : offering.length === 0
              ? 'no-offer'
              : done === 0
                ? 'none'
                : done < offering.length
                  ? 'partial'
                  : 'full',
      sources: offering.map((id) => {
        const trouble = j.troubles.find((t) => t.source === id)?.kind;
        const asked = trouble !== 'missing-key' && trouble !== 'not-in-build';
        return {
          source: id,
          answered: j.searched.includes(id) ? 'all' : 'nothing',
          ...(trouble && { trouble }),
          ...(asked && { asked_at: host.now }),
        };
      }),
      not_searched,
      not_offered,
    };
  }
  function summary(j: Job): PlanSummary {
    const { items, warnings, troubles } = j;
    const zero = () => ({ auto: 0, review: 0, none: 0, not_searched: 0 });
    const totals: PlanCounts = zero();
    const bySystem = new Map<string, PlanCounts>();
    for (const i of items) {
      totals[i.action] += 1;
      const s = bySystem.get(i.folder) ?? zero();
      s[i.action] += 1;
      if (i.none_reason === 'not-searched') {
        totals.not_searched += 1;
        s.not_searched += 1;
      }
      bySystem.set(i.folder, s);
    }
    const per_system = [...bySystem.entries()]
      .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
      .map(([folder, c]) => ({ folder, ...c }));
    return {
      totals,
      per_system,
      warnings: [...warnings],
      offline: [],
      // Rust leaves the field out when no source refused.
      ...(troubles.length > 0 && { troubles: troubles.map((t) => ({ ...t })) }),
      search: search(j),
    };
  }
  /** Rust's `JobTotalsView`. */
  function totals(j: Job): JobTotals {
    const t: JobTotals = {
      filled: 0,
      from: [],
      replaced: 0,
      not_searched: [],
      not_searched_in: [],
      review: 0,
      failed: 0,
      no_art: 0,
      with_key: [],
      not_offered: 0,
      skipped: 0,
      existing: 0,
      not_done: 0,
    };
    const blame = (list: JobGap[], sources: SourceId[]) => {
      const same = list.find((g) => g.sources.join() === sources.join());
      if (same) same.count += 1;
      else list.push({ sources: [...sources], count: 1 });
    };
    for (const i of j.items) {
      const gap = j.gaps.get(i.index);
      const status = i.outcome?.status ?? 'not-attempted';
      if (i.media === 'cover' && !i.replaces_existing) {
        t.covers ??= { games: 0, filled: 0 };
        t.covers.games += 1;
        if (status === 'filled') t.covers.filled += 1;
      }
      switch (status) {
        case 'filled': {
          t.filled += 1;
          const at = i.decision?.choice === 'pick' ? i.decision.candidate : 0;
          const source = i.candidates[at]?.source;
          if (source && !t.from.includes(source as SourceId))
            t.from.push(source as SourceId);
          break;
        }
        case 'not-searched':
          if (gap?.kind === 'not-searched')
            blame(
              gap.answered ? t.not_searched_in : t.not_searched,
              gap.sources,
            );
          break;
        case 'no-art':
          t.no_art += 1;
          if (gap?.kind === 'no-art' && gap.with_key.length > 0)
            blame(t.with_key, gap.with_key);
          break;
        case 'failed':
          if (i.outcome?.error === 'no-art') t.no_art += 1;
          else t.failed += 1;
          break;
        case 'replaced':
          t.replaced += 1;
          break;
        case 'skipped-review':
          t.review += 1;
          break;
        case 'not-offered':
          t.not_offered += 1;
          break;
        case 'skipped':
          t.skipped += 1;
          break;
        case 'skipped-exists':
          t.existing += 1;
          break;
        case 'not-attempted':
          t.not_done += 1;
      }
    }
    return t;
  }
  /** Accepted after the job ran, not written yet. */
  const isReady = (i: JobItemView) =>
    i.outcome?.status === 'skipped-review' &&
    i.decision !== null &&
    i.decision.choice !== 'skip';
  /** Rust's `SearchFacts::gap`. */
  function gapOf(j: Pick<Job, 'online' | 'searched' | 'troubles'>, m: Media) {
    const who = j.online.filter((id) => OFFERS[id]?.includes(m));
    if (who.length === 0) return { kind: 'not-offered' } as const;
    const quiet = who.filter((id) => !j.searched.includes(id));
    if (quiet.length === who.length)
      return {
        kind: 'not-searched',
        sources: quiet,
        answered: false,
      } as const;
    const down = quiet.filter((id) =>
      j.troubles.some((t) => t.source === id && PASSING.includes(t.kind)),
    );
    if (down.length > 0)
      return { kind: 'not-searched', sources: down, answered: true } as const;
    return { kind: 'no-art', with_key: quiet } as const;
  }
  const blamed = (g: Gap | undefined): SourceId[] =>
    g?.kind === 'not-searched'
      ? g.sources
      : g?.kind === 'no-art'
        ? g.with_key
        : [];
  const wanted = (i: JobItemView) =>
    i.decision?.choice !== 'skip' &&
    (i.action === 'auto' || (i.action === 'review' && i.decision !== null));

  async function gather(j: Job) {
    // One step per game, with every image it lacks.
    const games = new Map<string, JobItemView[]>();
    for (const i of j.items) {
      const key = `${j.partOf[i.index]}/${i.entry_id ?? `#${i.index}`}`;
      games.set(key, [...(games.get(key) ?? []), i]);
    }
    const list = [...games.values()];
    const total = list.length;
    const step = Math.max(25, Math.ceil(total / 40));
    if (j.online.includes('libretro') && total > 0) {
      emitProgress(j, 'gather', 0, 0, '', 'libretro');
      await host.tick();
    }
    emitProgress(j, 'gather', 0, total, '');
    for (let n = 0; n < total && !j.cancel; n += step) {
      emitProgress(j, 'gather', n, total, list[n]?.[0]?.name ?? '');
      await host.tick();
      for (const game of list.slice(n, n + step)) ended(j, endingOf(game));
    }
    if (!j.cancel) emitProgress(j, 'gather', total, total, '');
    await host.tick();
    j.view.progress = null;
    j.view.plan = {
      ...summary(j),
      offline: j.offline.map((o) => ({ ...o })),
    };
    j.view.state = j.cancel ? 'cancelled' : 'planned';
    if (!j.cancel) host.noteTroubles?.(j.troubles, j.answered);
    emitChanged(j);
  }

  /** Part `p`'s drive is connected (folder mode: always). */
  const partOnline = (p: Part) =>
    p.id === null || (host.locationOnline?.(p.id) ?? true);
  /** Pauses `j` on part `p`: its drive left (A.2 D56). */
  function pauseOnDrive(j: Job, p: Part, phase: Phase) {
    p.state = 'paused';
    j.view.paused = {
      phase,
      kind: 'volume',
      detail: `the location's drive was disconnected: ${p.root}`,
      ...(p.id !== null && { location: { id: p.id, label: p.label } }),
    };
  }

  async function apply(j: Job) {
    const todo = j.items.filter(
      (i) => i.outcome === null || i.outcome.status === 'not-attempted',
    );
    for (const i of todo) {
      if (!wanted(i)) {
        i.outcome = {
          status:
            i.action === 'none'
              ? (j.gaps.get(i.index)?.kind ?? 'no-art')
              : i.action === 'review' && i.decision === null
                ? 'skipped-review'
                : 'skipped',
          error: null,
          message: null,
        };
      }
    }
    const work = todo.filter(wanted);
    // The counts of the search are of games; what a paused run wrote stays.
    j.tally = { ...j.tally, found: 0, not_searched: 0 };
    const step = Math.max(10, Math.ceil(work.length / 40));
    const updates: (EntryArtUpdate | null)[] = [];
    let ran = 0;
    let n = 0;
    // Like Rust: the parts in order from the cursor; a part's drive is
    // checked before it starts and between its items.
    parts: for (; j.cursor < j.parts.length; j.cursor += 1) {
      const p = j.parts[j.cursor]!;
      if (p.state === 'skipped' || p.state === 'done') continue;
      if (!partOnline(p)) {
        pauseOnDrive(j, p, 'apply');
        break;
      }
      p.state = 'pending';
      const mine = work.filter((i) => j.partOf[i.index] === j.cursor);
      if (mine.length > 0)
        p.journal ??= newJournal(
          p.root,
          j.parts.length > 1 ? j.group : null,
          p.id !== null ? { id: p.id, label: p.label } : null,
        );
      for (const i of mine) {
        if (j.cancel) break parts;
        if (!partOnline(p)) {
          pauseOnDrive(j, p, 'apply');
          break parts;
        }
        if (
          opts.pauseAfter !== null &&
          !j.pausedOnce &&
          ran === opts.pauseAfter
        ) {
          j.pausedOnce = true;
          p.state = 'paused';
          j.view.paused = {
            phase: 'apply',
            kind: 'rate-limit',
            detail: MOCK_PAUSE_DETAIL,
          };
          break parts;
        }
        if (n % step === 0) {
          emitProgress(j, 'apply', n, work.length, i.name);
          await host.tick();
          if (!partOnline(p)) {
            pauseOnDrive(j, p, 'apply');
            break parts;
          }
        }
        n += 1;
        ran += 1;
        const fail =
          i.action === 'auto' && i.decision === null && i.entry_id !== null
            ? mockFailure(i.entry_id)
            : null;
        if (fail) {
          i.outcome = {
            status: 'failed',
            error: fail,
            message: `mock ${fail}: ${i.name}`,
          };
          ended(j, fail === 'no-art' ? 'no-art' : 'failed');
          continue;
        }
        if (i.entry_id === null || !p.journal) continue;
        const update = write(
          p.journal,
          j.view.generation,
          j.marks.get(i.entry_id),
          i.entry_id,
          i.media,
          'present',
        );
        if (update) j.marks.set(update.id, update.art);
        updates.push(update);
        i.outcome = {
          status: i.replaces_existing ? 'replaced' : 'filled',
          error: null,
          message: null,
        };
        ended(j, i.replaces_existing ? 'replaced' : 'filled');
      }
      if (j.cancel) break;
      p.state = 'done';
      if (p.journal) p.journal.complete = true;
    }
    for (const i of work) {
      i.outcome ??= { status: 'not-attempted', error: null, message: null };
    }
    if (work.length > 0) emitProgress(j, 'apply', n, work.length, '');
    await host.tick();
    j.view.result = totals(j);
    j.view.progress = null;
    j.view.state = j.cancel ? 'cancelled' : j.view.paused ? 'paused' : 'done';
    const entries = merged(updates);
    if (entries.length > 0) {
      const ev = { generation: j.view.generation, entries };
      updated.forEach((cb) => cb(ev));
    }
    emitChanged(j);
  }

  function picked(
    generation: number,
    id: number,
    media: Media,
  ): CandidateView[] {
    if (
      !picks ||
      picks.generation !== generation ||
      picks.id !== id ||
      picks.media !== media
    ) {
      throw new BackendError('bad-request', 'list the candidates first');
    }
    return picks.candidates;
  }

  function record(name: string, text: string, mime: string): string {
    exports.push({ name, text });
    if (
      typeof document !== 'undefined' &&
      !/jsdom/i.test(navigator.userAgent)
    ) {
      const url = URL.createObjectURL(new Blob([text], { type: mime }));
      const a = document.createElement('a');
      a.href = url;
      a.download = name;
      a.click();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    }
    return name;
  }

  /**
   * Each call is its own subscription, like Tauri's `listen`: subscribing
   * the same callback twice and dropping one keeps the other.
   */
  const listen = <T>(set: Set<(v: T) => void>, cb: (v: T) => void) => {
    const own = (v: T) => cb(v);
    set.add(own);
    return Promise.resolve(() => {
      set.delete(own);
    });
  };

  /** The images of `j` that these sources could still have (`id media`);
   * no source named = all of them. */
  function waiting(j: Job, sources: readonly string[]): Set<string> {
    return new Set(
      j.items
        .filter(
          (i) =>
            sources.length === 0 ||
            blamed(j.gaps.get(i.index)).some((s) => sources.includes(s)),
        )
        .map((i) => `${i.entry_id} ${i.media}`),
    );
  }

  return {
    exports,
    isBusy: () =>
      job !== null &&
      ['gathering', 'applying', 'paused'].includes(job.view.state),
    async startFill(generation, request) {
      const view = library(generation);
      notRunning();
      if (host.organizing?.()) throw new BackendError('job-running');
      const media = MEDIA.filter(
        (m) => request.media.includes(m) && view.profile.media.includes(m),
      );
      if (media.length === 0) {
        throw new BackendError(
          'bad-request',
          'this layout cannot store the chosen art',
        );
      }
      const bad = request.regions.find(
        (r) => r !== 'rom' && !REGIONS.includes(r),
      );
      if (bad !== undefined) {
        throw new BackendError(
          'bad-request',
          `unknown region \`${String(bad)}\``,
        );
      }
      const ids = [
        ...new Set(request.entry_ids ?? view.entries.map((e) => e.id)),
      ].sort((a, b) => a - b);
      // Like Rust (A.2 D53): one part per connected location with chosen
      // games, in location order; an offline one is left out and named.
      const locations =
        view.locations.length > 0
          ? view.locations
          : [
              {
                index: 0,
                id: null,
                label: view.name,
                path: view.root,
                main: true,
                state: 'online' as const,
                read_at: null,
                games: view.entries.length,
                loose_files: 0,
                writable: true,
              },
            ];
      const chosen = new Map<number, number>();
      for (const id of ids) {
        const e = view.entries[id];
        if (!e) continue;
        const k = e.location ?? 0;
        chosen.set(k, (chosen.get(k) ?? 0) + 1);
      }
      const parts: Part[] = [];
      const partAt = new Map<number, number>();
      const offline: OfflineLocation[] = [];
      for (const l of locations) {
        const count = chosen.get(l.index) ?? 0;
        if (count === 0) continue;
        const on =
          l.id === null ||
          (host.locationOnline?.(l.id) ?? l.state === 'online');
        if (on && l.state !== 'missing' && l.state !== 'ambiguous') {
          partAt.set(l.index, parts.length);
          parts.push({
            location: l.index,
            id: l.id,
            label: l.label,
            root: l.path,
            state: 'pending',
            journal: null,
          });
        } else if (l.id !== null) {
          offline.push({ id: l.id, label: l.label, entries: count });
        }
      }
      if (parts.length === 0) {
        throw new BackendError(
          'location-offline',
          offline[0]?.label ?? view.name,
        );
      }
      const partOf: number[] = [];
      const items: JobItemView[] = [];
      const marks = new Map<number, ArtMarks>();
      // Like Rust's per-job snapshot of settings and keys.
      const sgdb = host.sgdbReady();
      const refused = host.sgdbRefused();
      const warnings = refused ? [MOCK_SGDB_REFUSED_WARNING] : [];
      const troubles: SourceTrouble[] = refused
        ? [{ source: 'steamgriddb', kind: 'auth' }]
        : host.sgdbMissing?.()
          ? [{ source: 'steamgriddb', kind: 'missing-key' }]
          : [];
      const online: readonly SourceId[] = (
        host.sourcesOn?.() ??
        (sgdb || troubles.length > 0
          ? ['libretro', 'steamgriddb']
          : ['libretro'])
      ).filter((id) => OFFERS[id] !== undefined);
      const down =
        online.includes('libretro') &&
        (opts.sources === 'down' ||
          (opts.sources === 'down-once' && seq === 0));
      if (down) troubles.push({ source: 'libretro', kind: 'not-responding' });
      const limited = online.includes('libretro') && opts.sources === 'limited';
      if (limited)
        troubles.push(
          { source: 'libretro', kind: 'limited' },
          { source: 'libretro-database', kind: 'not-responding' },
        );
      const refusing =
        opts.sources === 'closed' || opts.sources === 'app-rejected'
          ? opts.sources
          : null;
      if (sgdb && refusing)
        troubles.push({ source: 'steamgriddb', kind: refusing });
      const libretro =
        online.includes('libretro') &&
        !down &&
        !limited &&
        opts.sources !== 'empty';
      const searched = online.filter((id) =>
        id === 'libretro'
          ? !down && !limited
          : id === 'steamgriddb' && sgdb && !refusing,
      );
      // Like Rust: only what that job left waiting for these sources.
      const { pending } = request;
      const only = pending && waiting(current(pending.job), pending.sources);
      if (only?.size === 0)
        throw new BackendError('bad-request', 'nothing is pending');
      const facts = { online, searched, troubles };
      const gaps = new Map<number, Gap>();
      for (const id of ids) {
        const e = view.entries[id];
        if (!e) continue;
        const part = partAt.get(e.location ?? 0);
        if (part === undefined) continue;
        marks.set(e.id, e.art);
        for (const m of media) {
          const mark = e.art[m];
          const replace = request.overwrite === 'backup' && mark === 'present';
          if (mark !== 'missing' && !replace) continue;
          if (only && !only.has(`${e.id} ${m}`)) continue;
          const c = candidatesFor(
            e,
            m,
            request.strategy,
            sgdb && !refusing,
            libretro,
          );
          partOf.push(part);
          const gap = c.action === 'none' ? gapOf(facts, m) : undefined;
          if (gap) gaps.set(items.length, gap);
          items.push({
            index: items.length,
            entry_id: e.id,
            folder: view.systems[e.system]?.folder ?? '',
            name: e.name,
            media: m,
            action: c.action,
            confidence: c.candidates[0]?.confidence ?? null,
            note: c.note,
            none_reason: c.action === 'none' ? noneReason(gap) : null,
            candidates: c.candidates,
            replaces_existing: mark === 'present',
            decision: null,
            outcome: null,
          });
        }
      }
      seq += 1;
      const j: Job = {
        view: {
          id: seq,
          generation,
          state: 'gathering',
          progress: null,
          paused: null,
          plan: null,
          decided: 0,
          skipped: 0,
          ready: 0,
          journals: [],
          locations: [],
          locations_written: [],
          result: null,
          error: null,
        },
        items,
        marks,
        cancel: false,
        pausedOnce: false,
        parts,
        partOf,
        cursor: 0,
        offline,
        group: `group-${seq + 1}`,
        earlier: [],
        gaps,
        warnings,
        troubles,
        answered: sgdb && !refusing ? ['steamgriddb'] : [],
        online,
        searched,
        tally: noTally(),
        landed: [],
      };
      job = j;
      void gather(j);
      return snapshot(j);
    },
    async checkFillSources(id, sources) {
      current(id);
      await host.tick();
      return sources.map((source) => ({
        source: source as AskedId,
        answers:
          source === 'libretro' || source === 'libretro-database'
            ? opts.sources !== 'down'
            : source === 'steamgriddb' && host.sgdbReady(),
        asked_at: host.now,
      }));
    },
    fillJob: () => Promise.resolve(job ? snapshot(job) : null),
    async fillJobItems(id, filter) {
      const j = current(id);
      return j.items
        .filter((i) =>
          filter === 'all'
            ? true
            : filter === 'failed'
              ? i.outcome?.status === 'failed'
              : i.action === filter,
        )
        .map((i) => ({ ...i }));
    },
    async decideFill(id, decisions) {
      const j = current(id);
      const after = j.view.state === 'done';
      if (j.view.state !== 'planned' && !after) {
        throw new BackendError(
          'bad-request',
          'decisions are taken before the job runs',
        );
      }
      // Like Rust: validate every decision before recording any.
      for (const d of decisions) {
        const item = j.items[d.index];
        if (!item) throw new BackendError('bad-request', `no item ${d.index}`);
        const count = item.candidates.length;
        if (count === 0) {
          throw new BackendError(
            'bad-request',
            `item ${d.index} has nothing to decide`,
          );
        }
        if (
          after &&
          item.outcome?.status !== 'skipped-review' &&
          item.outcome?.status !== 'skipped'
        ) {
          throw new BackendError(
            'bad-request',
            `item ${d.index} is already done`,
          );
        }
        if (d.choice === 'pick' && d.candidate >= count) {
          throw new BackendError(
            'bad-request',
            `no candidate ${d.candidate} for item ${d.index}`,
          );
        }
      }
      for (const d of decisions) {
        const { index, ...decision } = d;
        const item = j.items[index]!;
        item.decision = decision as Decision;
        if (after && item.outcome)
          item.outcome = {
            ...item.outcome,
            status: d.choice === 'skip' ? 'skipped' : 'skipped-review',
          };
      }
      if (after) j.view.result = totals(j);
      return snapshot(j);
    },
    async runFill(id) {
      const j = current(id);
      const after = j.view.state === 'done';
      if (j.view.state !== 'planned' && !after) {
        throw new BackendError('bad-request', 'the job is not ready to run');
      }
      if (!j.items.some(after ? isReady : wanted))
        throw new BackendError('nothing-to-write');
      if (after) {
        // Like Rust: a journal of its own for what was reviewed later.
        const again = new Set<number>();
        for (const i of j.items.filter(isReady)) {
          i.outcome = null;
          again.add(j.partOf[i.index]!);
        }
        for (const k of again) {
          const p = j.parts[k]!;
          if (p.journal) j.earlier.push(p.journal);
          p.journal = null;
          p.state = 'pending';
        }
        j.cursor = 0;
      }
      j.view.state = 'applying';
      void apply(j);
      return snapshot(j);
    },
    async resumeFill(id) {
      const j = current(id);
      if (j.view.state !== 'paused') {
        throw new BackendError('bad-request', 'the job is not paused');
      }
      // Like Rust: a part paused because its drive left resumes only once
      // it is back (the webview gates «Reanudar», A.2 D56).
      const p = j.parts[j.cursor];
      if (p && j.view.paused?.kind === 'volume' && !partOnline(p)) {
        throw new BackendError('location-offline', p.label);
      }
      if (p?.state === 'paused') p.state = 'pending';
      j.view.paused = null;
      j.view.state = 'applying';
      void apply(j);
      return snapshot(j);
    },
    async skipFillLocation(id) {
      const j = current(id);
      const p = j.parts[j.cursor];
      if (
        j.view.state !== 'paused' ||
        j.view.paused?.kind !== 'volume' ||
        !j.view.paused.location ||
        !p
      ) {
        throw new BackendError(
          'bad-request',
          'only a job paused on a drive can go on without it',
        );
      }
      // «Continuar sin {disco}»: its items stay not attempted.
      p.state = 'skipped';
      j.cursor += 1;
      j.view.paused = null;
      if (j.parts.slice(j.cursor).every((x) => x.state !== 'pending')) {
        j.view.state = 'done';
        j.view.result = totals(j);
        emitChanged(j);
        return snapshot(j);
      }
      j.view.state = 'applying';
      void apply(j);
      return snapshot(j);
    },
    async cancelFill(id) {
      const j = current(id);
      j.cancel = true;
      if (j.view.state === 'planned' || j.view.state === 'paused') {
        j.view.state = 'cancelled';
        j.view.paused = null;
        emitChanged(j);
      }
      return snapshot(j);
    },
    async candidateArt(id, index, candidate) {
      const c = current(id).items[index]?.candidates[candidate];
      if (!c)
        throw new BackendError('bad-request', `no candidate ${candidate}`);
      await host.tick();
      return svgImage(
        c.name,
        current(id).items[index]!.media,
        (index * 53 + candidate * 97) % 360,
      );
    },
    async undoLastJob(generation) {
      notRunning();
      // Like Rust: a paused job resumes into its journal; only this library's journals.
      if (job?.view.state === 'paused') throw new BackendError('job-running');
      const view = library(generation);
      const roots = new Set([view.root, ...view.locations.map((l) => l.path)]);
      const journal = [...journals]
        .reverse()
        .find((j) => !j.undone && roots.has(j.root));
      if (!journal) throw new BackendError('nothing-to-undo');
      // Like Rust: the last job is every journal of its group (A.2 D55).
      const group = journal.group
        ? journals.filter((j) => j.group === journal.group && !j.undone)
        : [journal];
      let removed = 0;
      let restored = 0;
      const updates: (EntryArtUpdate | null)[] = [];
      for (const g of [...group].reverse()) {
        const r = revert(g);
        removed += r.removed.length;
        restored += r.restored.length;
        updates.push(...r.updates);
      }
      return {
        job: journal.job,
        removed,
        restored,
        kept: 0,
        entries: merged(updates),
      };
    },
    undoJournal(job) {
      const journal = journals.find((j) => j.job === job && !j.undone);
      if (!journal) return null;
      const { removed, restored } = revert(journal);
      return {
        job,
        removed,
        restored,
        skipped_modified: [],
        skipped_occupied: [],
        dirs_removed: [],
        archive_lost: [],
      };
    },
    jobHistory: () =>
      Promise.resolve(
        [...journals].reverse().map((j) => ({
          job: j.job,
          root: j.root,
          created_at: iso(j.createdAt),
          entries: j.changes.length,
          complete: j.complete,
          undone: j.undone,
          kind: 'fill' as const,
          undoable: true,
          ...(j.group !== null && { group: j.group }),
          ...(j.location !== null && { location: { ...j.location } }),
        })),
      ),
    onJobProgress: (cb) => listen(progress, cb),
    onJobChanged: (cb) => listen(changed, cb),
    onEntriesUpdated: (cb) => listen(updated, cb),
    async entryCandidates(generation, id, media, opts) {
      notRunning();
      const e = entry(generation, id);
      const view = library(generation);
      const kept = !view.profile.media.includes(media);
      if (kept && (LEGACY_MEDIA as readonly Media[]).includes(media)) {
        throw new BackendError(
          'bad-request',
          'this layout cannot store that media',
        );
      }
      if (
        opts?.style !== undefined &&
        !Object.values(MOCK_STYLES).some((l) => l.includes(opts.style!))
      ) {
        throw new BackendError(
          'bad-request',
          `unknown style \`${opts.style}\``,
        );
      }
      const scenario = readMockSgdb();
      const sgdbOn = host.sgdbReady() && scenario !== 'no-key';
      if (sgdbOn && scenario === 'offline') {
        throw new BackendError('network', 'steamgriddb: offline');
      }
      const game = sgdbPicks.get(romKey(generation, id))?.id ?? mockGameId(e);
      const animated = host.sgdbAnimated?.() ?? false;
      const page = opts?.page ?? 0;
      if (page > 0) {
        if (page > 3) throw new BackendError('bad-request', 'no more pages');
        const listed = picked(generation, id, media);
        const more =
          sgdbOn && scenario !== 'empty'
            ? mockSgdbAssets(
                e,
                media,
                page,
                opts?.style,
                listed.length,
                false,
                game,
              )
            : [];
        picks!.candidates = [...listed, ...more];
        picks!.pages = Math.max(picks!.pages ?? 1, page + 1);
        await host.tick();
        return more.map((c) => ({ ...c }));
      }
      const t = mockTitle(e.name);
      const legacy = (LEGACY_MEDIA as readonly Media[]).includes(media);
      const libretro =
        legacy || media === 'logo'
          ? [
              cand(0, `${t} (USA)`, ['usa'], 'canonical', 100),
              cand(1, `${t} (Europe)`, ['europe'], 'title-exact', 95),
              ...(legacy
                ? [cand(2, `${t} (Japan)`, ['japan'], 'fuzzy', 80)]
                : []),
            ]
          : [];
      const sgdb =
        !sgdbOn || scenario === 'empty'
          ? []
          : media === 'cover' && opts?.style === undefined
            ? grids(e)
            : legacy && media !== 'cover'
              ? []
              : mockSgdbAssets(e, media, 0, opts?.style, 0, animated, game);
      // SteamGridDB comes first for the new types (it is their source).
      const ordered = legacy ? [...libretro, ...sgdb] : [...sgdb, ...libretro];
      const candidates = ordered.map((c, index) => ({ ...c, index }));
      // Like Rust: the plan's reason on index 0 (canonical beat a title match).
      if (candidates[0]) candidates[0].reason = { why: 'better-match' };
      picks = { generation, id, media, candidates, kept, pages: 1 };
      await host.tick();
      return candidates.map((c) => ({ ...c }));
    },
    async entryCandidateArt(generation, id, media, candidate, thumb, animated) {
      entry(generation, id);
      const c = picked(generation, id, media)[candidate];
      if (!c)
        throw new BackendError('bad-request', `no candidate ${candidate}`);
      const hue = (id * 31 + candidate * 97) % 360;
      if (
        (LEGACY_MEDIA as readonly Media[]).includes(media) &&
        c.source !== 'steamgriddb'
      ) {
        return svgImage(c.name, media, hue);
      }
      const label = c.style ? `${c.name} · ${c.style}` : c.name;
      return mockShapeImage(
        label,
        media,
        hue,
        !thumb && animated === true && c.animated === true,
      );
    },
    async setEntryArt(generation, id, media, candidate) {
      notRunning();
      const view = library(generation);
      entry(generation, id);
      if (!picked(generation, id, media)[candidate]) {
        throw new BackendError('bad-request', `no candidate ${candidate}`);
      }
      const key = `${romKey(generation, id)}|${media}`;
      pins.set(key, (pins.get(key) ?? 0) + 1);
      host.artPicked?.(
        generation,
        id,
        media,
        picked(generation, id, media)[candidate]!,
      );
      const art = entry(generation, id).art;
      if (picks?.kept) {
        // Kept in Coverly (D26): no journal, nothing written in the library.
        const update = { id, art: { ...art, [media]: 'kept' as const } };
        if (host.current()?.generation === generation) host.patch([update]);
        await host.tick();
        return [update];
      }
      const journal = newJournal(view.root);
      journal.complete = true;
      return merged([write(journal, generation, art, id, media, 'present')]);
    },
    async sgdbGames(generation, id, query) {
      notRunning();
      const e = entry(generation, id);
      if (!host.sgdbReady() || readMockSgdb() === 'no-key') return [];
      if (readMockSgdb() === 'offline') {
        throw new BackendError('network', 'steamgriddb: offline');
      }
      const current =
        sgdbPicks.get(romKey(generation, id))?.id ?? mockGameId(e);
      await host.tick();
      return mockSgdbGames(e, query, current);
    },
    async setSgdbGame(generation, id, game) {
      notRunning();
      const e = entry(generation, id);
      const key = romKey(generation, id);
      if (game === null) {
        sgdbPicks.delete(key);
        return null;
      }
      let picked: SgdbGameView | undefined;
      if ('steam' in game) {
        if (!/^\d{1,10}$/.test(game.steam)) {
          throw new BackendError(
            'bad-request',
            'a Steam app id is 1 to 10 digits',
          );
        }
        picked = {
          id: 700000 + Number(game.steam.slice(-5)),
          name: `${mockTitle(e.name)} (Steam ${game.steam})`,
          year: 2012,
          verified: true,
          current: true,
        };
      } else {
        picked = mockSgdbGames(e, undefined, game.id).find(
          (g) => g.id === game.id,
        ) ?? {
          id: game.id,
          name: mockTitle(e.name),
          year: null,
          verified: false,
          current: true,
        };
      }
      const stored = { ...picked, current: true };
      sgdbPicks.set(key, stored);
      await host.tick();
      return stored;
    },
    async clearEntryChoice(generation, id, media, forget) {
      notRunning();
      const key = `${romKey(generation, id)}|${media}`;
      const n = forget ? 0 : (pins.get(key) ?? 0);
      const art = entry(generation, id).art;
      let next = { ...art };
      if (n <= 1) {
        pins.delete(key);
        // The last pin of a kept slot goes: nothing is kept any more.
        if (art[media] === 'kept') {
          const { [media]: _gone, ...rest } = next;
          next = rest as typeof art;
        }
      } else {
        pins.set(key, n - 1);
      }
      const update = { id, art: next };
      if (host.current()?.generation === generation) host.patch([update]);
      return [update];
    },
    manualIdentity(generation, id) {
      return manual.get(romKey(generation, id)) ?? null;
    },
    async searchEntryArt(generation, id, media, query) {
      notRunning();
      entry(generation, id);
      if (!library(generation).profile.media.includes(media)) {
        throw new BackendError(
          'bad-request',
          'this layout cannot store that media',
        );
      }
      const q = cleanQuery(query);
      const candidates = [
        cand(0, `${q} (USA)`, ['usa'], 'title-exact', 95),
        cand(1, `${q} (Europe)`, ['europe'], 'title-exact', 95),
        cand(2, `${q} (Japan)`, ['japan'], 'fuzzy', 80),
      ];
      searches = { generation, id, media, candidates };
      await host.tick();
      return candidates.map((c) => ({ ...c }));
    },
    async entrySearchArt(generation, id, media, candidate) {
      entry(generation, id);
      const c = searched(generation, id, media)[candidate];
      if (!c) throw new BackendError('bad-request', 'search first');
      return svgImage(c.name, media, (id * 17 + candidate * 61) % 360);
    },
    async setEntryArtFromSearch(generation, id, media, candidate) {
      notRunning();
      const view = library(generation);
      const c = searched(generation, id, media)[candidate];
      if (!c) throw new BackendError('bad-request', 'search first');
      const journal = newJournal(view.root);
      journal.complete = true;
      const art = entry(generation, id).art;
      const out = merged([
        write(journal, generation, art, id, media, 'present'),
      ]);
      manual.set(romKey(generation, id), c.name);
      return out;
    },
    async clearIdentityOverride(generation, id) {
      manual.delete(romKey(generation, id));
    },
    async setEntryArtFromFile(generation, id, media) {
      notRunning();
      const view = library(generation);
      entry(generation, id);
      if (opts.pick === 'cancel') return null;
      if (opts.pick === 'not-image') {
        throw new BackendError('bad-image', 'not an image');
      }
      const journal = newJournal(view.root);
      journal.complete = true;
      const art = entry(generation, id).art;
      return merged([write(journal, generation, art, id, media, 'present')]);
    },
    async removeEntryArt(generation, id, media) {
      notRunning();
      const view = library(generation);
      const art = entry(generation, id).art;
      if (art[media] !== 'present') {
        throw new BackendError('art-missing', media);
      }
      const journal = newJournal(view.root);
      journal.complete = true;
      return merged([write(journal, generation, art, id, media, 'missing')]);
    },
    async exportAudit(generation, format) {
      const view = library(generation);
      const media = view.profile.media;
      if (format === 'csv') {
        const rows = [
          [
            'system',
            'folder',
            'rel_path',
            'stem',
            'size',
            'modified',
            ...media,
          ],
          ...view.entries.map((e) => {
            const s = view.systems[e.system];
            return [
              s?.system_id ?? '',
              s?.folder ?? '',
              e.rel_path,
              e.name,
              e.size,
              iso(e.mtime),
              ...media.map((m) => e.art[m] ?? 'unsupported'),
            ];
          }),
        ];
        return record('coverly-audit.csv', csvText(rows), 'text/csv');
      }
      const json = {
        root: view.root,
        profile_id: view.profile.id,
        media,
        entries: view.entries.map((e) => ({
          rel_path: e.rel_path,
          art: e.art,
        })),
      };
      return record(
        'coverly-audit.json',
        JSON.stringify(json, null, 2),
        'application/json',
      );
    },
    async exportJobReport(id, format) {
      const j = current(id);
      if (!j.view.result)
        throw new BackendError('bad-request', 'the job has not run yet');
      const name = `coverly-job-${id}.${format}`;
      if (format === 'json') {
        return record(
          name,
          JSON.stringify({ ...j.view.result, items: j.items }, null, 2),
          'application/json',
        );
      }
      const rows = [
        [
          'folder',
          'rel_path',
          'media',
          'status',
          'source',
          'name',
          'error',
          'message',
        ],
        ...j.items.map((i) => {
          const wrote =
            i.outcome?.status === 'filled' || i.outcome?.status === 'replaced';
          return [
            i.folder,
            i.name,
            i.media,
            i.outcome?.status ?? 'not-attempted',
            wrote ? (i.candidates[0]?.source ?? '') : '',
            wrote ? (i.candidates[0]?.name ?? '') : '',
            i.outcome?.error ?? '',
            i.outcome?.message ?? '',
          ];
        }),
      ];
      return record(name, csvText(rows), 'text/csv');
    },
  };
}
