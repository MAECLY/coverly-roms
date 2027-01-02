import type {
  GameFactsView,
  RuleAchievementValue,
  RuleIntegrityValue,
} from '@/ipc/collectionTypes';
import type { PlayStatus, VariantKey } from '@/ipc/playerTypes';
import { MEDIA, type EntryView, type Media, type Region } from '@/ipc/types';

import type { Game } from './games';
import { queryTokens } from './search';

export type ArtFilter = 'all' | 'missing-any' | `missing-${Media}` | 'complete';

export const ART_FILTERS: readonly ArtFilter[] = [
  'all',
  'missing-any',
  ...MEDIA.map((m) => `missing-${m}` as const),
  'complete',
];

/** The «Mostrar juegos que» chips (addon views D14). */
export type ContentKey = 'updates' | 'missing' | 'dlc' | 'demos';

export const CONTENT_KEYS: readonly ContentKey[] = [
  'updates',
  'missing',
  'dlc',
  'demos',
];

/** Each chip pressed or not; pressed chips combine with AND. */
export type ContentFilters = Readonly<Record<ContentKey, boolean>>;

/**
 * The 3.1 seam (spec §10): true when an offline title list knows a version
 * above the game's installed one. Rust decides it with `version_order`
 * (TypeScript never orders versions); there is no title list yet, so the
 * library passes none and «Le falta la última actualización» compares
 * only within the library (`Game.missing`, D6).
 */
export type BehindLatest = (game: Game) => boolean;

export interface Filters {
  query: string;
  art: ArtFilter;
  /** System indexes; empty = any. */
  systems: readonly number[];
  exts: readonly string[];
  regions: readonly Region[];
  /** Inclusive bounds, Unix seconds. */
  modifiedFrom: number | null;
  modifiedTo: number | null;
  /** Inclusive bounds, bytes. */
  sizeMin: number | null;
  sizeMax: number | null;
  /** Content chips; they work on games, not on scan entries. */
  content: ContentFilters;
  /** Location indexes (library A.2 D46); empty = any. */
  locations: readonly number[];
  /** Tag ids (tanda C); empty = any. Ignored without library facts. */
  tags: readonly string[];
  /** Variant labels; empty = any. */
  variants: readonly VariantKey[];
  /** «Ocultar variantes»: only games without any label. */
  hideVariants: boolean;
  /** Player statuses; empty = any. */
  statuses: readonly PlayStatus[];
  /** Tanda D: achievement values (the rule's); empty = any. */
  achievements: readonly RuleAchievementValue[];
  /** Tanda D: integrity values (the rule's); empty = any. */
  integrity: readonly RuleIntegrityValue[];
  /** Ids of the user's devices; empty = any. Asked of the game. */
  devices: readonly string[];
  /** «En ningún dispositivo»; never with one of `devices`. */
  onNone: boolean;
}

/** An entry's library facts (tanda C filters), absent in folder mode. */
export type FactsOf = (e: EntryView) => GameFactsView | undefined;

export const NO_CONTENT: ContentFilters = {
  updates: false,
  missing: false,
  dlc: false,
  demos: false,
};

export const EMPTY_FILTERS: Filters = {
  query: '',
  art: 'all',
  systems: [],
  exts: [],
  regions: [],
  modifiedFrom: null,
  modifiedTo: null,
  sizeMin: null,
  sizeMax: null,
  content: NO_CONTENT,
  locations: [],
  tags: [],
  variants: [],
  hideVariants: false,
  statuses: [],
  achievements: [],
  integrity: [],
  devices: [],
  onNone: false,
};

export type FacetField =
  | 'art'
  | 'systems'
  | 'exts'
  | 'regions'
  | 'locations'
  | 'tags'
  | 'variants'
  | 'statuses'
  | 'achievements'
  | 'integrity';

/** The achievement values that hold for a game (a game never resolved is
 * `unchecked`), like the rule's (tanda D T10). */
export function achievementValuesOf(
  facts: GameFactsView | undefined,
): RuleAchievementValue[] {
  const ra = facts?.ra;
  if (!ra) return ['unchecked'];
  const out: RuleAchievementValue[] =
    ra.state === 'has-achievements'
      ? ['has']
      : ra.state === 'unsupported-version'
        ? ['unsupported-version']
        : ra.state === 'not-hashed'
          ? ['unchecked']
          : ['none'];
  if (ra.pending) out.push('pending');
  if (ra.complete) out.push('complete');
  return out;
}

/** The integrity values that hold for a game (never checked or stale is
 * `unchecked`; file marks add `missing` and `changed`). */
export function integrityValuesOf(
  facts: GameFactsView | undefined,
): RuleIntegrityValue[] {
  const i = facts?.integrity;
  if (!i) return ['unchecked'];
  const out: RuleIntegrityValue[] =
    i.status && !i.stale ? [i.status] : ['unchecked'];
  if (i.missing > 0) out.push('missing');
  if (i.changed > 0) out.push('changed');
  return out;
}

/** Any of the three every view knows is missing (unsupported never counts;
 * neither do the other types, which few layouts store). */
export function isMissingAny(e: EntryView): boolean {
  return (
    e.art.cover === 'missing' ||
    e.art.screenshot === 'missing' ||
    e.art.title === 'missing'
  );
}

/** The type a «Sin …» filter asks for; `null` for the ones about no type
 * in particular. */
export function artFilterMedia(art: ArtFilter): Media | null {
  return art === 'all' || art === 'missing-any' || art === 'complete'
    ? null
    : (art.slice('missing-'.length) as Media);
}

export function matchesArt(e: EntryView, art: ArtFilter): boolean {
  switch (art) {
    case 'all':
      return true;
    case 'missing-any':
      return isMissingAny(e);
    case 'complete':
      return !isMissingAny(e);
    default:
      return e.art[artFilterMedia(art)!] === 'missing';
  }
}

/** Whether `e` passes every filter except `skip` (for facet counts). */
export function matches(
  e: EntryView,
  key: string,
  f: Filters,
  tokens: readonly string[],
  skip?: FacetField,
  factsOf?: FactsOf,
): boolean {
  if (tokens.length > 0 && !tokens.every((t) => key.includes(t))) return false;
  if (skip !== 'art' && !matchesArt(e, f.art)) return false;
  if (
    skip !== 'systems' &&
    f.systems.length > 0 &&
    !f.systems.includes(e.system)
  ) {
    return false;
  }
  if (skip !== 'exts' && f.exts.length > 0 && !f.exts.includes(e.ext))
    return false;
  if (
    skip !== 'regions' &&
    f.regions.length > 0 &&
    !e.regions.some((r) => f.regions.includes(r))
  ) {
    return false;
  }
  if (
    skip !== 'locations' &&
    (f.locations?.length ?? 0) > 0 &&
    !f.locations.includes(e.location ?? 0)
  ) {
    return false;
  }
  if (factsOf) {
    const facts = factsOf(e);
    const tags = f.tags ?? [];
    if (
      skip !== 'tags' &&
      tags.length > 0 &&
      !(facts?.tags ?? []).some((t) => tags.includes(t))
    )
      return false;
    const variants = f.variants ?? [];
    const have = facts?.variants ?? [];
    if (
      skip !== 'variants' &&
      variants.length > 0 &&
      !have.some((v) => variants.includes(v))
    )
      return false;
    if (skip !== 'variants' && f.hideVariants && have.length > 0) return false;
    const statuses = f.statuses ?? [];
    if (
      skip !== 'statuses' &&
      statuses.length > 0 &&
      !statuses.includes(facts?.play?.status ?? 'not-played')
    )
      return false;
    const ach = f.achievements ?? [];
    if (
      skip !== 'achievements' &&
      ach.length > 0 &&
      !achievementValuesOf(facts).some((v) => ach.includes(v))
    )
      return false;
    const integ = f.integrity ?? [];
    if (
      skip !== 'integrity' &&
      integ.length > 0 &&
      !integrityValuesOf(facts).some((v) => integ.includes(v))
    )
      return false;
  }
  if (f.modifiedFrom !== null && e.mtime < f.modifiedFrom) return false;
  if (f.modifiedTo !== null && e.mtime > f.modifiedTo) return false;
  if (f.sizeMin !== null && e.size < f.sizeMin) return false;
  if (f.sizeMax !== null && e.size > f.sizeMax) return false;
  return true;
}

export function applyFilters(
  entries: readonly EntryView[],
  keys: readonly string[],
  f: Filters,
  factsOf?: FactsOf,
): EntryView[] {
  const tokens = queryTokens(f.query);
  return entries.filter((e) =>
    matches(e, keys[e.id] ?? '', f, tokens, undefined, factsOf),
  );
}

/** Whether `game` has what the chip `key` names. */
export function matchesContentKey(
  game: Game,
  key: ContentKey,
  behind?: BehindLatest,
): boolean {
  switch (key) {
    case 'updates':
      return game.updates.length > 0;
    case 'missing':
      return game.missing !== null || (behind?.(game) ?? false);
    case 'dlc':
      return game.dlc.length > 0;
    case 'demos':
      return game.isDemo;
  }
}

/** Any content chip pressed. */
export function contentActive(content: ContentFilters): boolean {
  return CONTENT_KEYS.some((k) => content[k]);
}

/**
 * The games that pass every pressed content chip (AND). The panel filters
 * and the search run on the games' entries (`applyFilters`), so both
 * combine with AND too. Returns `games` itself when no chip is pressed.
 */
export function applyGameFilters(
  games: readonly Game[],
  filters: Pick<Filters, 'content'>,
  behind?: BehindLatest,
): readonly Game[] {
  const on = CONTENT_KEYS.filter((k) => filters.content[k]);
  if (on.length === 0) return games;
  return games.filter((g) => on.every((k) => matchesContentKey(g, k, behind)));
}

/** A device, as its filter asks for it. */
export interface DeviceGames {
  id: string;
  /** It was read whole once. */
  read: boolean;
  on: ReadonlySet<string>;
  maybe: ReadonlySet<string>;
}

const has = (game: Game, ids: ReadonlySet<string>): boolean =>
  (game.entry.game_id !== undefined && ids.has(game.entry.game_id)) ||
  game.revisions.some((r) => r.game_id !== undefined && ids.has(r.game_id));

/** On no device that was read, for certain. One may still be on a device
 * that never was. */
const onNone = (game: Game, devices: readonly DeviceGames[]): boolean =>
  devices.some((d) => d.read) &&
  !devices.some((d) => has(game, d.on) || has(game, d.maybe));

/**
 * The games that are on any of the chosen devices, or on none. A game is on
 * one when any of its revisions is, so it is not asked of the entry that
 * shows it. Returns `games` itself when nothing was chosen.
 */
export function applyDeviceFilter(
  games: readonly Game[],
  f: Pick<Filters, 'devices' | 'onNone'>,
  devices: readonly DeviceGames[],
): readonly Game[] {
  if (f.onNone) return games.filter((g) => onNone(g, devices));
  const ids = f.devices;
  if (ids.length === 0) return games;
  const chosen = devices.filter((d) => ids.includes(d.id));
  return games.filter((g) => chosen.some((d) => has(g, d.on)));
}

export interface DeviceFacets {
  /** Games on each device, by its id. */
  on: ReadonlyMap<string, number>;
  none: number;
  /** Games that may be on some device. */
  maybe: number;
}

export function deviceFacets(
  games: readonly Game[],
  devices: readonly DeviceGames[],
): DeviceFacets {
  const count = (is: (g: Game) => boolean) =>
    games.reduce((n, g) => n + (is(g) ? 1 : 0), 0);
  return {
    on: new Map(devices.map((d) => [d.id, count((g) => has(g, d.on))])),
    none: count((g) => onNone(g, devices)),
    maybe: count((g) => devices.some((d) => has(g, d.maybe))),
  };
}

/** How many of `games` each chip would keep on its own; orphans never. */
export function contentFacets(
  games: readonly Game[],
  behind?: BehindLatest,
): Record<ContentKey, number> {
  const out: Record<ContentKey, number> = {
    updates: 0,
    missing: 0,
    dlc: 0,
    demos: 0,
  };
  for (const g of games) {
    if (g.orphan !== null) continue;
    for (const k of CONTENT_KEYS)
      if (matchesContentKey(g, k, behind)) out[k] += 1;
  }
  return out;
}

export interface Facets {
  art: Record<ArtFilter, number>;
  systems: Map<number, number>;
  exts: Map<string, number>;
  regions: Map<Region, number>;
  /** Games per location index (library A.2 D46). */
  locations: Map<number, number>;
  /** Tanda C: games per tag id, variant label and status. */
  tags: Map<string, number>;
  variants: Map<VariantKey, number>;
  /** Games without any variant label («Ocultar variantes»). */
  plain: number;
  statuses: Map<PlayStatus, number>;
  /** Tanda D: games per achievement and integrity value. */
  achievements: Map<RuleAchievementValue, number>;
  integrity: Map<RuleIntegrityValue, number>;
}

function bump<K>(map: Map<K, number>, key: K): void {
  map.set(key, (map.get(key) ?? 0) + 1);
}

/** Per-option counts; each facet ignores its own filter only. */
export function computeFacets(
  entries: readonly EntryView[],
  keys: readonly string[],
  f: Filters,
  factsOf?: FactsOf,
): Facets {
  const tokens = queryTokens(f.query);
  const tags = new Map<string, number>();
  const variants = new Map<VariantKey, number>();
  const statuses = new Map<PlayStatus, number>();
  const achievements = new Map<RuleAchievementValue, number>();
  const integrity = new Map<RuleIntegrityValue, number>();
  let plain = 0;
  const art = Object.fromEntries(ART_FILTERS.map((a) => [a, 0])) as Record<
    ArtFilter,
    number
  >;
  const systems = new Map<number, number>();
  const exts = new Map<string, number>();
  const regions = new Map<Region, number>();
  const locations = new Map<number, number>();
  for (const e of entries) {
    const key = keys[e.id] ?? '';
    if (matches(e, key, f, tokens, 'art', factsOf)) {
      for (const a of ART_FILTERS) if (matchesArt(e, a)) art[a] += 1;
    }
    if (matches(e, key, f, tokens, 'systems', factsOf)) bump(systems, e.system);
    if (matches(e, key, f, tokens, 'exts', factsOf)) bump(exts, e.ext);
    if (matches(e, key, f, tokens, 'regions', factsOf)) {
      for (const r of e.regions) bump(regions, r);
    }
    if (matches(e, key, f, tokens, 'locations', factsOf))
      bump(locations, e.location ?? 0);
    if (factsOf) {
      const facts = factsOf(e);
      if (matches(e, key, f, tokens, 'tags', factsOf))
        for (const t of facts?.tags ?? []) bump(tags, t);
      if (matches(e, key, f, tokens, 'variants', factsOf)) {
        for (const v of facts?.variants ?? []) bump(variants, v);
        if ((facts?.variants ?? []).length === 0) plain += 1;
      }
      if (matches(e, key, f, tokens, 'statuses', factsOf))
        bump(statuses, facts?.play?.status ?? 'not-played');
      if (matches(e, key, f, tokens, 'achievements', factsOf))
        for (const v of achievementValuesOf(facts)) bump(achievements, v);
      if (matches(e, key, f, tokens, 'integrity', factsOf))
        for (const v of integrityValuesOf(facts)) bump(integrity, v);
    }
  }
  return {
    art,
    systems,
    exts,
    regions,
    locations,
    tags,
    variants,
    plain,
    statuses,
    achievements,
    integrity,
  };
}

/** Filter-panel filters set (not the search query, not the content
 * chips, which show their own pressed state). */
export function activeFilterCount(f: Filters): number {
  return [
    f.art !== 'all',
    f.systems.length > 0,
    f.exts.length > 0,
    f.regions.length > 0,
    (f.locations?.length ?? 0) > 0,
    (f.tags?.length ?? 0) > 0,
    (f.variants?.length ?? 0) > 0 || f.hideVariants === true,
    (f.statuses?.length ?? 0) > 0,
    (f.achievements?.length ?? 0) > 0,
    (f.integrity?.length ?? 0) > 0,
    f.devices.length > 0 || f.onNone,
    f.modifiedFrom !== null || f.modifiedTo !== null,
    f.sizeMin !== null || f.sizeMax !== null,
  ].filter(Boolean).length;
}

function localSeconds(date: string, time: string): number | null {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(date)) return null;
  const ms = new Date(`${date}T${time}`).getTime();
  return Number.isNaN(ms) ? null : Math.floor(ms / 1000);
}

/** `YYYY-MM-DD` (local) → first second of that day. */
export function dayStart(date: string): number | null {
  return localSeconds(date, '00:00:00');
}

/** `YYYY-MM-DD` (local) → last second of that day. */
export function dayEnd(date: string): number | null {
  return localSeconds(date, '23:59:59');
}

/** Unix seconds → `YYYY-MM-DD` in local time (`''` for null). */
export function toDateInput(secs: number | null): string {
  if (secs === null) return '';
  const d = new Date(secs * 1000);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}
