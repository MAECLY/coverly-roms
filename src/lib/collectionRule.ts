/**
 * Smart collection rules in the webview (tanda 3.3 spec §6.3, K4): the
 * same checks and the same evaluation as Rust's `collections::rule`, bound
 * to it by the shared fixture
 * `crates/coverly-core/tests/fixtures/collections/rule-cases.json`.
 */
import type {
  CollectionRule,
  GameFactsView,
  RuleClause,
  RuleField,
  RuleSubject,
} from '@/ipc/collectionTypes';
import {
  MAX_WITHIN_DAYS,
  RULE_ACHIEVEMENT_VALUES,
  RULE_ART_VALUES,
  RULE_FIELDS,
  RULE_INTEGRITY_VALUES,
} from '@/ipc/collectionTypes';
import { PLAY_STATUSES, VARIANTS } from '@/ipc/playerTypes';
import type { EntryView, LibraryView } from '@/ipc/types';

import type { Filters } from './filters';

export const MAX_CLAUSES = 12;
export const MAX_VALUES = 64;
export const MAX_VALUE_CHARS = 128;
export const YEAR_MIN = 1970;
export const YEAR_MAX = 2100;

export type RuleEval = 'match' | 'no' | 'unknown';

const LIST_FIELDS: readonly RuleField[] = [
  'system',
  'genre',
  'region',
  'language',
  'location',
  'art',
  'ext',
  'tag',
  'variant',
  'status',
  'achievements',
  'integrity',
];

export function isListField(f: RuleField): boolean {
  return LIST_FIELDS.includes(f);
}

/** Rust's `name_norm`: trimmed, NFC, lower case. */
export function nameNorm(s: string): string {
  return s.trim().normalize('NFC').toLowerCase();
}

function isObject(v: unknown): v is Record<string, unknown> {
  return typeof v === 'object' && v !== null && !Array.isArray(v);
}

// eslint-disable-next-line no-control-regex
const CONTROL = /[\u0000-\u001f\u007f-\u009f]/;

function yearOk(v: unknown): boolean {
  return (
    v === undefined ||
    v === null ||
    (Number.isInteger(v) &&
      (v as number) >= YEAR_MIN &&
      (v as number) <= YEAR_MAX)
  );
}

/** Why `value` is not a rule Rust accepts, or `null` when it is. */
export function ruleProblem(value: unknown): string | null {
  if (!isObject(value)) return 'a rule is an object';
  if (Object.keys(value).some((k) => k !== 'v' && k !== 'all'))
    return 'unexpected key';
  if (value.v !== 1) return 'unknown rule version';
  if (!Array.isArray(value.all)) return '`all` must be a list';
  if (value.all.length > MAX_CLAUSES) return 'too many conditions';
  const seen = new Set<string>();
  for (const c of value.all as unknown[]) {
    if (!isObject(c)) return 'a clause is an object';
    const field = c.field;
    if (
      typeof field !== 'string' ||
      !(RULE_FIELDS as readonly string[]).includes(field)
    )
      return 'unknown field';
    if (seen.has(field)) return `${field} twice`;
    seen.add(field);
    if (c.not !== undefined && c.not !== null && typeof c.not !== 'boolean')
      return '`not` must be true or false';
    const allowed = isListField(field as RuleField)
      ? ['field', 'not', 'in']
      : field === 'year'
        ? ['field', 'not', 'from', 'to']
        : field === 'players' || field === 'rating'
          ? ['field', 'not', 'atLeast']
          : field === 'played'
            ? ['field', 'not', 'withinDays']
            : ['field', 'not', 'is'];
    if (Object.keys(c).some((k) => !allowed.includes(k)))
      return `${field}: unexpected key`;
    if (field === 'year') {
      if (!yearOk(c.from) || !yearOk(c.to)) return 'year: out of range';
      const from = c.from as number | null | undefined;
      const to = c.to as number | null | undefined;
      if (from == null && to == null) return 'year: needs from or to';
      if (from != null && to != null && from > to) return 'year: from after to';
    } else if (field === 'players') {
      const n = c.atLeast;
      if (!Number.isInteger(n) || (n as number) < 1 || (n as number) > 64)
        return 'players: out of 1–64';
    } else if (field === 'rating') {
      const n = c.atLeast;
      if (!Number.isInteger(n) || (n as number) < 1 || (n as number) > 5)
        return 'rating: out of 1–5';
    } else if (field === 'played') {
      const n = c.withinDays;
      if (
        !Number.isInteger(n) ||
        (n as number) < 1 ||
        (n as number) > MAX_WITHIN_DAYS
      )
        return 'played: out of 1–3650 days';
    } else if (field === 'favorite') {
      if (c.not === true) return 'favorite: use is: false';
      if (typeof c.is !== 'boolean') return 'favorite: needs is';
    } else {
      const list = c.in;
      if (!Array.isArray(list)) return `${field}: needs in`;
      if (list.length === 0) return `${field}: in is empty`;
      if (list.length > MAX_VALUES) return `${field}: too many values`;
      for (const s of list as unknown[]) {
        if (typeof s !== 'string') return `${field}: values must be text`;
        if (
          s.trim() === '' ||
          [...s].length > MAX_VALUE_CHARS ||
          CONTROL.test(s)
        )
          return `${field}: bad value`;
        if (
          field === 'art' &&
          !(RULE_ART_VALUES as readonly string[]).includes(s)
        )
          return 'art: unknown value';
        if (field === 'ext' && s.includes('.')) return 'ext: no dot';
        if (field === 'variant' && !(VARIANTS as readonly string[]).includes(s))
          return 'variant: unknown value';
        if (
          field === 'status' &&
          !(PLAY_STATUSES as readonly string[]).includes(s)
        )
          return 'status: unknown value';
        if (
          field === 'achievements' &&
          !(RULE_ACHIEVEMENT_VALUES as readonly string[]).includes(s)
        )
          return 'achievements: unknown value';
        if (
          field === 'integrity' &&
          !(RULE_INTEGRITY_VALUES as readonly string[]).includes(s)
        )
          return 'integrity: unknown value';
      }
    }
  }
  return null;
}

function missingAny(a: NonNullable<RuleSubject['art']>): boolean {
  return a.cover_missing || a.screenshot_missing || a.title_missing;
}

function artHas(a: NonNullable<RuleSubject['art']>, v: string): boolean {
  switch (v) {
    case 'missing-any':
      return missingAny(a);
    case 'missing-cover':
      return a.cover_missing;
    case 'missing-screenshot':
      return a.screenshot_missing;
    case 'missing-title':
      return a.title_missing;
    case 'complete':
      return !missingAny(a);
    default:
      return false;
  }
}

/** `true`/`false`, or `null` when the art is unknown. */
function clauseEval(c: RuleClause, s: RuleSubject): boolean | null {
  if (c.field === 'favorite') return s.favorite === c.is;
  let positive: boolean;
  if (c.field === 'year') {
    positive =
      s.year != null &&
      (c.from == null || s.year >= c.from) &&
      (c.to == null || s.year <= c.to);
  } else if (c.field === 'players' || c.field === 'rating') {
    const have = c.field === 'players' ? s.players_max : s.rating;
    positive = have != null && have >= c.atLeast;
  } else if (c.field === 'played') {
    positive =
      s.last_played != null &&
      s.last_played >= (s.now ?? 0) - c.withinDays * 86_400;
  } else if (c.field === 'art') {
    if (s.art == null) return null;
    const art = s.art;
    positive = c.in.some((v) => artHas(art, v));
  } else {
    const fold = c.field === 'genre' || c.field === 'language';
    const raw: readonly string[] =
      c.field === 'system'
        ? [s.system_id]
        : c.field === 'location'
          ? [s.location_id]
          : c.field === 'ext'
            ? [s.ext.toLowerCase()]
            : c.field === 'region'
              ? (s.regions as readonly string[])
              : c.field === 'genre'
                ? s.genres.map(nameNorm)
                : c.field === 'tag'
                  ? (s.tags ?? [])
                  : c.field === 'variant'
                    ? (s.variants ?? [])
                    : c.field === 'status'
                      ? [s.status ?? 'not-played']
                      : c.field === 'achievements'
                        ? (s.achievements ?? []).length > 0
                          ? (s.achievements ?? [])
                          : ['unchecked']
                        : c.field === 'integrity'
                          ? (s.integrity ?? []).length > 0
                            ? (s.integrity ?? [])
                            : ['unchecked']
                          : s.languages.map(nameNorm);
    const have = raw.filter((v) => v !== '');
    const wanted: readonly string[] = 'in' in c ? c.in : [];
    positive =
      have.length > 0 &&
      wanted.some((want) => have.includes(fold ? nameNorm(want) : want));
  }
  return positive !== (c.not ?? false);
}

/** The rule on one game (§6.3): every clause must hold; unknown art
 * makes an otherwise passing game `unknown`. */
export function ruleMatches(rule: CollectionRule, s: RuleSubject): RuleEval {
  let unknown = false;
  for (const c of rule.all) {
    const r = clauseEval(c, s);
    if (r === false) return 'no';
    if (r === null) unknown = true;
  }
  return unknown ? 'unknown' : 'match';
}

/** Whether any clause reads library facts (genre, language, year,
 * players; tags, variants, player state). */
export function ruleUsesFacts(rule: CollectionRule): boolean {
  return rule.all.some((c) =>
    [
      'genre',
      'language',
      'year',
      'players',
      'tag',
      'variant',
      'status',
      'rating',
      'played',
      'achievements',
      'integrity',
    ].includes(c.field),
  );
}

/** The system id rules use: the catalog id, else the folder. */
export function systemIdOf(view: LibraryView, system: number): string {
  const s = view.systems[system];
  return s?.system_id ?? s?.folder ?? '';
}

/** The extension rules compare: lower case, no dot. */
function extOf(e: EntryView): string {
  return e.ext.replace(/^\./, '').toLowerCase();
}

/** What a rule reads of entry `e` (art `null` when its location is not
 * online: nothing to read there). */
export function subjectOf(
  e: EntryView,
  facts: GameFactsView | undefined,
  view: LibraryView,
  favorites: ReadonlySet<string>,
  now: number = Math.floor(Date.now() / 1000),
): RuleSubject {
  const loc = view.locations[e.location ?? 0];
  const online = !loc || loc.state === 'online';
  return {
    system_id: systemIdOf(view, e.system),
    regions: e.regions,
    languages: facts?.languages ?? [],
    genres: facts?.genres ?? [],
    ...(facts?.year !== undefined ? { year: facts.year } : {}),
    location_id: loc?.id ?? '',
    ...(facts?.players !== undefined ? { players_max: facts.players } : {}),
    art: online
      ? {
          cover_missing: e.art.cover === 'missing',
          screenshot_missing: e.art.screenshot === 'missing',
          title_missing: e.art.title === 'missing',
        }
      : null,
    ext: extOf(e),
    favorite: e.game_id !== undefined && favorites.has(e.game_id),
    tags: facts?.tags ?? [],
    variants: facts?.variants ?? [],
    ...(facts?.play ? { status: facts.play.status } : {}),
    ...(facts?.play?.rating !== undefined ? { rating: facts.play.rating } : {}),
    ...(facts?.play?.last_played !== undefined
      ? { last_played: facts.play.last_played }
      : {}),
    now,
    achievements: facts?.ra ? raValues(facts.ra) : [],
    integrity: facts?.integrity ? integrityValues(facts.integrity) : [],
  };
}

/** Rust's `RaFacts::values`: the achievement values that hold. */
export function raValues(ra: NonNullable<GameFactsView['ra']>): string[] {
  const out =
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

/** Rust's `IntegrityFacts::values`: the integrity values that hold. */
export function integrityValues(
  i: NonNullable<GameFactsView['integrity']>,
): string[] {
  const out = i.status && !i.stale ? [i.status] : ['unchecked'];
  if (i.missing > 0) out.push('missing');
  if (i.changed > 0) out.push('changed');
  return out;
}

export type DroppedPart = 'query' | 'dates' | 'size' | 'content';

/**
 * «Guardar este filtro como colección»: the filter panel's choices as a
 * rule (indexes become ids). What a rule cannot hold is listed.
 */
export function filtersToRule(
  f: Filters,
  view: LibraryView,
): { rule: CollectionRule; dropped: DroppedPart[] } {
  const all: RuleClause[] = [];
  const systems = [
    ...new Set(f.systems.map((i) => systemIdOf(view, i)).filter(Boolean)),
  ];
  if (systems.length > 0)
    all.push({ field: 'system', in: systems.slice(0, MAX_VALUES) });
  if (f.regions.length > 0)
    all.push({ field: 'region', in: [...f.regions].slice(0, MAX_VALUES) });
  const locations = [
    ...new Set(
      (f.locations ?? [])
        .map((i) => view.locations[i]?.id)
        .filter((id): id is string => Boolean(id)),
    ),
  ];
  if (locations.length > 0) all.push({ field: 'location', in: locations });
  if (f.art !== 'all') all.push({ field: 'art', in: [f.art] });
  const exts = [
    ...new Set(
      f.exts.map((x) => x.replace(/^\./, '').toLowerCase()).filter(Boolean),
    ),
  ];
  if (exts.length > 0)
    all.push({ field: 'ext', in: exts.slice(0, MAX_VALUES) });
  if ((f.tags ?? []).length > 0)
    all.push({ field: 'tag', in: [...f.tags].slice(0, MAX_VALUES) });
  if ((f.variants ?? []).length > 0)
    all.push({ field: 'variant', in: [...f.variants] });
  else if (f.hideVariants)
    all.push({ field: 'variant', in: [...VARIANTS], not: true });
  if ((f.statuses ?? []).length > 0)
    all.push({ field: 'status', in: [...f.statuses] });
  const dropped: DroppedPart[] = [];
  if (f.query.trim() !== '') dropped.push('query');
  if (f.modifiedFrom !== null || f.modifiedTo !== null) dropped.push('dates');
  if (f.sizeMin !== null || f.sizeMax !== null) dropped.push('size');
  if (Object.values(f.content).some(Boolean)) dropped.push('content');
  return { rule: { v: 1, all }, dropped };
}
