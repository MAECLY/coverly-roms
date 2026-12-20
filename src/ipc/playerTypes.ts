/**
 * Free tags, variant labels and player state on the wire (tanda C spec
 * §7.2). Rust keeps them by stable game id; the person's value of a field
 * wins and shows «Editado por ti».
 */

export interface TagView {
  id: string;
  name: string;
}

export interface TagChange {
  tags: TagView[];
  /** `0` when nothing changed (creating a tag that exists). */
  undo: number;
}

export const VARIANTS = [
  'beta',
  'demo',
  'prototype',
  'translation',
  'hack',
  'unlicensed',
  'not-game',
] as const;
export type VariantKey = (typeof VARIANTS)[number];

export const PLAY_STATUSES = ['not-played', 'played', 'completed'] as const;
export type PlayStatus = (typeof PLAY_STATUSES)[number];

export type PlaySource = 'user' | 'retroarch' | 'retroarch-history' | 'esde';
export type VariantSource = 'user' | 'nointro' | 'screenscraper' | 'scan';

export interface PlayFactsView {
  status: PlayStatus;
  rating?: number;
  /** Unix seconds. */
  last_played?: number;
  /** Seconds. */
  play_time?: number;
  play_count?: number;
}

export const PLAYER_FIELDS = [
  'status',
  'rating',
  'notes',
  'play_time',
  'last_played',
  'play_count',
] as const;
export type PlayerField = (typeof PLAYER_FIELDS)[number];

export interface PlayerFieldView {
  field: PlayerField;
  /** `null` when nothing says anything, or the person emptied it. */
  value: unknown;
  source?: PlaySource;
  others: { source: PlaySource; value: unknown }[];
}

export interface PlayerView {
  fields: PlayerFieldView[];
  /** `false` when the game's drive is not connected. */
  editable: boolean;
  offline_volume?: string;
}

export type PlayerFieldMode = 'set' | 'clear' | 'revert';

export interface VariantsView {
  variants: VariantKey[];
  source: VariantSource;
  others: { source: VariantSource; variants: VariantKey[] }[];
}

export type PlayImportKind = 'retroarch-logs' | 'retroarch-history' | 'esde';
export const PLAY_IMPORT_KINDS: readonly PlayImportKind[] = [
  'retroarch-logs',
  'retroarch-history',
  'esde',
];

export interface PlayItemView {
  label: string;
  path?: string;
  game_id?: string;
  title?: string;
  method?: 'id' | 'hash' | 'path' | 'name';
  ticked: boolean;
  offline?: true;
  play_time?: number;
  last_played?: number;
  play_count?: number;
  /** Position in RetroArch's history, most recent first (0 based). */
  history_rank?: number;
}

export interface PlayPreviewView {
  token: string;
  items: PlayItemView[];
  /** Entries the files held that could not be read. */
  skipped: number;
  /** Matched games whose drive is not connected (skipped on apply). */
  offline: number;
  /** The files' times are local times read with the given offset. */
  local_time_note?: true;
}

export interface PlayApplyView {
  applied: number;
  offline_skipped: number;
  undo: number;
}
