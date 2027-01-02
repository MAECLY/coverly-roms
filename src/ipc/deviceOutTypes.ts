/**
 * Games that leave a device, or change for the library's version, and what
 * this computer keeps of them (devices spec §11.6 and §11.7), as
 * `src-tauri/src/device_out.rs`, `device_kept.rs` and the core say it.
 */
import type {
  CopyWhy,
  DeviceCopyQuestion,
  LeftGame,
  PlannedGame,
} from './deviceCopyTypes';
import type { DeviceRowsQuery } from './deviceTypes';

/** The games to take off a device: some, by their ids there or in the
 * library, or all of a filter. */
export interface DeviceOutGames {
  games?: string[];
  filter?: DeviceRowsQuery | null;
  /** The ones of the filter that stay, by their ids on the device. */
  except?: string[];
  /** Of a folder with files that nobody knows, what is known goes. */
  only_known?: boolean;
}

/** Why a copy is kept on this computer before it goes. */
export const KEEP_WHYS = [
  'not-in-library',
  'offline',
  'differs',
  'incomplete',
  'not-apart',
] as const;
export type KeepWhy = (typeof KEEP_WHYS)[number];

export type OutSure =
  /** The library has the same. */
  | { kind: 'same' }
  /** Both are read whole first. */
  | { kind: 'compare' }
  | { kind: 'keep'; why: KeepWhy };

/** The files beside a game that nobody touches. */
export const STAYS = ['save', 'licence', 'bios', 'shared', 'unknown'] as const;
export interface OutStays {
  rel: string;
  kind: (typeof STAYS)[number];
  /** Of `shared`: the other game that uses it. */
  title?: string;
}

export interface OutFile {
  rel: string;
  size: number;
  mtime_ns: number;
}

export interface PlannedOut {
  /** Its id on the device. */
  id: string;
  game: string | null;
  title: string;
  system: string;
  rel: string;
  is_folder: boolean;
  files: OutFile[];
  dirs: string[];
  pictures: OutFile[];
  sure: OutSure;
  library_cut: boolean;
  stays: OutStays[];
}

/** Why a game is not taken off. */
export const NOT_OUT = [
  'not-there',
  'unknown-files',
  'nothing',
  'unreadable',
  'may-be-library',
  'no-room-to-keep',
] as const;
export type NotOut =
  | {
      kind: Exclude<
        (typeof NOT_OUT)[number],
        'unknown-files' | 'no-room-to-keep'
      >;
    }
  | { kind: 'unknown-files'; count: number; names: string[] }
  | { kind: 'no-room-to-keep'; bytes: number };

interface StaysThere<Why> {
  id: string;
  title: string;
  system: string;
  why: Why;
}
export type NotOutGame = StaysThere<NotOut>;

export interface DeviceRemovalPlan {
  storage: string;
  games: PlannedOut[];
  left: NotOutGame[];
  counts: {
    same: number;
    compare: number;
    keep: number;
    /** Of `keep`, the ones that the library does not have. */
    only: number;
  };
  frees: number;
  /** What this computer keeps for sure, and what it may have to. */
  keeps: number;
  may_keep: number;
  computer_free: number | null;
  /** The systems whose list of games stays as it is, and why. */
  lists_stay: [string, CopyWhy][];
  stamp: string;
}

export interface DeviceRemoval {
  /** To remove this list, and no other. */
  token: string;
  plan: DeviceRemovalPlan;
  question: DeviceCopyQuestion | null;
}

export type ChangeOrder =
  /** The old one stays until the new one is whole. */
  { kind: 'both' } | { kind: 'old-first'; why: 'no-room' | 'same-folder' };

export interface PlannedChange {
  out: PlannedOut;
  new: PlannedGame;
  order: ChangeOrder;
  other_format: boolean;
}

/** Why the version of a game does not change. */
export type NotChanged =
  | { kind: 'not-another' }
  | { kind: 'out'; why: NotOut }
  | { kind: 'new'; why: LeftGame['why'] }
  | { kind: 'no-room'; needs: number; free: number };
export type NotChangedGame = StaysThere<NotChanged>;

export interface DeviceChangePlan {
  storage: string;
  changes: PlannedChange[];
  left: NotChangedGame[];
  lists_stay: [string, CopyWhy][];
  stamp: string;
}

export interface DeviceVersionChange {
  token: string;
  plan: DeviceChangePlan;
  question: DeviceCopyQuestion | null;
}

export type DeviceOutAnswer<P> =
  | { kind: 'started' }
  /** Something changed: this is the list of now. */
  | { kind: 'expired'; plan: P };

/** Why a game could not be taken off, with the others gone. */
export const OUT_WHYS = [
  'changed',
  'in-use',
  'may-be-library',
  'library-changed',
  'no-room-to-keep',
  'not-kept',
  'card-refused',
] as const;
export type OutWhy = (typeof OUT_WHYS)[number];

export type ChangeWhy =
  | { kind: 'out'; why: OutWhy }
  | { kind: 'copy'; why: CopyWhy }
  | { kind: 'no-room' };

/** Each one by its own word, for its text. */
export const BACK_WHYS = [
  'name-taken',
  'nowhere',
  'away',
  'card-refused',
  'changed',
  'only-copy',
  'waiting',
  'in-use',
] as const;
/** Why an undo did not put a game back. */
export type BackWhy =
  | { kind: 'name-taken' | 'nowhere' | 'card-refused' }
  | { kind: 'away'; root_id: string }
  | {
      kind: 'new-stays';
      why: 'changed' | 'only-copy' | 'waiting' | 'in-use';
    };

/** What a job left on this computer. */
export interface KeptCard {
  job: string;
  /** The device that has that card now; null for a forgotten one. */
  device: string | null;
  /** Its name when they left; null: it cannot be read. */
  nickname: string | null;
  games: {
    title: string;
    system: string;
    bytes: number;
    /** No other copy is known of some file of it. */
    only_copy: boolean;
  }[];
  bytes: number;
  /** Of the files that no other copy is known of. */
  only_bytes: number;
  /** Files that are not there any more. */
  lost: number;
  /** Files that nobody knows what they are. */
  unnamed: number;
  /** The job did not end: it needs them. */
  paused: boolean;
  /** They went back to the card, and are here too. */
  undone: boolean;
  created_at: string | null;
}

export interface EmptiedKept {
  files: number;
  bytes: number;
}
