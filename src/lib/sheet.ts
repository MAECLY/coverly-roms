/**
 * The game sheet's rules on the webview side (tanda B §6.1, §6.4): which
 * kind of value each field takes, the checks Rust makes again (bounds,
 * qualifiers, id shapes), how a value is shown and how a typed one is
 * read. Rust stays the authority: these only spare a round trip.
 */
import type {
  CandidateView,
  KeptArtView,
  FieldId,
  FieldValueView,
  GameIdKind,
  SheetFieldView,
  SheetSource,
} from '@/ipc/types';

/** Every field, in the order the sheet lists them (Rust `FieldId::ALL`). */
export const FIELD_IDS: readonly FieldId[] = [
  'title',
  'sort-title',
  'description',
  'developer',
  'publisher',
  'release-date',
  'genres',
  'players',
  'rating',
  'age-rating',
  'series',
  'region',
  'language',
];

/** Every id kind, in the order the sheet lists them. */
export const GAME_ID_KINDS: readonly GameIdKind[] = [
  'screenscraper',
  'steamgriddb',
  'igdb',
  'wikidata',
  'steam',
  'retroachievements',
  'store',
];

/** The kinds with a public game page (never `store`). */
export const LINKED_KINDS: ReadonlySet<GameIdKind> = new Set([
  'screenscraper',
  'steamgriddb',
  'igdb',
  'wikidata',
  'steam',
  'retroachievements',
]);

export type FieldKind = FieldValueView['kind'];

/** The kind of value each field takes. */
export const FIELD_KIND: Record<FieldId, FieldKind> = {
  title: 'text',
  'sort-title': 'text',
  description: 'text',
  developer: 'list',
  publisher: 'list',
  'release-date': 'date',
  genres: 'list',
  players: 'players',
  rating: 'score',
  'age-rating': 'text',
  series: 'series',
  region: 'list',
  language: 'list',
};

/** Age-rating organisations a qualifier may name (Rust `AGE_RATING_ORGS`). */
export const AGE_RATING_ORGS = [
  'esrb',
  'pegi',
  'cero',
  'usk',
  'acb',
  'grac',
  'classind',
  'bbfc',
  'elspa',
] as const;

/** Where a value came from, as a person reads it (proper names). */
export const SOURCE_NAMES: Record<SheetSource, string> = {
  gametdb: 'GameTDB',
  libretro: 'libretro',
  nointro: 'No-Intro',
  titledb: 'titledb',
  screenscraper: 'ScreenScraper',
  wikidata: 'Wikidata',
  x360db: 'x360db',
  igdb: 'IGDB',
  scan: '',
  user: '',
};

/** The provider names of the id kinds. */
export const ID_KIND_NAMES: Record<GameIdKind, string> = {
  screenscraper: 'ScreenScraper',
  steamgriddb: 'SteamGridDB',
  igdb: 'IGDB',
  wikidata: 'Wikidata',
  steam: 'Steam',
  retroachievements: 'RetroAchievements',
  store: 'Microsoft Store',
};

const LIST_BOUNDS: Partial<Record<FieldId, [number, number]>> = {
  developer: [8, 128],
  publisher: [8, 128],
  genres: [12, 64],
  region: [16, 64],
  language: [32, 3],
};

const lowerCode = (q: string, min: number, max: number) =>
  q.length >= min && q.length <= max && /^[a-z]+$/.test(q);

/** Whether `q` fits `field`'s qualifier (Rust `check_qualifier`). */
export function qualifierFits(field: FieldId, q: string): boolean {
  if (field === 'description') return lowerCode(q, 2, 2);
  if (field === 'release-date') return q === '' || lowerCode(q, 2, 3);
  if (field === 'age-rating')
    return (AGE_RATING_ORGS as readonly string[]).includes(q);
  return q === '';
}

/** A partial date `YYYY[-MM[-DD]]` with a real calendar day, 1970–2100. */
export function dateFits(raw: string): boolean {
  const m = /^(\d{4})(?:-(\d{2})(?:-(\d{2}))?)?$/.exec(raw);
  if (!m) return false;
  const year = Number(m[1]);
  if (year < 1970 || year > 2100) return false;
  if (m[2] === undefined) return true;
  const month = Number(m[2]);
  if (month < 1 || month > 12) return false;
  if (m[3] === undefined) return true;
  const day = Number(m[3]);
  const days = new Date(Date.UTC(year, month, 0)).getUTCDate();
  return day >= 1 && day <= days;
}

const clean = (s: string) =>
  s
    // Control characters out, as Rust's `clean_text`.
    // eslint-disable-next-line no-control-regex
    .replace(/[\u0000-\u001f\u007f]/g, ' ')
    .trim();

/** `v` checked against `field` and cleaned, or `null` when Rust would
 * refuse it (`bad-field`). */
export function validValue(
  field: FieldId,
  q: string,
  v: FieldValueView,
): FieldValueView | null {
  if (!qualifierFits(field, q) || FIELD_KIND[field] !== v.kind) return null;
  switch (v.kind) {
    case 'text': {
      const max =
        field === 'description' ? 8000 : field === 'age-rating' ? 16 : 256;
      const text = clean(v.text);
      return text && [...text].length <= max ? { kind: 'text', text } : null;
    }
    case 'list': {
      const [maxItems, maxChars] = LIST_BOUNDS[field] ?? [8, 128];
      const out: string[] = [];
      for (const raw of v.items) {
        let t = clean(raw);
        if (!t) continue;
        if ([...t].length > maxChars) return null;
        if (field === 'language') {
          t = t.toLowerCase();
          if (!lowerCode(t, 2, 3)) return null;
        }
        if (!out.some((o) => o.toLowerCase() === t.toLowerCase())) out.push(t);
      }
      return out.length && out.length <= maxItems
        ? { kind: 'list', items: out }
        : null;
    }
    case 'date':
      return dateFits(v.date) ? v : null;
    case 'players':
      return Number.isInteger(v.min) &&
        Number.isInteger(v.max) &&
        v.min >= 1 &&
        v.min <= v.max &&
        v.max <= 64
        ? v
        : null;
    case 'score':
      return Number.isInteger(v.score) && v.score >= 0 && v.score <= 100
        ? v
        : null;
    case 'series': {
      const name = clean(v.name);
      const number = v.number === undefined ? '' : clean(v.number);
      if (!name || [...name].length > 128) return null;
      if ([...number].length > 16) return null;
      return number
        ? { kind: 'series', name, number }
        : { kind: 'series', name };
    }
  }
}

/** `raw` normalised when it has `kind`'s shape (Rust
 * `GameIdKind::validate`), else `null`. */
export function validExtId(kind: GameIdKind, raw: string): string | null {
  const t = raw.trim();
  const digits = (s: string) => /^\d{1,12}$/.test(s);
  if (kind === 'wikidata') {
    const rest = t.replace(/^[Qq]/, '');
    return t !== rest && digits(rest) ? `Q${rest}` : null;
  }
  if (kind === 'store')
    return /^[A-Za-z0-9]{12}$/.test(t) ? t.toUpperCase() : null;
  return digits(t) ? t : null;
}

/** A value as one line of text (lists joined by commas). */
export function valueText(v: FieldValueView): string {
  switch (v.kind) {
    case 'text':
      return v.text;
    case 'list':
      return v.items.join(', ');
    case 'date':
      return v.date;
    case 'players':
      return v.min === v.max ? String(v.min) : `${v.min}–${v.max}`;
    case 'score':
      return String(v.score);
    case 'series':
      return v.number ? `${v.name} ${v.number}` : v.name;
  }
}

/** The fields with a value, or left empty by the person. */
export function shownFields(fields: SheetFieldView[]): SheetFieldView[] {
  return fields.filter((f) => f.value !== null || f.edited);
}

/** The panel's short sheet: known fields, one description (the UI
 * language's, else English, else the first) and one release date (the
 * first, Rust's best); the full sheet lists the others. */
export function panelFields(
  fields: SheetFieldView[],
  uiLang: string,
): SheetFieldView[] {
  const known = shownFields(fields);
  const descriptions = known.filter((f) => f.field === 'description');
  const description =
    descriptions.find((f) => f.qualifier === uiLang) ??
    descriptions.find((f) => f.qualifier === 'en') ??
    descriptions[0];
  const date = known.find((f) => f.field === 'release-date');
  return known.filter(
    (f) =>
      (f.field !== 'description' || f === description) &&
      (f.field !== 'release-date' || f === date),
  );
}

/** The person's own value is the one shown. */
export const isEdited = (f: SheetFieldView) => f.edited && f.origin === 'user';

/** The best source value behind an edited field (what «Volver a …»
 * restores), when one exists. */
export function sourceBehind(
  f: SheetFieldView,
): { source: SheetSource; value: FieldValueView } | null {
  return f.alternatives.find((a) => a.source !== 'user') ?? null;
}

/** The candidate the library kept for the slot: the same SteamGridDB
 * asset when both name one; else the same source with the same author and
 * size (a kept choice from another source names no candidate). */
export function isChosen(
  c: CandidateView,
  chosen: Pick<KeptArtView, 'source' | 'author' | 'size' | 'asset_id'> | null,
): boolean {
  if (!chosen || c.source !== chosen.source) return false;
  if (chosen.asset_id !== undefined && c.asset_id !== undefined)
    return chosen.asset_id === c.asset_id;
  if (!chosen.author && !chosen.size) return false;
  if (chosen.author && c.author !== chosen.author) return false;
  if (chosen.size)
    return c.size?.[0] === chosen.size[0] && c.size[1] === chosen.size[1];
  return true;
}
