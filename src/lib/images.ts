/**
 * The images of the library as «Imágenes» shows them: filtered, grouped
 * and laid out in rows. Pure: the screen gives it the list of the backend
 * and the entries of the library.
 */
import type { LibraryImage } from '@/ipc/imageTypes';
import {
  MEDIA,
  type EntryView,
  type LibraryView,
  type Media,
} from '@/ipc/types';

/** An image with the game it belongs to. */
export interface ShownImage extends LibraryImage {
  /** Its place in the list of the library: `entry:slot`. */
  key: string;
  title: string;
  /** Index in the systems of the library. */
  system: number;
  /** Width over height; the usual one of its type when not known. */
  ratio: number;
}

/** Art changes in bursts (a fill): it is read once they settle. */
export const SETTLE_MS = 600;
/** Which locations are connected, to read the images again when that
 * changes. */
export const placesOf = (view: LibraryView) =>
  view.locations.map((l) => `${l.id}:${l.state}`).join();

export type ImageScope = 'mine' | 'all';
export type ImageGroup = 'day' | 'game' | 'type' | 'none';

export interface ImageFilters {
  scope: ImageScope;
  search: string;
  /** One type, or every one. */
  slot: Media | null;
  system: number | null;
  /** An art source id, `upload`, `before` or `unknown`. */
  source: string | null;
}

export const NO_FILTERS: Omit<ImageFilters, 'scope'> = {
  search: '',
  slot: null,
  system: null,
  source: null,
};

/** The source an image without one is listed under; `before`, when it was
 * there before Coverly. */
export const UNKNOWN = 'unknown';
export const BEFORE = 'before';
export const sourceKey = (i: LibraryImage) =>
  i.source ?? (i.before ? BEFORE : UNKNOWN);

/** The usual shape of each type, for an image whose size is not known. */
const USUAL: Partial<Record<Media, number>> = {
  cover: 0.7,
  screenshot: 4 / 3,
  title: 4 / 3,
  'cover-wide': 460 / 215,
  background: 16 / 9,
  logo: 5 / 2,
  marquee: 4,
};
/** A strip or a spine keeps a tile that can be seen and pressed. */
const MIN_RATIO = 0.3;
const MAX_RATIO = 5;

export const imageKey = (entry: number, slot: Media) => `${entry}:${slot}`;

/** Lower case and without accents, as people type. */
const plain = (s: string) =>
  s
    .normalize('NFD')
    .replace(/\p{Diacritic}/gu, '')
    .toLocaleLowerCase();

/** The images whose entry is in the library, with their game. */
export function withGames(
  images: readonly LibraryImage[],
  entries: readonly EntryView[],
  title: (e: EntryView) => string,
): ShownImage[] {
  const byId = new Map(entries.map((e) => [e.id, e]));
  const out: ShownImage[] = [];
  for (const i of images) {
    const e = byId.get(i.entry);
    if (!e) continue;
    const known =
      i.width && i.height ? i.width / i.height : (USUAL[i.slot] ?? 1);
    out.push({
      ...i,
      key: imageKey(i.entry, i.slot),
      title: title(e),
      system: e.system,
      ratio: Math.min(MAX_RATIO, Math.max(MIN_RATIO, known)),
    });
  }
  return out;
}

/** Whether `image` passes every filter but the one named `but`. */
function passes(
  image: ShownImage,
  f: ImageFilters,
  words: readonly string[],
  but?: keyof ImageFilters,
): boolean {
  return (
    (f.scope === 'all' || image.mine) &&
    (but === 'slot' || f.slot === null || image.slot === f.slot) &&
    (but === 'system' || f.system === null || image.system === f.system) &&
    (but === 'source' || f.source === null || sourceKey(image) === f.source) &&
    (words.length === 0 || words.every((w) => plain(image.title).includes(w)))
  );
}

const wordsOf = (search: string) => plain(search).split(/\s+/).filter(Boolean);

export function filterImages(
  images: readonly ShownImage[],
  f: ImageFilters,
): ShownImage[] {
  const words = wordsOf(f.search);
  return images.filter((i) => passes(i, f, words));
}

/** How many images each choice of a filter would show, with the others as
 * they are; only the choices that show some. */
export function countBy<K>(
  images: readonly ShownImage[],
  f: ImageFilters,
  by: 'slot' | 'system' | 'source',
  key: (i: ShownImage) => K,
): Map<K, number> {
  const words = wordsOf(f.search);
  const out = new Map<K, number>();
  for (const i of images)
    if (passes(i, f, words, by)) out.set(key(i), (out.get(key(i)) ?? 0) + 1);
  return out;
}

/** Local midnight of a Unix time, in milliseconds. */
export function dayOf(at: number): number {
  const d = new Date(at * 1000);
  return new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
}

export interface ImageGroupOf {
  key: string;
  /** What it is of: a day (`null`: not known), a game or a type. */
  day?: number | null;
  title?: string;
  slot?: Media;
  images: ShownImage[];
}

const order = new Map(MEDIA.map((m, i) => [m, i]));
const bySlot = (a: ShownImage, b: ShownImage) =>
  (order.get(a.slot) ?? 0) - (order.get(b.slot) ?? 0);
/** The newest first; those without a date at the end, by game. */
const byDate = (a: ShownImage, b: ShownImage) =>
  (b.added_at ?? -Infinity) - (a.added_at ?? -Infinity) || 0;

/** The images in groups, each in the order it is shown. */
export function groupImages(
  images: readonly ShownImage[],
  by: ImageGroup,
  collator: Intl.Collator,
): ImageGroupOf[] {
  const byGame = (a: ShownImage, b: ShownImage) =>
    collator.compare(a.title, b.title) || a.entry - b.entry || bySlot(a, b);
  const newest = (a: ShownImage, b: ShownImage) => byDate(a, b) || byGame(a, b);
  const sorted = [...images].sort(by === 'game' ? byGame : newest);
  if (by === 'none')
    return sorted.length > 0 ? [{ key: 'all', images: sorted }] : [];
  const groups = new Map<string, ImageGroupOf>();
  for (const i of sorted) {
    const day = i.added_at === undefined ? null : dayOf(i.added_at);
    const key =
      by === 'day' ? `d${day}` : by === 'game' ? `g${i.entry}` : i.slot;
    let g = groups.get(key);
    if (!g) {
      g = {
        key,
        images: [],
        ...(by === 'day'
          ? { day }
          : by === 'game'
            ? { title: i.title }
            : { slot: i.slot }),
      };
      groups.set(key, g);
    }
    g.images.push(i);
  }
  const out = [...groups.values()];
  return by === 'type'
    ? out.sort((a, b) => order.get(a.slot!)! - order.get(b.slot!)!)
    : out;
}

export interface Tile {
  image: ShownImage;
  width: number;
}
export type WallRow =
  | { kind: 'head'; key: string; group: ImageGroupOf; height: number }
  | { kind: 'tiles'; key: string; tiles: Tile[]; height: number };

export const GAP = 8;
export const HEAD_HEIGHT = 40;
/** A last row this full is stretched like the others. */
const NEARLY_FULL = 0.8;
/** How much taller than asked a stretched row may be. */
const MAX_STRETCH = 1.5;

/** Rows of about `size` px that fill `width`, each image with its shape;
 * the last of a group is not stretched unless it nearly fills it. */
export function wallRows(
  groups: readonly ImageGroupOf[],
  width: number,
  size: number,
  heads: boolean,
): WallRow[] {
  const out: WallRow[] = [];
  if (width <= 0) return out;
  for (const group of groups) {
    if (heads)
      out.push({
        kind: 'head',
        key: `h:${group.key}`,
        group,
        height: HEAD_HEIGHT,
      });
    let row: ShownImage[] = [];
    let ratios = 0;
    const close = (last: boolean) => {
      if (row.length === 0) return;
      const room = width - GAP * (row.length - 1);
      const full = room / ratios;
      const fills = !last || (ratios * size) / room >= NEARLY_FULL;
      const height = Math.round(
        Math.min(fills ? full : size, full, size * MAX_STRETCH),
      );
      out.push({
        kind: 'tiles',
        key: `r:${group.key}:${row[0]!.key}`,
        tiles: row.map((image) => ({
          image,
          width: Math.floor(image.ratio * height),
        })),
        height,
      });
      row = [];
      ratios = 0;
    };
    for (const image of group.images) {
      row.push(image);
      ratios += image.ratio;
      if (ratios * size + GAP * (row.length - 1) >= width) close(false);
    }
    close(true);
  }
  return out;
}

export interface GameRow {
  entry: number;
  title: string;
  system: number;
  /** The images that pass the filters. */
  images: Map<Media, ShownImage>;
}

/** A row per game with images that pass, by title. */
export function gameRows(
  images: readonly ShownImage[],
  collator: Intl.Collator,
): GameRow[] {
  const rows = new Map<number, GameRow>();
  for (const i of images) {
    let r = rows.get(i.entry);
    if (!r) {
      r = {
        entry: i.entry,
        title: i.title,
        system: i.system,
        images: new Map(),
      };
      rows.set(i.entry, r);
    }
    r.images.set(i.slot, i);
  }
  return [...rows.values()].sort(
    (a, b) => collator.compare(a.title, b.title) || a.entry - b.entry,
  );
}

/** The columns of «Por juego»: the types on in Ajustes that the layout
 * stores, and any other that has an image; one type when it is filtered. */
export function gameColumns(
  images: readonly ShownImage[],
  active: readonly Media[],
  slot: Media | null,
): Media[] {
  if (slot) return [slot];
  const used = new Set(images.map((i) => i.slot));
  return MEDIA.filter((m) => active.includes(m) || used.has(m));
}
