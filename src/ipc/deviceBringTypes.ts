/**
 * Bringing games of a device to the library, and both directions in one list
 * (devices spec §9 and V36), as `src-tauri/src/device_bring.rs` and the core
 * say it.
 */
import type { DeviceCopyPlan, DeviceCopyQuestion } from './deviceCopyTypes';
import type { DeviceOutGames } from './deviceOutTypes';
import type { WireError } from './deviceTypes';

/** The games of a device to bring: some, by their ids there, or all of a
 * filter. */
export interface DeviceBringGames extends Omit<DeviceOutGames, 'only_known'> {
  /** These come although they seem cut. */
  also_incomplete?: string[];
  /** These come with another name if theirs is taken. */
  other_name?: string[];
}

/** Why a game does not come. The library has the first and the third ones
 * already: they are no failure. */
export const NOT_BROUGHT = [
  'in-library',
  'may-be-there',
  'other-format',
  'odd-sheet',
  'incomplete',
  'name-taken',
  'bad-name',
  'too-big',
  'folder-full',
  'licence',
  'unreadable',
  'link',
  'changed',
  'not-there',
  'no-location',
  'location-offline',
  'location-read-only',
  'other-files',
  'no-folder',
  'no-game',
] as const;
export type NotBroughtKind = (typeof NOT_BROUGHT)[number];
export interface NotBrought {
  kind: NotBroughtKind;
  root_id?: string;
  path?: string;
  file?: string | null;
  files?: number;
}

export interface NotBroughtGame {
  /** On the device. */
  id: string;
  title: string;
  system: string;
  why: NotBrought;
}

export interface BringGame {
  /** On the device. */
  id: string;
  title: string;
  system: string;
  root_id: string;
  /** Where it would be, from the folder of its location. */
  to: string;
  files: number;
  bytes: number;
  /** Its name is taken, and that one is another. */
  other_name: boolean;
  /** It seems cut, and the user wants it. */
  incomplete: boolean;
  /** Only updates and DLC, of a game that the library has. */
  is_parts: boolean;
  /** Files with names of saves that stay, and that it may need. */
  may_need: number;
}

export interface BringPlace {
  root_id: string;
  label: string;
  path: string;
  needed: number;
  free: number | null;
}

export interface BringList {
  games: BringGame[];
  bytes: number;
  left: NotBroughtGame[];
  /** Files that stay on the device, told by their names. */
  stays: { saves: number; licences: number; bios: number };
  places: BringPlace[];
  /** So much that it is asked twice. */
  large: boolean;
}

export interface DeviceImport {
  /** To bring this list, and no other. */
  token: string;
  plan: BringList;
}

/** What both sides do not agree on. */
export const CONFLICTS = [
  'only-device',
  'was-in-library',
  'changed',
  'changed-both',
  'other-version',
  'other-format',
  'incomplete',
  'gone-from-device',
  'unsure',
  'name-taken',
] as const;
export type ConflictKind = (typeof CONFLICTS)[number];

/** What may be said of one. `leave` changes nothing. */
export const CONFLICT_ANSWERS = [
  'leave',
  'bring',
  'bring-other-name',
  'put-back',
  'keep-theirs',
  'both',
  'remove',
  'copy-again',
  'stop-picking',
  'pair',
] as const;
export type ConflictAnswer = (typeof CONFLICT_ANSWERS)[number];

export interface DeviceConflict {
  /** On the device; of one that is gone from it, in the library. */
  id: string;
  library: string | null;
  title: string;
  system: string;
  conflict: ConflictKind;
  /** The first one is always `leave`. */
  offers: ConflictAnswer[];
  /** The one that counts now. */
  answer: ConflictAnswer;
  /** Why it cannot come, when it could be expected to. */
  not_brought: NotBrought | null;
}

/** What the user said. The one of a game counts more than the one of its
 * kind. */
export interface BothAnswers {
  of_kind: Partial<Record<ConflictKind, ConflictAnswer>>;
  of_game: Record<string, ConflictAnswer>;
  /** What was on screen under each kind when it was answered; null: all. */
  seen: Partial<Record<ConflictKind, string[]>> | null;
}

/** Both directions, in the order they are done. */
export interface DeviceBothWays {
  token: string;
  copy: DeviceCopyPlan['plan'];
  bring: BringList;
  conflicts: DeviceConflict[];
  /** Games whose cover on the device is another one. They stay. */
  other_covers: number;
  /** Answers that are not offered any more, by the ids of their games. */
  dropped: string[];
  question: DeviceCopyQuestion | null;
  /** What is copied is so much that it is asked twice. */
  large: boolean;
  tried: boolean;
}

/** What the undo of a job that brought games takes out of the library. */
export interface BackQuestion {
  nickname: string;
  games: number;
  /** Its card is not there: what is nowhere else waits for it. */
  away: boolean;
  /** The newer jobs that are undone first. */
  later: string[];
}

export const BRING_PAUSES = [
  'card',
  'library',
  'full',
  'denied',
  'computer-full',
  'stopped',
] as const;
export type BringPause = (typeof BRING_PAUSES)[number];

/** Why the second part of both did not start. */
export const NOT_STARTED = ['copy-stopped', 'changed', 'stopped'] as const;
export type NotStarted = (typeof NOT_STARTED)[number];

/** Why an undo leaves a game in the library. */
export const STAYS_HERE = ['only-copy', 'changed', 'unknown'] as const;
export type StaysHere = (typeof STAYS_HERE)[number];

/** How the undo of a job that brought games went. */
export interface BroughtBack {
  nickname: string;
  /** They left the library. */
  gone: string[];
  kept: { title: string; why: StaysHere }[];
  /** Files that somebody moved or deleted before. */
  not_there: number;
  /** They stay until the card, or a disk of the library, is there. */
  waits: string[];
  /** Of those, the card is what is not there. */
  away: boolean;
  unread: boolean;
}

/** How the games came to the library, or left it. */
export interface BringEnd {
  /** One for each location. */
  jobs: string[];
  of: number;
  done: string[];
  /** They did not come, but for the ones that the library has. */
  left: { title: string; why: NotBrought }[];
  /** The ones that it has already. */
  had: number;
  /** They did not come whole, and what came is nowhere else now. */
  only_copies: { id: string; title: string; files: string[] }[];
  /** The ones that a job that stopped did not bring yet. */
  waiting: number;
  /** Of those, the ones of a location that did not begin: going on does not
   * bring them. */
  not_begun: number;
  paused: { kind: BringPause; root_id?: string } | null;
  /** The name of the location that stopped it. */
  library: string | null;
  unread: boolean;
  not_started: NotStarted | null;
  /** Of both: what was copied is told all the same. */
  error: WireError | null;
  /** Of an undo; `paused` then is of it too. */
  back: BroughtBack | null;
  /** The newer jobs that were undone whole with it. */
  later: number;
}
