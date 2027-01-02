/**
 * Copying to a device (devices spec §11.4), as `src-tauri/src/device_copy.rs`
 * and the core say it.
 */
import type { BackQuestion, BringEnd } from './deviceBringTypes';
import type { BackWhy, ChangeWhy } from './deviceOutTypes';
import type { DeviceSpace, WireError } from './deviceTypes';

/** What a job does on the card: it copies games, removes them, or changes
 * them for the library's version. `bring` writes nothing on it: it brings
 * games to the library. */
export const DEVICE_TASKS = ['copy', 'remove', 'change', 'bring'] as const;
export type DeviceTask = (typeof DEVICE_TASKS)[number];
/** The ones that write on the card. */
export type CardTask = Exclude<DeviceTask, 'bring'>;

/** A copy that stopped before its end. */
export interface DeviceJob {
  job: string;
  task: DeviceTask;
  /** Games copied; or undone, of an undo that stopped. */
  done: number;
  /** 0: its list cannot be read, and it cannot go on. */
  of: number;
  undoing: boolean;
  /** Of pictures alone: they are what is counted. */
  pictures: boolean;
  /** Pictures yet to be copied, when no game is. */
  pictures_left: number;
  /** Of `of`, the games of a location of the library that did not begin:
   * going on does not bring them. */
  not_begun: number;
}

/** «Is it this card?», with what is on it now. */
export interface DeviceCopyQuestion {
  task: CardTask;
  nickname: string;
  face: {
    name: string | null;
    total: number | null;
    free: number | null;
    /** Up to three. */
    games: string[];
  };
  /** How many games an undo would take out, or put back if they were
   * removed or changed; null: it is not one. */
  undo: number | null;
  /** And how many pictures. */
  pictures: number;
  only_covers: boolean;
  /** The card says by itself which one it is. */
  sure: boolean;
}

export type DeviceCopyWarn =
  | { kind: 'shows-not-known' }
  | { kind: 'not-on-android'; ext: string }
  /** It is taken out of its archive. */
  | { kind: 'extracted' };

export interface PlannedGame {
  game: string;
  title: string;
  system: string;
  files: {
    root_id: string;
    from: string;
    to: string;
    /** On the card. */
    size: number;
    mtime_ns: number;
    /** What is taken out, when `from` is an archive. */
    entry?: {
      index: number;
      name: string;
      crc32: number | null;
      packed: number;
    };
  }[];
  new_folder: string | null;
  /** The name it gets there, when it cannot keep its own. */
  renamed: string | null;
  warn: DeviceCopyWarn[];
}

/** Why a game is not copied. */
export const LEFT_OUT = [
  'hidden',
  'no-folder',
  'ask-folder',
  'too-big',
  'bad-name',
  'name-taken',
  'name-in-copy',
  'folder-full',
  'incomplete',
  'licence',
  'needs-extracting',
  'encrypted',
  'not-one-game',
  'unreadable',
  'offline',
  'missing',
  'held',
  'to-decide',
] as const;
export type LeftOutKind = (typeof LEFT_OUT)[number];

/** A version that goes for being compatible with RetroAchievements. */
export interface DeviceByRa {
  game: string;
  title: string;
  system: string;
  /** The version that would go without that. */
  instead_of: string;
}

export interface LeftGame {
  game: string;
  title: string;
  system: string;
  why: {
    kind: LeftOutKind;
    ext?: string;
    proposed?: string;
    file?: string | null;
    path?: string;
    root_id?: string;
  };
}

/** What happens with the pictures. `covers` and `others` go; the rest are
 * games. */
export interface PictureTally {
  covers: number;
  others: number;
  /** They have a cover there already, and it stays. */
  taken: number;
  /** The library has no cover of them. */
  without: number;
  /** They were there before, without a cover: it goes only if it is asked. */
  offered: number;
  /** Why this console gets none. */
  none: 'memory' | 'unknown' | null;
}

export interface DeviceCopyPlan {
  /** To copy this list, and no other. */
  token: string;
  plan: {
    storage: string;
    games: PlannedGame[];
    left: LeftGame[];
    /** The versions that go for being compatible with RetroAchievements. */
    by_ra: DeviceByRa[];
    art: PictureTally;
    /** The systems whose list of games on the console gets lines. */
    lists: string[];
    /** The ones whose list cannot be read: they get no pictures. */
    bad_lists: string[];
    /** The same, of a console that was turned off without saving. */
    unsaved_lists: string[];
    /** What the console has not saved cannot be seen on this card. */
    console_unseen: boolean;
    /** Files that never leave the library, told by their names. */
    never: { licences: number; bios: number; saves: number };
    space: DeviceSpace;
    stamp: string;
  };
  /** Null: the card says by itself which one it is. */
  question: DeviceCopyQuestion | null;
  /** So much that it is asked twice. */
  large: boolean;
  /** Somebody tried its frontend on a console. */
  tried: boolean;
}

export type DeviceCopyAnswer =
  | { kind: 'started' }
  /** Something changed: this is the list of now. */
  | { kind: 'expired'; plan: DeviceCopyPlan }
  | { kind: 'ask'; token: string; question: DeviceCopyQuestion }
  | { kind: 'not-done-here'; there: number; of: number }
  /** Of a job that brought games: they would leave the library. */
  | { kind: 'ask-back'; token: string; question: BackQuestion };

/** To go on with a job, or to undo it. */
export interface DeviceJobRequest {
  job: string;
  /** Of the question that was said yes to. */
  token?: string | null;
  /** Only to undo: also when most of it is not there any more. */
  only_what_matches?: boolean;
}

export const COPY_PAUSES = [
  'card',
  'card-failed',
  'full',
  'read-only',
  'computer-full',
  'library',
  'stopped',
] as const;
export type CopyPause = (typeof COPY_PAUSES)[number];

/** Why one game was not copied, with the others copied. */
export const COPY_WHYS = [
  'missing',
  'changed',
  'unreadable',
  'name-taken',
  'bad-name',
  'too-big',
  'folder-full',
  'read-back',
  'bad-list',
  'unsaved-list',
  'no-backup',
] as const;
export type CopyWhy = (typeof COPY_WHYS)[number];

/** How it ended, by the titles of the games. */
export interface DeviceCopyEnd {
  job: string;
  task: DeviceTask;
  of: number;
  /** Copied, or undone. */
  done: string[];
  failed: { title: string; why: CopyWhy }[];
  /** They could not be removed or changed, and stay as they were. */
  not_taken: { title: string; why: ChangeWhy }[];
  /** Of how many games this computer keeps a copy. */
  kept: number;
  /** Files of games that left, that could not be deleted. */
  stayed: string[];
  /** Of an undo, the ones that did not go back. */
  not_back: { title: string; system: string; why: BackWhy }[];
  /** Pictures of games that changed, that were not copied. */
  change_pictures_failed: number;
  /** They were not on the card any more. */
  gone: string[];
  /** These stay on the card. */
  changed: string[];
  only_copy: string[];
  waiting: string[];
  /** Whole: a program has some file of them open. */
  in_use: string[];
  /** In part: some of their files were deleted. */
  partly: string[];
  /** Not copied yet, of one that stopped. */
  left: number;
  paused: { kind: CopyPause; root_id?: string } | null;
  /** The location that is not there, if that stopped it. */
  library: string | null;
  /** The card does not keep what is written on it. */
  not_kept: boolean;
  /** What the card has of the job, then. */
  not_kept_games: string[];
  /** Copied, or taken out. The lists above are of games alone. */
  pictures: number;
  pictures_failed: { title: string; why: CopyWhy }[];
  pictures_left: number;
  /** Of games that were taken out: these stay on the card. */
  pictures_kept: string[];
  /** The lists of games of the console that were left, by their systems. */
  lists_failed: { title: string; why: CopyWhy }[];
  /** The ones that keep some line of what was taken out. `changed`: the
   * console wrote in it. */
  lists_kept: { title: string; why: CopyWhy }[];
  /** It was of pictures alone, and `of` is of them. */
  only_pictures: boolean;
  only_covers: boolean;
  /** What came to the library, or left it again: all there is of a job that
   * brings games, and the second part of one that goes both ways. */
  bring: BringEnd | null;
}

export interface DeviceCopyView {
  /** The device. */
  id: string;
  nickname: string;
  /** `copy`: it does its task, whichever it is. */
  kind: 'copy' | 'undo';
  /** The part that runs, of one that goes both ways. */
  task: DeviceTask;
  /** It copies to the device, and then brings games to the library. */
  both: boolean;
  /** `finishing`: all is copied, and it is being checked. */
  state: 'running' | 'finishing' | 'ended';
  /** From 1; 0 before the first one. */
  game: number;
  games: number;
  title: string;
  bytes: number;
  total: number;
  end: DeviceCopyEnd | null;
  error: WireError | null;
}

/** Of a job of the history. */
export interface DeviceHistory {
  task: DeviceTask;
  /** Its name when they were copied. */
  nickname: string;
  /** The device that has that card now; null for a forgotten one. */
  id: string | null;
  /** The ones that were copied; of an undo that stopped, undone. */
  games: number;
  /** 0: its list cannot be read, and it cannot go on. */
  of: number;
  /** It is an undo of a copy that stopped before its end. */
  undoing: boolean;
  /** Of pictures alone: they are what is counted. */
  pictures: boolean;
  /** The card did not keep what was written on it. */
  not_kept: boolean;
}
