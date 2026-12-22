/**
 * Game sheets in the browser mock (tanda B §7.2), with Rust's checks and
 * shapes. `?mockSheet=` picks what the sources know: `full` (mixed
 * origins, the default), `empty` (only the file name), `offline` (every
 * sheet read-only, its drive away) or `igdb` (`full` plus live IGDB rows
 * after «Actualizar desde las fuentes»).
 */
import { BackendError } from '@/ipc/errors';
import { MEDIA } from '@/ipc/types';
import type {
  ArtOriginView,
  CandidateView,
  EntryView,
  ExtIdView,
  FieldId,
  FieldValueView,
  GameIdKind,
  GameSheetView,
  KeptArtView,
  Media,
  SheetFieldView,
  SheetSource,
  SourceNote,
} from '@/ipc/types';
import { artMark } from '@/lib/artMarks';
import {
  FIELD_IDS,
  GAME_ID_KINDS,
  LINKED_KINDS,
  validExtId,
  validValue,
} from '@/lib/sheet';

export type MockSheetScenario = 'full' | 'empty' | 'offline' | 'igdb';

const SCENARIOS: readonly MockSheetScenario[] = [
  'full',
  'empty',
  'offline',
  'igdb',
];

/** `?mockSheet=`, else `full`. */
export function readMockSheet(): MockSheetScenario {
  if (typeof window === 'undefined') return 'full';
  const v = new URLSearchParams(window.location.search).get('mockSheet');
  return (SCENARIOS as readonly string[]).includes(v ?? '')
    ? (v as MockSheetScenario)
    : 'full';
}

interface Row {
  field: FieldId;
  qualifier: string;
  source: SheetSource;
  value: FieldValueView | null;
}

/** One game's stored rows, ids and kept art. */
interface Stored {
  rows: Row[];
  ids: { kind: GameIdKind; source: SheetSource; value: string | null }[];
  kept: KeptArtView[];
  gathered_at: number;
  refreshed_at?: number;
  notes: Partial<Record<SheetSource, SourceNote>>;
  live: Row[];
}

const DEVELOPERS = ['Tidal Studio', 'Harbor Works', 'Northlight Games'];
const PUBLISHERS = ['Lantern Soft', 'Bright Field', 'Atlas Interactive'];
const GENRES = [['Action', 'Adventure'], ['Puzzle'], ['Racing', 'Arcade']];

/** The title of an entry name: before the first `(`. */
const titleOf = (name: string) => name.replace(/\s*[([].*$/, '').trim() || name;

const list = (items: string[]): FieldValueView => ({ kind: 'list', items });
const text = (t: string): FieldValueView => ({ kind: 'text', text: t });

/** Where the images of `e` came from: one source per game, by its id, and
 * now and then a cover somebody changed later. */
function mockOrigins(e: EntryView, now: number): ArtOriginView[] {
  const from = (
    [
      { source: 'libretro', format: 'png', link: true },
      { source: 'gametdb', language: 'en', format: 'jpg', link: true },
      { source: 'screenscraper', language: 'es', format: 'png', link: false },
    ] as const
  )[e.id % 3]!;
  return MEDIA.filter((m) => artMark(e, m) === 'present').map((slot, i) => ({
    slot,
    ...from,
    size: slot === 'cover' ? [512, 716] : [640, 480],
    bytes: 96_000 + (e.id % 40) * 4096 + i * 1024,
    written_at: now - 86_400,
    changed: slot === 'cover' && e.id % 7 === 5,
  }));
}

/** What the sources know of `e` in `scenario`. */
function seed(e: EntryView, scenario: MockSheetScenario, now: number): Stored {
  const title = titleOf(e.name);
  const regions = e.regions.length ? e.regions : ['World'];
  const rows: Row[] = [
    { field: 'title', qualifier: '', source: 'scan', value: text(title) },
    {
      field: 'region',
      qualifier: '',
      source: 'scan',
      value: list([...regions]),
    },
  ];
  const stored: Stored = {
    rows,
    ids: [],
    kept: [],
    gathered_at: now - 3600,
    notes: {},
    live: [],
  };
  if (scenario === 'empty') return stored;
  const k = e.id % 3;
  const year = 1996 + (e.id % 20);
  rows.push(
    { field: 'title', qualifier: '', source: 'nointro', value: text(title) },
    {
      field: 'developer',
      qualifier: '',
      source: 'gametdb',
      value: list([DEVELOPERS[k]!]),
    },
    {
      field: 'developer',
      qualifier: '',
      source: 'screenscraper',
      value: list([`${DEVELOPERS[k]!} Ltd.`]),
    },
    {
      field: 'publisher',
      qualifier: '',
      source: 'libretro',
      value: list([PUBLISHERS[k]!]),
    },
    {
      field: 'release-date',
      qualifier: '',
      source: 'gametdb',
      value: {
        kind: 'date',
        date: `${year}-${String((e.id % 12) + 1).padStart(2, '0')}-14`,
      },
    },
    {
      field: 'release-date',
      qualifier: 'jp',
      source: 'screenscraper',
      value: { kind: 'date', date: `${year}-03` },
    },
    {
      field: 'genres',
      qualifier: '',
      source: 'screenscraper',
      value: list(GENRES[k]!),
    },
    {
      field: 'players',
      qualifier: '',
      source: 'libretro',
      value: { kind: 'players', min: 1, max: 1 + (e.id % 4) },
    },
    {
      field: 'rating',
      qualifier: '',
      source: 'screenscraper',
      value: { kind: 'score', score: 60 + (e.id % 35) },
    },
    {
      field: 'description',
      qualifier: 'en',
      source: 'screenscraper',
      value: text(
        `${title} follows a courier across a flooded coast, trading favours between harbour towns. ` +
          'Each district hides a shortcut that only opens once the tide turns, so routes change through the day. ' +
          'Later chapters add a second courier and a shared map that both players redraw as they go.',
      ),
    },
    {
      field: 'description',
      qualifier: 'es',
      source: 'screenscraper',
      value: text(
        `${title} sigue a una mensajera por una costa inundada, con favores entre pueblos de puerto. ` +
          'Cada distrito esconde un atajo que solo se abre cuando cambia la marea, así que las rutas cambian a lo largo del día. ' +
          'Los capítulos finales añaden una segunda mensajera y un mapa compartido que ambas redibujan.',
      ),
    },
    {
      field: 'age-rating',
      qualifier: 'pegi',
      source: 'gametdb',
      value: text('7'),
    },
    {
      field: 'age-rating',
      qualifier: 'esrb',
      source: 'gametdb',
      value: text('E'),
    },
    {
      field: 'series',
      qualifier: '',
      source: 'screenscraper',
      value: { kind: 'series', name: 'Harbor', number: String(1 + k) },
    },
    {
      field: 'language',
      qualifier: '',
      source: 'gametdb',
      value: list(['en', 'es', 'fr']),
    },
  );
  stored.ids.push(
    {
      kind: 'screenscraper',
      source: 'screenscraper',
      value: String(19000 + e.id),
    },
    { kind: 'steamgriddb', source: 'user', value: String(5200 + e.id) },
  );
  // Every other game keeps a background too: the full sheet's hero, with
  // the drive connected or not.
  if (e.id % 2 === 0)
    stored.kept.push({
      slot: 'background',
      source: 'steamgriddb',
      author: 'tideline',
      size: [1920, 620],
      chosen_at: now - 7200,
      animated: false,
      stored: true,
    });
  stored.kept.push({
    slot: 'logo',
    source: 'steamgriddb',
    author: 'lantern',
    size: [1600, 600],
    chosen_at: now - 7200,
    animated: false,
    stored: true,
  });
  stored.notes = {
    gametdb: 'ok',
    libretro: 'ok',
    nointro: 'ok',
    screenscraper: 'ok',
    igdb: 'off',
  };
  // ScreenScraper rows come from a refresh only (as in Rust).
  stored.refreshed_at = stored.gathered_at;
  return stored;
}

/** Best first, per field (Rust `resolve`): the person's value, then the
 * sources by the field's order (here: the order they were added). */
const RANK: SheetSource[] = [
  'user',
  'gametdb',
  'titledb',
  'nointro',
  'libretro',
  'screenscraper',
  'igdb',
  'scan',
];

function resolve(s: Stored): SheetFieldView[] {
  const out: SheetFieldView[] = [];
  const all = [...s.rows, ...s.live];
  for (const field of FIELD_IDS) {
    const quals = [
      ...new Set(all.filter((r) => r.field === field).map((r) => r.qualifier)),
    ];
    if (!quals.length) quals.push(field === 'description' ? 'en' : '');
    for (const qualifier of quals.sort()) {
      const rows = all
        .filter((r) => r.field === field && r.qualifier === qualifier)
        .sort((a, b) => RANK.indexOf(a.source) - RANK.indexOf(b.source));
      const best = rows[0];
      const live = best && s.live.includes(best);
      out.push({
        field,
        qualifier,
        value: best?.value ?? null,
        origin: best?.source ?? null,
        edited: best?.source === 'user',
        ...(best ? { fetched_at: s.gathered_at } : {}),
        alternatives: rows
          .slice(1)
          .filter((r): r is Row & { value: FieldValueView } => r.value !== null)
          .map((r) => ({ source: r.source, value: r.value })),
        ...(live ? { live: true as const } : {}),
      });
    }
  }
  return out;
}

function extIds(s: Stored): ExtIdView[] {
  return GAME_ID_KINDS.map((kind) => {
    const rows = s.ids
      .filter((r) => r.kind === kind && (r.source === 'user' || r.value))
      .sort((a, b) => RANK.indexOf(a.source) - RANK.indexOf(b.source));
    const best = rows[0];
    return {
      kind,
      value: best?.value ?? null,
      origin: best?.source ?? null,
      edited: best?.source === 'user',
      link: LINKED_KINDS.has(kind) && !!best?.value,
    };
  });
}

export interface MockSheetDeps {
  entryOf(gen: number, id: number): EntryView;
  tick(): Promise<void>;
  now: number;
  /** Links «opened», for tests (`ext:wikidata:Q42`). */
  opened: string[];
}

export function createMockSheet(
  deps: MockSheetDeps,
  scenario: MockSheetScenario = readMockSheet(),
) {
  const sheets = new Map<string, Stored>();
  const stored = (e: EntryView): Stored => {
    const key = e.rel_path;
    let s = sheets.get(key);
    if (!s) {
      s = seed(e, scenario, deps.now);
      sheets.set(key, s);
    }
    return s;
  };
  const view = (e: EntryView, request: number): GameSheetView => {
    const s = stored(e);
    const offline = scenario === 'offline';
    return {
      request,
      game_id: `g-${e.id.toString(16).padStart(4, '0')}`,
      editable: !offline,
      ...(offline ? { readonly_reason: 'offline' as const } : {}),
      fields: resolve(s),
      ext_ids: extIds(s),
      ...(e.id % 2
        ? { serial: `GTS${String.fromCharCode(69 + (e.id % 3))}01` }
        : {}),
      gathered_at: s.gathered_at,
      ...(s.refreshed_at ? { refreshed_at: s.refreshed_at } : {}),
      notes: s.notes,
      kept_art: s.kept,
      art_origins: scenario === 'empty' ? [] : mockOrigins(e, deps.now),
    };
  };
  const editable = (gen: number, id: number): EntryView => {
    const e = deps.entryOf(gen, id);
    if (scenario === 'offline')
      throw new BackendError('location-offline', 'TinyExt');
    return e;
  };
  return {
    async gameSheet(gen: number, id: number, request: number) {
      const e = deps.entryOf(gen, id);
      await deps.tick();
      return view(e, request);
    },
    async refreshGameSheet(gen: number, id: number, request: number) {
      const e = editable(gen, id);
      await deps.tick();
      await deps.tick();
      const s = stored(e);
      s.refreshed_at = Math.floor(Date.now() / 1000);
      if (scenario === 'igdb') {
        s.notes = { ...s.notes, igdb: 'ok', libretro: 'not-found' };
        s.live = [
          {
            field: 'rating',
            qualifier: '',
            source: 'igdb',
            value: { kind: 'score', score: 84 },
          },
          {
            field: 'series',
            qualifier: '',
            source: 'igdb',
            value: { kind: 'series', name: 'Harbor Saga' },
          },
        ];
        s.ids = s.ids.filter((r) => r.source !== 'igdb');
        s.ids.push({
          kind: 'igdb',
          source: 'igdb',
          value: String(1942 + e.id),
        });
      } else {
        s.notes = { ...s.notes, screenscraper: 'offline' };
      }
      return view(e, request);
    },
    async setGameField(
      gen: number,
      id: number,
      field: FieldId,
      qualifier: string,
      value: FieldValueView | null,
    ) {
      if (!FIELD_IDS.includes(field))
        throw new BackendError('bad-field', field);
      const checked =
        value === null ? null : validValue(field, qualifier, value);
      if (value !== null && !checked)
        throw new BackendError('bad-field', field);
      const e = editable(gen, id);
      await deps.tick();
      const s = stored(e);
      s.rows = s.rows.filter(
        (r) =>
          !(
            r.field === field &&
            r.qualifier === qualifier &&
            r.source === 'user'
          ),
      );
      s.rows.push({ field, qualifier, source: 'user', value: checked });
      return view(e, 0);
    },
    async revertGameField(
      gen: number,
      id: number,
      field: FieldId,
      qualifier: string,
    ) {
      const e = editable(gen, id);
      await deps.tick();
      const s = stored(e);
      s.rows = s.rows.filter(
        (r) =>
          !(
            r.field === field &&
            r.qualifier === qualifier &&
            r.source === 'user'
          ),
      );
      return view(e, 0);
    },
    async setGameExtId(
      gen: number,
      id: number,
      kind: GameIdKind,
      value: string | null,
    ) {
      if (!GAME_ID_KINDS.includes(kind))
        throw new BackendError('bad-ext-id', kind);
      const raw = value?.trim() ?? '';
      const checked = raw ? validExtId(kind, raw) : null;
      if (raw && !checked) throw new BackendError('bad-ext-id', kind);
      const e = editable(gen, id);
      await deps.tick();
      const s = stored(e);
      s.ids = s.ids.filter((r) => !(r.kind === kind && r.source === 'user'));
      s.ids.push({ kind, source: 'user', value: checked });
      return view(e, 0);
    },
    async revertGameExtId(gen: number, id: number, kind: GameIdKind) {
      const e = editable(gen, id);
      await deps.tick();
      const s = stored(e);
      s.ids = s.ids.filter((r) => !(r.kind === kind && r.source === 'user'));
      return view(e, 0);
    },
    openExtId(kind: GameIdKind, value: string) {
      const checked = validExtId(kind, value);
      if (!checked || !LINKED_KINDS.has(kind))
        return Promise.reject(new BackendError('bad-ext-id', kind));
      deps.opened.push(`ext:${kind}:${checked}`);
      return Promise.resolve();
    },
    openArtOrigin(gen: number, id: number, media: Media) {
      const e = editable(gen, id);
      const o = view(e, 0).art_origins.find((x) => x.slot === media);
      if (!o?.link)
        return Promise.reject(new BackendError('not-found', 'art origin'));
      deps.opened.push(`art-origin:${media}`);
      return Promise.resolve();
    },
    /** The kept slots of a game, for the mock's art reads. */
    /** A gallery pick, kept by the library (Rust `keep_pick`). */
    keep(e: EntryView, media: Media, c: CandidateView) {
      const s = stored(e);
      s.kept = s.kept.filter((k) => k.slot !== media);
      s.kept.push({
        slot: media,
        source: c.source,
        ...(c.asset_id !== undefined ? { asset_id: c.asset_id } : {}),
        ...(c.author ? { author: c.author } : {}),
        ...(c.size ? { size: c.size } : {}),
        chosen_at: deps.now,
        animated: c.animated === true,
        stored: true,
      });
    },
    keptOf(e: EntryView): Media[] {
      return stored(e)
        .kept.filter((k) => k.stored)
        .map((k) => k.slot);
    },
  };
}
