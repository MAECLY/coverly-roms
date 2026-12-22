/**
 * The Details view's column catalogue (spec §B.4.2): what each column is
 * called, how wide it starts, how narrow it may get and what it sorts by,
 * plus the pure edits the column picker and the resize handles make.
 */
import type { ReactNode } from 'react';

import type { TFunction } from '@/i18n/useT';
import type { EntryView } from '@/ipc/types';

import type { Game } from './games';
import type { SortKey } from './sort';
import { displayVersion } from './versions';
import {
  DETAILS_COLUMN_IDS,
  type Density,
  type DetailsColumn,
  type DetailsColumnId,
  type ViewPrefs,
} from './viewPrefs';

export interface ColumnDef<Ctx = unknown> {
  id: DetailsColumnId;
  /** i18n key of the header. */
  labelKey: string;
  /** Clicking the header sorts by this; absent for columns that do not sort. */
  sortKey?: SortKey;
  defaultWidth: number;
  minWidth: number;
  render(e: EntryView, ctx: Ctx): ReactNode;
}

type Def = Omit<ColumnDef, 'render'>;

function def(
  id: DetailsColumnId,
  defaultWidth: number,
  minWidth: number,
  sortKey?: SortKey,
): Def {
  const d: Def = {
    id,
    labelKey: `layouts.column.${id}`,
    defaultWidth,
    minWidth,
  };
  if (sortKey) d.sortKey = sortKey;
  return d;
}

export const COLUMN_DEFS: Readonly<Record<DetailsColumnId, Def>> =
  Object.freeze({
    thumb: def('thumb', 40, 32),
    name: def('name', 200, 120, 'name'),
    version: def('version', 176, 72, 'version'),
    content: def('content', 200, 88, 'content'),
    system: def('system', 160, 96, 'system'),
    folder: def('folder', 160, 80),
    regions: def('regions', 96, 56),
    ext: def('ext', 72, 48),
    size: def('size', 90, 64, 'size'),
    mtime: def('mtime', 128, 88, 'mtime'),
    cover: def('cover', 88, 48),
    title: def('title', 88, 48),
    screenshot: def('screenshot', 88, 48),
    achievements: def('achievements', 152, 72),
    integrity: def('integrity', 128, 72),
  });

/** Rows per density; compact still meets the 24px target size (WCAG 2.5.8). */
export const ROW_HEIGHT: Readonly<Record<Density, number>> = Object.freeze({
  comfortable: 34,
  compact: 24,
});

/** Comfortable rows (today's height); kept for existing imports. */
export const ROW_H = ROW_HEIGHT.comfortable;

/** Double-click on a header edge fits the column within these bounds. */
export const FIT_MIN = 60;
export const FIT_MAX = 600;
/** Dragging never makes a column wider than this. */
export const MAX_COLUMN_WIDTH = 600;
/** The cell's horizontal padding (0.5rem each side) plus a pixel of slack. */
const CELL_PADDING = 17;

/** The Versión cell: the text, and the warning drawn after it. */
export interface VersionCell {
  text: string;
  /** «↑ falta v1.3.0»: a newer update is not in the game's folder. */
  warning?: string;
}

/**
 * Versión (§8.4): «v1.2» (the installed version, Rust D5), «v1.0.2» with
 * «↑ falta v1.3.0» when a newer update is elsewhere, «Rev 1» for a retro
 * game with revisions, the file's own version, or «—».
 */
export function versionCell(
  e: EntryView,
  game: Game | null,
  t: TFunction,
): VersionCell {
  const installed = game?.installed ?? e.installed;
  const missing = game?.missing ?? e.newer_elsewhere;
  if (installed !== undefined && installed !== null) {
    const cell: VersionCell = { text: displayVersion(installed) };
    if (missing)
      cell.warning = t('content.summary.missing', {
        v: missing.version.replace(/^[vV]/, ''),
      });
    return cell;
  }
  if (game && game.revisions.length > 1 && e.revision !== undefined)
    return { text: e.revision };
  if (e.version !== undefined) return { text: displayVersion(e.version) };
  return { text: e.revision ?? '—' };
}

/**
 * Contenido (§8.4): «2 act., 1 DLC, demo aparte», «2 revisiones», a
 * demo's «Demo de …», or «—». Revisions and demos only show with games.
 */
export function contentCell(
  game: Game | null,
  t: TFunction,
  locale: string,
  e: EntryView | undefined = game?.entry,
): string {
  const n = new Intl.NumberFormat(locale);
  const children = game?.children ?? e?.children ?? [];
  const updates = children.filter((c) => c.role === 'update').length;
  const dlc = children.length - updates;
  const parts: string[] = [];
  if (updates === 1) parts.push(t('content.cell.updatesOne'));
  else if (updates > 1)
    parts.push(t('content.cell.updates', { n: n.format(updates) }));
  if (dlc > 0) parts.push(`${n.format(dlc)} DLC`);
  if (game && game.revisions.length > 1)
    parts.push(
      t('content.cell.revisions', { n: n.format(game.revisions.length) }),
    );
  if (game && game.demos.length > 0) parts.push(t('content.cell.demoApart'));
  if (parts.length === 0 && game?.isDemo && game.entry.demo?.of_name)
    return t('content.demoOf', { name: game.entry.demo.of_name });
  return parts.length > 0 ? parts.join(', ') : '—';
}

const catalogueIndex = (id: DetailsColumnId) => DETAILS_COLUMN_IDS.indexOf(id);

/** Shows or hides `id`. A shown column goes back to its catalogue place,
 *  after the last visible column that comes before it. The name stays. */
export function toggleColumn(
  cols: readonly DetailsColumn[],
  id: DetailsColumnId,
): DetailsColumn[] {
  if (id === 'name') return [...cols];
  if (cols.some((c) => c.id === id)) return cols.filter((c) => c.id !== id);
  const at = catalogueIndex(id);
  let insert = 0;
  cols.forEach((c, i) => {
    if (catalogueIndex(c.id) < at) insert = i + 1;
  });
  return [...cols.slice(0, insert), { id }, ...cols.slice(insert)];
}

/**
 * D19 (b): the first time a library with updates, DLC, revisions or demos
 * opens, Versión and Contenido join the saved columns right after the
 * name (or at the end when another column already holds that place), and
 * `contentColumns` records it so they are never added again. Prefs that
 * need nothing come back as the same object.
 */
export function ensureContentColumns(
  prefs: ViewPrefs,
  hasContent: boolean,
): ViewPrefs {
  if (!hasContent || prefs.contentColumns) return prefs;
  const shown = new Set(prefs.columns.map((c) => c.id));
  const add: DetailsColumn[] = (['version', 'content'] as const)
    .filter((id) => !shown.has(id))
    .map((id) => ({ id }));
  const at = prefs.columns.findIndex((c) => c.id === 'name');
  const columns =
    at < 0 || shown.has('version') || shown.has('content')
      ? [...prefs.columns, ...add]
      : [
          ...prefs.columns.slice(0, at + 1),
          ...add,
          ...prefs.columns.slice(at + 1),
        ];
  return { ...prefs, columns, contentColumns: true };
}

/** Moves `id` one place left (-1) or right (1); stays put at the ends. */
export function moveColumn(
  cols: readonly DetailsColumn[],
  id: DetailsColumnId,
  dir: -1 | 1,
): DetailsColumn[] {
  const from = cols.findIndex((c) => c.id === id);
  const to = from + dir;
  const next = [...cols];
  if (from < 0 || to < 0 || to >= cols.length) return next;
  [next[from], next[to]] = [next[to]!, next[from]!];
  return next;
}

/** Sets the width of `id`, rounded and clamped to its minimum. */
export function resizeColumn(
  cols: readonly DetailsColumn[],
  id: DetailsColumnId,
  width: number,
): DetailsColumn[] {
  const { minWidth } = COLUMN_DEFS[id];
  const px = Math.min(MAX_COLUMN_WIDTH, Math.max(minWidth, Math.round(width)));
  return cols.map((c) => (c.id === id ? { id, width: px } : c));
}

/** The width that fits `textWidth` px of content, within 60–600. */
export function fitWidth(textWidth: number): number {
  return Math.min(
    FIT_MAX,
    Math.max(FIT_MIN, Math.ceil(textWidth + CELL_PADDING)),
  );
}

/** The current width of a column. */
export function widthOf(col: DetailsColumn): number {
  return col.width ?? COLUMN_DEFS[col.id].defaultWidth;
}

/** The thumb column's width when the user never dragged it: a wide cover
 * needs room (art slots D15). */
export function thumbWidth(thumb: 'cover' | 'wide', density: Density): number {
  if (thumb === 'cover') return COLUMN_DEFS.thumb.defaultWidth;
  return density === 'compact' ? 52 : 72;
}

/** Columns as drawn: the thumb follows the thumbnail shape unless resized. */
export function withThumbWidth(
  cols: readonly DetailsColumn[],
  thumb: 'cover' | 'wide',
  density: Density,
): DetailsColumn[] {
  return cols.map((c) =>
    c.id === 'thumb' && c.width === undefined && thumb === 'wide'
      ? { ...c, width: thumbWidth(thumb, density) }
      : c,
  );
}

/** CSS `grid-template-columns`: fixed widths, the name takes what is left. */
export function gridTemplate(cols: readonly DetailsColumn[]): string {
  return cols
    .map((c) =>
      c.id === 'name' ? `minmax(${widthOf(c)}px,1fr)` : `${widthOf(c)}px`,
    )
    .join(' ');
}

/**
 * The narrowest a row may be: the sum of the column widths. Rows use it as
 * their `min-width` so every row resolves the flexible name track the same
 * way (with `max-content`, a long name widened only its own row).
 */
export function gridMinWidth(cols: readonly DetailsColumn[]): number {
  return cols.reduce((sum, c) => sum + widthOf(c), 0);
}
