/**
 * Collections and the Vitrina on the wire (tanda 3.3 spec §7.1). Rust
 * keeps collections by stable game id; the webview counts members and
 * evaluates smart rules over its own entries, so no view carries counts.
 */

import type { PlayFactsView, VariantKey } from './playerTypes';
import type { Region } from './types';

export type CollectionKind = 'manual' | 'smart' | 'system';
export type SystemCollectionKey = 'favorites' | 'hidden';
export type CollectionSortField =
  'name' | 'system' | 'year' | 'added' | 'manual' | 'last-played';
export type SortDirection = 'asc' | 'desc';

export interface CollectionSort {
  field: CollectionSortField;
  dir: SortDirection;
}

export const COLLECTION_ICONS = [
  'folder',
  'star',
  'heart',
  'gamepad-2',
  'trophy',
  'clock',
  'bookmark',
  'flag',
] as const;
export type CollectionIcon = (typeof COLLECTION_ICONS)[number];

export const COLLECTION_COLORS = [
  'chart-1',
  'chart-2',
  'chart-3',
  'chart-4',
  'chart-5',
] as const;
export type CollectionColor = (typeof COLLECTION_COLORS)[number];

/** The art values a rule takes (the art filter's, except `all`). */
export const RULE_ART_VALUES = [
  'missing-any',
  'missing-cover',
  'missing-cover-wide',
  'missing-cover-square',
  'missing-background',
  'missing-logo',
  'missing-icon',
  'missing-screenshot',
  'missing-title',
  'missing-marquee',
  'missing-box-back',
  'missing-box-spine',
  'missing-box-3d',
  'missing-physical',
  'missing-bezel',
  'complete',
] as const;
export type RuleArtValue = (typeof RULE_ART_VALUES)[number];

export type RuleListField =
  | 'system'
  | 'genre'
  | 'region'
  | 'language'
  | 'location'
  | 'art'
  | 'ext'
  | 'tag'
  | 'variant'
  | 'status'
  | 'achievements'
  | 'integrity';

/** The achievement values a rule takes (tanda D T10). */
export const RULE_ACHIEVEMENT_VALUES = [
  'has',
  'pending',
  'complete',
  'none',
  'unsupported-version',
  'unchecked',
] as const;
export type RuleAchievementValue = (typeof RULE_ACHIEVEMENT_VALUES)[number];

/** The integrity values a rule takes (tanda D T17). */
export const RULE_INTEGRITY_VALUES = [
  'good',
  'bad',
  'unknown',
  'unchecked',
  'missing',
  'changed',
] as const;
export type RuleIntegrityValue = (typeof RULE_INTEGRITY_VALUES)[number];

export const RULE_FIELDS = [
  'system',
  'genre',
  'region',
  'language',
  'year',
  'location',
  'players',
  'art',
  'ext',
  'favorite',
  'tag',
  'variant',
  'status',
  'rating',
  'played',
  'achievements',
  'integrity',
] as const;
export type RuleField = (typeof RULE_FIELDS)[number];

/** One condition: AND across clauses, OR among a clause's values. */
export type RuleClause =
  | { field: RuleListField; in: string[]; not?: boolean }
  | { field: 'year'; from?: number; to?: number; not?: boolean }
  | { field: 'players' | 'rating'; atLeast: number; not?: boolean }
  | { field: 'played'; withinDays: number; not?: boolean }
  | { field: 'favorite'; is: boolean };

/** The longest «jugado en los últimos N días» (ten years). */
export const MAX_WITHIN_DAYS = 3650;

export interface CollectionRule {
  v: 1;
  all: RuleClause[];
}

export interface CollectionView {
  id: string;
  kind: CollectionKind;
  system_key?: SystemCollectionKey;
  /** `''` for the system ones (the interface names them). */
  name: string;
  icon?: string;
  color?: string;
  cover_game_id?: string;
  sort: CollectionSort;
  /** A smart collection's rule; absent (with `rule_unreadable`) when a
   * newer Coverly wrote it. */
  rule?: CollectionRule;
  rule_unreadable?: true;
  pinned: boolean;
  position: number;
  /** Manual and system collections, in order. */
  members?: string[];
}

export type BuiltinShelfKey =
  'continue' | 'recent' | 'favorites' | 'missing-cover';

export interface ShelfView {
  /** `continue`, `recent`, `favorites`, `missing-cover` or
   * `c:<collection id>`. */
  key: string;
  collection_id?: string;
  sort: CollectionSort;
  position: number;
}

export interface CollectionsView {
  collections: CollectionView[];
  shelves: ShelfView[];
}

export interface CollectionChange {
  view: CollectionsView;
  /** `0` when nothing changed. */
  undo: number;
}

export interface GameFactsView {
  genres?: string[];
  year?: number;
  players?: number;
  languages?: string[];
  /** Tag ids (tanda C). */
  tags?: string[];
  variants?: VariantKey[];
  play?: PlayFactsView;
  /** RetroAchievements state, when resolved (tanda D). */
  ra?: RaFactsView;
  /** Dump status and file marks, when known (tanda D). */
  integrity?: IntegrityFactsView;
}

export interface RaFactsView {
  state:
    | 'has-achievements'
    | 'no-achievements'
    | 'unsupported-version'
    | 'not-hashed'
    | 'unsupported'
    | 'unknown-system';
  pending: boolean;
  complete: boolean;
}

export interface IntegrityFactsView {
  status?: 'good' | 'bad' | 'unknown';
  stale: boolean;
  missing: number;
  changed: number;
}

export type ImportMatchMethod = 'id' | 'hash' | 'path' | 'name';

export interface ImportItemView {
  label: string;
  path?: string;
  game_id?: string;
  method?: ImportMatchMethod;
  ticked: boolean;
  title?: string;
}

export interface ImportListView {
  /** As the file names it (`''` for favourites). */
  name: string;
  /** The name a new collection takes; absent for favourites. */
  final_name?: string;
  system_key?: SystemCollectionKey;
  smart: boolean;
  items: ImportItemView[];
  skipped: number;
}

export interface ImportPreviewView {
  token: string;
  collections: ImportListView[];
  skipped: number;
}

export interface ImportTarget {
  index: number;
  /** An existing manual (or system) collection to add to. */
  into?: string;
  /** Game ids the person unticked (name matches unless ticked). */
  exclude: string[];
}

export type CollectionExportFormat = 'json' | 'esde' | 'retroarch';
export const COLLECTION_EXPORT_FORMATS: readonly CollectionExportFormat[] = [
  'json',
  'esde',
  'retroarch',
];
export type CollectionImportFormat =
  'json' | 'esde' | 'retroarch' | 'retroarch-favorites' | 'esde-favorites';
export const COLLECTION_IMPORT_FORMATS: readonly CollectionImportFormat[] = [
  'json',
  'esde',
  'retroarch',
  'retroarch-favorites',
  'esde-favorites',
];

export interface ExportReportView {
  files: string[];
  games: number;
  skipped_offline: number;
  skipped_no_folder: number;
  /** Left out because a path held a control character. */
  skipped_bad_path: number;
  /** Files written as «name (2).ext» because «name.ext» was there. */
  renamed: number;
}

export interface ShelfInput {
  key: string;
  collection_id?: string;
  sort: CollectionSort;
}

/** A change to a collection: absent leaves a field, `null` clears it. */
export interface CollectionPatch {
  name?: string;
  icon?: string | null;
  color?: string | null;
  cover_game_id?: string | null;
  rule?: CollectionRule;
  sort?: CollectionSort;
  pinned?: boolean;
}

/** What a rule reads of one game (K4). */
export interface RuleSubject {
  system_id: string;
  regions: readonly Region[] | readonly string[];
  languages: readonly string[];
  genres: readonly string[];
  year?: number;
  location_id: string;
  players_max?: number;
  /** `null` when unknown (an offline location). */
  art: {
    cover_missing: boolean;
    screenshot_missing: boolean;
    title_missing: boolean;
    /** The other types the layout stores and the game lacks. */
    missing?: readonly string[];
  } | null;
  ext: string;
  favorite: boolean;
  /** Tag ids (tanda C). */
  tags?: readonly string[];
  variants?: readonly string[];
  /** Absent = not played. */
  status?: string;
  rating?: number;
  last_played?: number;
  /** The Unix time `played` counts back from. */
  now?: number;
  /** Achievement values that hold; empty = `unchecked` (tanda D). */
  achievements?: readonly string[];
  /** Integrity values that hold; empty = `unchecked` (tanda D). */
  integrity?: readonly string[];
}
