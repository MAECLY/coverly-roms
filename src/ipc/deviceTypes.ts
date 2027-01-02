/* Devices: mirror of coverly_core::devices::{view,detect,store} and
 * src-tauri/src/devices.rs (devices spec §13). */
import type { DeviceJob } from './deviceCopyTypes';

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
  // Its device came in a copy of the library.
  'imported',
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
  /** A copy to it that stopped before its end. */
  job: DeviceJob | null;
  /** Games of the last copy, if the card does not keep them as written. */
  not_kept: string[];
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
  /** It changes when a followed collection may hold other games: the open
   * table is asked for again. */
  looks: number;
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
  'changed',
  'unsure',
  'only-library',
  'only-device',
  'unchecked',
] as const;
export type DeviceStatus = (typeof DEVICE_STATUSES)[number];

/** Why a game goes on a device, or does not. */
export const DEVICE_GOES = [
  'picked',
  'as-is',
  'collection',
  'everything',
  'with-its-game',
  'refused',
  'system-no',
  'no',
] as const;
export type DeviceGoes = (typeof DEVICE_GOES)[number];

/** What the next copy does with a game. */
export const DEVICE_WILLS = [
  'copy',
  'complete',
  'nothing',
  'decide',
  'held',
] as const;
export type DeviceWill = (typeof DEVICE_WILLS)[number];

/** Whether a game to decide may live beside what is there. */
export const DEVICE_BOTH = [
  'yes',
  'same-name',
  'check-first',
  'broken',
] as const;
export type DeviceBoth = (typeof DEVICE_BOTH)[number];

/** What the user says of a game to decide; none removes anything.
 * `anyway`: one that seems cut in the library is copied as it is. */
export const DEVICE_DECISIONS = ['keep-theirs', 'both', 'anyway'] as const;
export type DeviceDecision = (typeof DEVICE_DECISIONS)[number];

/** The games that were decided, and the ones that could not be so. */
export interface DecidedGames {
  done: number;
  left: number;
  /** The stamp that the ticked filter has after it, when only this changed
   * it. */
  seen: string | null;
}

/** The rows with something to do. */
export const DEVICE_TODOS = [
  'to-copy',
  'to-update',
  'lacking',
  'to-decide',
  'held',
] as const;
export type DeviceTodo = (typeof DEVICE_TODOS)[number];

/** Where the frontend of a card keeps the covers. */
export const DEVICE_ART_PLACES = ['card', 'internal', 'unknown'] as const;
export type DeviceArtPlace = (typeof DEVICE_ART_PLACES)[number];

/** A number of updates, of DLC and of mods. */
export interface DeviceTally {
  updates: number;
  dlc: number;
  mods: number;
}

/** Why an update, a DLC or a mod stays in the library. */
export const DEVICE_STAYS = [
  'installed-in-emulator',
  'extract-first',
  'not-supported',
  'no-emulator',
  'in-archive',
  'not-on-discs',
  'other-rom',
  'other-there',
  'not-same',
  'not-known',
] as const;
export type DeviceStays = Partial<
  Record<(typeof DEVICE_STAYS)[number], DeviceTally>
>;

/** An update, a DLC or a mod of a game. */
export interface DeviceItem {
  part: string;
  /** Its path inside the game. */
  rel: string;
  bytes: number;
  version: string | null;
  newest: boolean;
  fit: { kind: 'goes' | (typeof DEVICE_STAYS)[number]; why?: unknown };
  /** Null: a file of the device that was not read yet may be it, or has its
   * version written in another way. */
  on_device: boolean | null;
}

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
  goes: DeviceGoes;
  will: DeviceWill;
  /** Of one to decide that has something there. */
  both: DeviceBoth | null;
  /** What it lacks of what the user wants there. */
  missing: DeviceItem[];
  /** What the user wants there and stays in the library. */
  stays: DeviceItem[];
  /** What goes with it, or is added to it, when it is taken. */
  brings: DeviceTally;
  /** All its updates go: which one is the newest is not known. */
  all_updates: boolean;
  /** Updates or DLC without their game: only by hand. */
  alone: boolean;
  /** The followed collection that takes it. */
  collection: string | null;
  /** Another version or copy of it goes, or is there, instead. */
  instead: string | null;
  /** It goes for being compatible with RetroAchievements: the version that
   * would go without that. */
  for_ra: string | null;
  /** When it was seen that the user had removed it there, or `instead`
   * (Unix seconds). */
  held_since: number | null;
  /** Of a changed one: the library's is not what was left there either. */
  changed_both: boolean;
  /** Only there: Coverly left it, and the library has it no more. */
  was_in_library: boolean;
}

/** A collection a device follows, with what it holds. */
export interface FollowedCollection {
  id: string;
  /** Empty for Favorites. */
  name: string;
  system_key: 'favorites' | 'hidden' | null;
  games: number;
  /** How many games its rule could not decide. */
  unknown: number;
  /** The disks were not looked at yet, and its rule needs it. */
  pending: boolean;
}

export interface DeviceRowsQuery {
  status: DeviceStatus | null;
  todo: DeviceTodo | null;
  /** Only the ones that go. */
  chosen: boolean;
  /** Only the ones that are on the device. */
  there: boolean;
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
  /** Whatever status is asked for, as `counts`. */
  to_copy: number;
  to_update: number;
  lacking: number;
  to_decide: number;
  held: number;
  /** Of the rows that match, the ones that a whole filter takes. */
  takeable: number;
  /** Of those, what goes with them, what stays in the library and how many
   * take every update. */
  brings: DeviceTally;
  stays: DeviceStays;
  all_updates: number;
  /** How many games the user chose, whatever is shown. */
  chosen: number;
  /** What goes with a game that has no answer of its own; no «no». */
  with_each: [string, DeviceTake][];
  followed: FollowedCollection[];
  /** Of all that goes on the device, whatever is shown. */
  space: DeviceSpace;
  /** Which games of the library match, in every page: a filter is only
   * taken if it still says the same. */
  stamp: string;
}

/** What copying takes, and what there is. */
export interface DeviceSpace {
  games: number;
  /** What stays on the card, without the covers. */
  adds: number;
  /** The covers: about. */
  art: number;
  art_place: DeviceArtPlace | null;
  /** All that has to be free, with a margin. */
  need: number;
  free: number | null;
  total: number | null;
  short_by: number;
  /** What each system takes, the largest first. */
  systems: [string, number][];
  /** Everything that goes was compared and has a size. */
  sure: boolean;
  /** The chosen games that wait for a decision: not in the figure. */
  waiting: number;
}

/** The space with a draft. */
export interface DeviceDraftSpace extends DeviceSpace {
  /** The games that go already, are not in the draft, and would change if
   * the device said its `all` from now on. */
  others: number;
}

/** How much of a part goes with a game. */
export type DeviceTake = 'no' | 'latest' | 'all';

/** What goes with the games that are chosen; empty: what is normal. */
export interface DeviceGameAnswer {
  /** `updates`, `dlc`, `demo`, `mods`, `cheats`, `art`, `extras:<folder>`. */
  parts: [string, DeviceTake][];
  /** Updates and DLC, by their path inside the game: of one game only. */
  items: [string, boolean][];
  /** Over the games that were answered apart too. */
  over_own: boolean;
}

/** The filter that is ticked while one game of it is said something of. */
export interface DeviceSeen {
  query: DeviceRowsQuery;
  stamp: string;
}

/** The games that are named, or every one of a filter. */
export type PickGames = {
  take: boolean;
  seen?: DeviceSeen;
  answer?: DeviceGameAnswer;
} & (
  | { games: string[] }
  | {
      filter: {
        query: DeviceRowsQuery;
        stamp: string;
        /** The games that were left out by hand. */
        except: string[];
      };
    }
);

/** Who gave an answer: they are always shown together. */
export const DEVICE_FROM = ['normal', 'device', 'system', 'game'] as const;
export interface DeviceResolved {
  take: DeviceTake;
  from: (typeof DEVICE_FROM)[number];
}

/** The games that a panel of what goes with each one is of. */
export type DeviceChoiceOf =
  | { games: string[] }
  | {
      filter: { query: DeviceRowsQuery; stamp: string; except: string[] };
    };

export type DecideGames = DeviceChoiceOf & {
  decision: DeviceDecision;
  seen?: DeviceSeen;
};

/** An update or a DLC that may go, and whether it does as things are. */
export interface DeviceChoiceItem extends DeviceItem {
  take: boolean;
}

export interface DeviceChoiceGame {
  id: string;
  title: string;
  system_id: string;
  /** Of the game itself; 0 when it is on the device. */
  bytes: number;
  there: boolean;
  goes: DeviceGoes;
  /** It was answered apart. */
  own: boolean;
  art: DeviceTake;
  /** Its covers in the library; 0 when it gets none. */
  art_bytes: number;
  items: DeviceChoiceItem[];
  /** The ones that stay in the library, and why. */
  stays: DeviceItem[];
  /** Which of its updates is the newest is known. */
  sure_newest: boolean;
}

export interface DeviceChoice {
  games: DeviceChoiceGame[];
  /** Of a system that the device does not take: they are not in `games`. */
  off: number;
  /** What the device says of updates, DLC and covers. */
  normal: [string, DeviceResolved][];
  /** What the systems of these games say of the same, where they do. */
  systems: [string, [string, DeviceTake][]][];
  art_place: DeviceArtPlace | null;
}

/** A game that does not go as its device says. */
export interface DeviceOwnAnswer {
  id: string;
  title: string;
  system_id: string;
  /** The user said that it does not go. */
  refused: boolean;
  parts: [string, DeviceTake][];
  /** How many updates and DLC were answered by themselves. */
  items: number;
}

/** A system whose emulator has to be said, or was said by the user. */
export interface DeviceSystemEmulator {
  system_id: string;
  said: string | null;
  /** By id and name. */
  may_be: [string, string][];
  /** How many games wait for it. */
  games: number;
}

/** One part of a system. */
export interface DeviceSystemPart extends DeviceResolved {
  part: string;
  /** How many of its games have something of it. */
  games: number;
  /** Nothing of it fits the device, and why, as `DeviceItem.fit.kind`. */
  why: string | null;
}

/** What a system answers of its games. */
export interface DeviceSystemAnswers {
  system_id: string;
  games: number;
  /** false: only the ones that are chosen one by one go. */
  goes: boolean;
  parts: DeviceSystemPart[];
  /** What it answers by itself, also of what is not in `parts`. */
  own: [string, DeviceTake][];
}

/** «Qué se lleva»: what the device says, and who says another thing. */
export interface DeviceAnswers {
  take_all: boolean;
  /** Of several versions, the one compatible with RetroAchievements goes. */
  prefer_ra: boolean;
  parts: [string, DeviceResolved][];
  systems: DeviceSystemAnswers[];
  own: DeviceOwnAnswer[];
  emulators: DeviceSystemEmulator[];
}

/** A few answers with a name, and what they would change of a device. */
export interface DeviceTemplate {
  id: string;
  /** Of Coverly's, in English: the app has its own names. */
  name: string;
  built_in: boolean;
  parts: [string, DeviceTake][];
  changes: { part: string; before: DeviceTake; after: DeviceTake }[];
}

/** Who answers by itself of the parts of a template. */
export interface DeviceTemplateExceptions {
  systems: string[];
  games: number;
}

export interface DeviceTemplates {
  templates: DeviceTemplate[];
  exceptions: DeviceTemplateExceptions;
}

/** The games of the library on a device. */
export interface OnDevice {
  id: string;
  nickname: string;
  icon: string;
  /** It was read whole once: what is not in `on` is not there. */
  read: boolean;
  on: string[];
  /** The ones that it may have. */
  maybe: string[];
  /** The links that were not followed: what is in them is not known. */
  skipped_links: string[];
  /** The folders that no system claims: nor is what is in these. */
  unknown_folders: string[];
}
export interface OnDevicesView {
  devices: OnDevice[];
}

/** What a device has of a game, in the table of all of them. */
export const OVERVIEW_CELLS = [
  'same',
  'changed',
  'other-format',
  'other-version',
  'by-user',
  'incomplete',
  'only-device',
  'unsure',
  'compare-again',
  'not-there',
  'system-off',
  'never-read',
  'blank',
] as const;
export type OverviewCell = (typeof OVERVIEW_CELLS)[number];

export interface OverviewDevice {
  id: string;
  nickname: string;
  icon: string;
  /** null: it was never read whole. */
  last_read_at: number | null;
  /** How many games of the library it may have. */
  maybe: number;
  /** How many of its games have no pair, and may be of the library. */
  unsettled: number;
  /** The links that were not followed: what is in them is not known. */
  skipped_links: string[];
  /** The folders that no system claims: nor is what is in these. */
  unknown_folders: string[];
  /** The systems that the user does not take there. */
  off: string[];
}

export interface OverviewLine {
  /** Of the library; null: it is only on a device. */
  game: string | null;
  /** Without one, the game of the device: its title may be of two. */
  device_game: string | null;
  system_id: string;
  title: string;
  /** One for each device. */
  cells: OverviewCell[];
}

/** Which games of all the devices are shown. */
export type OverviewOnly =
  'all' | 'nowhere' | 'only-on-devices' | 'different' | { in: string };

export interface OverviewQuery {
  system: string | null;
  text: string;
  only: OverviewOnly;
}

export interface OverviewPage {
  /** Of the table this page is from: pages of two do not go together. */
  token: number;
  devices: OverviewDevice[];
  rows: OverviewLine[];
  total: number;
  systems: [string, number][];
}

/** A game of the library on one device, for its sheet. */
export interface GameOnDevice {
  device_id: string;
  nickname: string;
  /** The collection that takes it; Favorites has no name of its own. */
  by: Pick<FollowedCollection, 'name' | 'system_key'> | null;
  /** null: the device does not take its system. */
  goes: DeviceRow['goes'] | null;
  will: DeviceRow['will'];
  there: boolean;
  collection: string | null;
  /** Something of it was answered apart. */
  own: boolean;
  system_id: string;
  /** Its system has an answer of its own: it goes back to that one. */
  system_says: boolean;
  /** An update or a DLC without its game. */
  alone: boolean;
  parts: [string, DeviceResolved][];
  /** All of them, also the ones that are there or stay in the library. */
  items: DeviceChoiceItem[];
  /** Answered by themselves, and no longer in the library. */
  gone: string[];
  /** It has mods, in a location that is not connected. */
  mods_away: boolean;
  /** It does not go as far as it is known: a collection may take it. */
  unsure: boolean;
  /** Another version or copy of it goes, or is there, instead. */
  instead: string | null;
  /** When it was seen that the user had removed it there, or `instead`. */
  held_since: number | null;
  art_place: DeviceChoice['art_place'];
}

/** What the user said in the panel. */
export interface DeviceDraft {
  /** The ones that are taken. */
  games: string[];
  /** What goes with them; the ones answered apart before keep theirs. */
  all: [string, DeviceTake][];
  /** Of one alone: it takes the place of what was said of it before. */
  own: [string, DeviceGameAnswer][];
  /** `all` is what the device says from now on. */
  next: boolean;
  /** Only what goes with them is answered: none is chosen by hand. */
  keep: boolean;
}

export interface PickedGames {
  games: number;
  /** Of a «no», the others: they are no longer the ones that were removed
   * there. */
  freed: number;
  /** Of a «no», the ones that did not go because of their system: now they do
   * not when it goes either. */
  refused: number;
  /** They go, with the answer they had of their own. */
  kept_own: number;
  /** What will happen to the ones that were taken now. */
  to_copy: number;
  to_update: number;
  waiting: number;
  stays: DeviceStays;
  all_updates: number;
  /** As `DecidedGames.seen`. */
  seen: string | null;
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
