/**
 * Tanda D on the wire (spec §7.2): RetroAchievements, the library check
 * and the library copy. Rust's `library/{achievements,integrity,export}.rs`
 * serialise these; `contract.sample.json` holds one of each.
 */

/** Where a game stands with RetroAchievements. */
export type RaState =
  | 'has-achievements'
  | 'no-achievements'
  | 'unsupported-version'
  | 'not-hashed'
  | 'unsupported'
  | 'unknown-system';

export const RA_STATES: readonly RaState[] = [
  'has-achievements',
  'no-achievements',
  'unsupported-version',
  'not-hashed',
  'unsupported',
  'unknown-system',
];

/** «Guardar y probar»: the current user name, shown once, never kept. */
export interface RaConnected {
  name: string;
}

export interface AchievementView {
  id: number;
  title: string;
  description: string;
  points: number;
  /** Only when «Mostrar insignias» is on. */
  badge_url?: string;
  earned_at?: number;
  earned_hardcore_at?: number;
}

/** The sheet's «Logros» block. */
export interface AchievementsView {
  /** An account is connected. */
  account: boolean;
  /** «Logros» is on in Integraciones. */
  enabled: boolean;
  state: RaState;
  ra_game_id?: number;
  ra_title?: string;
  /** `user`: an id the person set. */
  source?: 'hash' | 'user';
  total?: number;
  points_total?: number;
  earned?: number;
  earned_hardcore?: number;
  points_earned?: number;
  points_earned_hardcore?: number;
  last_unlock?: { title: string; badge_url?: string; at: number };
  /** «Versión no compatible»: the versions RetroAchievements supports. */
  compatible?: string[];
  /** The list, once asked for this game. */
  achievements?: AchievementView[];
  resolved_at?: number;
  progress_at?: number;
  /** Its hash is stored: a refresh does not need the file. */
  hashed?: true;
  /** The game's location is not connected. */
  offline?: true;
}

export type IntegrityStatus = 'good' | 'bad' | 'unknown';

export type IntegrityReason =
  | 'dat-match'
  | 'dat-mismatch'
  | 'dat-partial'
  | 'name-flag'
  | 'missing-file'
  | 'no-dat'
  | 'not-in-dat'
  | 'too-large'
  | 'name-only'
  | 'arcade'
  | 'folder'
  | 'unreadable';

export type IntegrityFileState =
  'ok' | 'mismatch' | 'missing' | 'changed' | 'unknown';

export interface IntegrityFileView {
  rel_path: string;
  state: IntegrityFileState;
  crc32?: string;
  expected_crc32?: string;
}

/** The sheet's «Integridad» block (from the last check; no file read). */
export interface IntegrityView {
  status?: IntegrityStatus;
  reason?: IntegrityReason;
  dat?: string;
  dat_game?: string;
  checked_at?: number;
  /** The files changed since the check. */
  stale?: true;
  files: IntegrityFileView[];
}

/** Which games a check covers. */
export type CheckScope =
  | { kind: 'all' }
  | { kind: 'games'; ids: string[] }
  | { kind: 'location'; id: string };

export interface CheckStarted {
  task: number;
}

/** `dats` counts catalogues; `achievements` (RetroAchievements is asked)
 * counts nothing. */
export type CheckPhase = 'dats' | 'files' | 'saving' | 'achievements';

export interface CheckProgressEvent {
  task: number;
  done: number;
  total: number;
  current?: string;
  phase: CheckPhase;
}

export interface CheckSummary {
  checked: number;
  good: number;
  bad: number;
  unknown: number;
  offline_skipped: number;
  ra_hashed: number;
  cancelled: boolean;
}

export interface CheckDoneEvent {
  task: number;
  summary: CheckSummary;
  /** Why some achievements could not be asked (an error code). */
  ra_error?: string;
}

/** What «Exportar biblioteca…» wrote. */
export interface LibraryExportView {
  path: string;
  bytes: number;
  games: number;
  art: number;
  /** Null: they did not go. */
  devices: number | null;
}

export type ImportLocationState = 'connected' | 'found' | 'offline';

export interface ImportLocationView {
  id: string;
  label: string;
  games: number;
  state: ImportLocationState;
  /** Where a `found` location is now. */
  path?: string;
}

/** The preview of «Importar biblioteca…» (spec's `ImportPreviewView`). */
export interface LibraryImportPreviewView {
  token: string;
  library_name: string;
  created_at: number;
  app_version: string;
  counts: {
    games: number;
    locations: number;
    collections: number;
    tags: number;
    art: number;
  };
  locations: ImportLocationView[];
  art_bad: number;
  /** Null: the copy does not have them. */
  devices: number | null;
  /** The ones of this library, which is set aside. */
  devices_here: number;
}

/** What an import did. */
export interface ImportAppliedView {
  rebound: number;
  offline: number;
  art_copied: number;
  art_skipped: number;
  /** Where the previous database went (nothing is deleted). */
  aside?: string;
}
