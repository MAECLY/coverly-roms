/* Devices: mirror of coverly_core::devices::{view,detect,store} and
 * src-tauri/src/devices.rs (devices spec §13). */

/** A backend error inside a payload; `toBackendError` reads it. */
export interface WireError {
  code: string;
  detail?: unknown;
}

export const DEVICE_STATES = [
  'connected',
  'offline',
  'needs-answer',
  'reading',
] as const;
export type DeviceState = (typeof DEVICE_STATES)[number];

/** Why it cannot be told which card it is. */
export const QUESTION_WHYS = [
  'alike',
  'other-card',
  'changed-a-lot',
  'id-and-content-disagree',
  'shared-id',
  'empty',
  // What Coverly's own file on the card tells.
  'maybe-copy',
  'older-copy',
  'other-branch',
] as const;
export type QuestionWhy = (typeof QUESTION_WHYS)[number];

export interface DeviceQuestion {
  why: QuestionWhy;
  path: string;
  /** Of `changed-a-lot`: how many games of the last read are there. */
  found: number | null;
  sample: number | null;
  /** The devices it may be. */
  options: {
    device_id: string;
    nickname: string;
    last_seen_at: number | null;
  }[];
}

/** A folder the device uses, from its root. */
export interface DevicePlace {
  role: string;
  emulator: string;
  rel_path: string;
}

/** What the user corrected of one system; all null: as the frontend. */
export interface DeviceSystem {
  system_id: string;
  accepted: boolean | null;
  emulator: string | null;
  /** From the games folder. */
  folder: string | null;
}

export const CARD_WANTS = ['ask', 'on', 'off'] as const;
export type CardWant = (typeof CARD_WANTS)[number];

/** What a card has where Coverly's own file goes. */
export const CARD_STATES = [
  'absent',
  'gone',
  'ok',
  'damaged',
  'newer',
  'foreign',
] as const;
export type CardState = (typeof CARD_STATES)[number];

/** Coverly's own file on a card. */
export interface CardFile {
  want: CardWant;
  /** Null: it is not connected. */
  state: CardState | null;
  /** Unix seconds. */
  written_at: number | null;
  bytes: number | null;
  /** Of its last write. */
  problem: 'full' | 'read-only' | 'failed' | null;
  /** After an answer: some of its games, to confirm which card it is. */
  examples: string[];
}

export const CARD_FILE_ACTIONS = ['create', 'update', 'delete', 'off'] as const;
export type CardFileAction = (typeof CARD_FILE_ACTIONS)[number];

export interface DeviceCard {
  id: string;
  nickname: string;
  /** `handheld`, or the id of a system. */
  icon: string;
  profile_id: string;
  state: DeviceState;
  path: string | null;
  games: number;
  free: number | null;
  total: number | null;
  /** Unix seconds. */
  last_read_at: number | null;
  /** Null when it is not connected, or it is not known which card it is. */
  connected_since: number | null;
  /** Its games were read after an answer that is not confirmed. */
  answered: boolean;
  question: DeviceQuestion | null;
  /** Folders of games of no known system. */
  unknown_folders: string[];
  /** Links its last read went past: games may be behind them. */
  skipped_links: string[];
  /** Files whose content its last read could not learn, from the card. */
  unread_files: string[];
  /** The same of the library, from its location. */
  unread_library: string[];
  /** Why its last read did not end. */
  problem: WireError | null;
  places: DevicePlace[];
  systems: DeviceSystem[];
  card_file: CardFile;
}

/** A connected card that was not added. */
export interface DeviceVolume {
  path: string;
  label: string;
  total: number | null;
  profile_id: string | null;
  boot: boolean;
  games_first: boolean;
}

export interface DevicesView {
  devices: DeviceCard[];
  volumes: DeviceVolume[];
}

/** What says which frontend a card is of. */
export const DEVICE_MARKERS = [
  'knulli',
  'batocera',
  'muos',
  'es-de',
  'retro-arch',
  'onion',
  'min-ui',
  'garlic-os',
  'anbernic-stock',
  'contents',
] as const;
export type DeviceMarker = (typeof DEVICE_MARKERS)[number];

export interface ProfileChoice {
  id: string;
  name: string;
  /** The console somebody tried it on. */
  tried: string | null;
}

/** A folder that may be added as a device. */
export interface DeviceProbe {
  path: string;
  name: string;
  /** The frontend, or the ones it may be; empty: it cannot be told. */
  profile_ids: string[];
  /** One per frontend of `profile_ids`. */
  because: DeviceMarker[];
  choices: ProfileChoice[];
  boot: boolean;
  places: DevicePlace[];
  games: number;
  systems: number;
  unknown_folders: string[];
  /** Devices that have the same frontend. */
  same_profile: number;
  /** `library`, `added`, `same-id`, `not-a-folder`, `system-root`, `home`
   * or `app-dir`. */
  refused: string | null;
  /** The device it is, or whose games it has. */
  same_as: string | null;
  looks_like_library: boolean;
  /** It was in an Android console. */
  android: boolean;
  card_file: CardState;
  read_only: boolean;
}

export interface AddDevice {
  path: string;
  nickname: string;
  icon: string;
  profile_id: string;
  places: DevicePlace[];
  systems: DeviceSystem[];
  /** «Es una copia». */
  is_copy: boolean;
  /** «Es otra carpeta»: not the library. */
  other_folder: boolean;
  /** «Es otra»: it has the games of a known one. */
  other_card: boolean;
  /** Keep Coverly's own file on the card. */
  card_file: boolean;
}

/** What is missing stays as it was. */
export interface DeviceChange {
  nickname?: string;
  icon?: string;
  profile_id?: string;
  places?: DevicePlace[];
  systems?: DeviceSystem[];
}

export const DEVICE_ANSWERS = [
  'it-is',
  'it-is-another',
  'it-was-not',
  'confirm',
  'accept-missing',
] as const;
export type DeviceAnswer = (typeof DEVICE_ANSWERS)[number];

/** What a row of the comparison is, in the order Rust decides. */
export const DEVICE_STATUSES = [
  'incomplete',
  'same',
  'other-format',
  'other-version',
  'unsure',
  'only-library',
  'only-device',
  'unchecked',
] as const;
export type DeviceStatus = (typeof DEVICE_STATUSES)[number];

/** What says that two games are the same, the strongest first. */
export const DEVICE_PROOFS = ['full', 'declared', 'title', 'prefix'] as const;
export type DeviceProof = (typeof DEVICE_PROOFS)[number];

/** A game as one side has it. */
export interface DeviceRowSide {
  id: string;
  title: string;
  rel_path: string;
  /** Its extension; empty for a folder. */
  format: string;
  files: number;
  bytes: number;
  incomplete: boolean;
}

export interface DeviceRow {
  status: DeviceStatus;
  proof: DeviceProof | null;
  /** Both sides are known to be whole. */
  whole: boolean;
  /** When the files of the device were read (Unix seconds). */
  read_at: number | null;
  /** Another computer read one of them, and wrote it on the card. */
  from_card: boolean;
  system_id: string;
  library: DeviceRowSide | null;
  device: DeviceRowSide | null;
  odd_sheet: boolean;
  by_user: boolean;
  library_offline: boolean;
  /** Of an unchecked one, the file of each side that is still to be read:
   * of the game, or one that may be it. */
  unread_library: string | null;
  unread_device: string | null;
  /** Other devices with the same frontend that have it. */
  also_on: string[];
}

export interface DeviceRowsQuery {
  status: DeviceStatus | null;
  system: string | null;
  text: string;
  by_size: boolean;
  offset: number;
  limit: number;
}

export interface DeviceRows {
  rows: DeviceRow[];
  /** In every page. */
  total: number;
  /** By status, whatever status is asked for; one with none is missing. */
  counts: Partial<Record<DeviceStatus, number>>;
  systems: [string, number][];
}

export const DEVICE_STEPS = [
  'waiting',
  'listing',
  'games',
  'contents',
  'checking',
] as const;
export type DeviceStep = (typeof DEVICE_STEPS)[number];

export interface DeviceReadEvent {
  id: string;
  step: DeviceStep;
  /** The folder of `games`. */
  system: string | null;
  /** Bytes in `checking`. */
  done: number;
  total: number;
  finished: boolean;
  error: WireError | null;
}
