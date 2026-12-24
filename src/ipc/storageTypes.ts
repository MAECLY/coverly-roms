/* «Almacenamiento»: mirror of coverly_core::library::{storage,moves,
 * reclaim} and src-tauri/src/storage.rs (storage spec §6). */

import type { LargeTransferDetail, RootState } from './types';

/** What a game's bytes are for, in Rust's order. Saves are left out. */
export const STORAGE_PARTS = [
  'base',
  'updates',
  'dlc',
  'demo',
  'mods',
  'cheats',
  'extras',
  'art',
] as const;
export type StoragePart = (typeof STORAGE_PARTS)[number];

export interface PartSize {
  part: StoragePart;
  /** On the disk, a file with several names counted once per game. */
  bytes: number;
  files: number;
  /** Of those, bytes another game of the location also counts. */
  shared: number;
}

export interface DiskSpace {
  total: number;
  /** For this user. */
  free: number;
}

/** A location as the database knows it (`LibraryRoot` is Inicio's). */
export interface StorageRoot {
  id: string;
  position: number;
  main: boolean;
  state: RootState;
  /** Where it is now; null when not connected. */
  path: string | null;
  last_path: string;
  label: string | null;
  volume_id: string;
  /** Its disk has no identity of its own. */
  weak: boolean;
  candidates: string[];
  games: number;
  bytes: number;
  last_scan_at: number | null;
}

export interface LocationStorage {
  root: StorageRoot;
  /** Unique among the locations. */
  label: string;
  games: number;
  games_bytes: number;
  /** Used by anything else on the disk; null when unknown. */
  other_bytes: number | null;
  /** The disk now, or as last seen. */
  disk: DiskSpace | null;
  /** Unix seconds when `disk` was seen; null when it is now. */
  disk_seen_at: number | null;
  /** Other locations on the same disk (S1). */
  shares_disk_with: string[];
  parts: PartSize[];
  /** Games not broken down until the next scan. */
  unmeasured: number;
  writable: boolean;
}

export interface GameStorage {
  id: string;
  title: string;
  system_id: string;
  root_id: string;
  rel_path: string;
  kind: 'folder' | 'file';
  bytes: number;
  parts: PartSize[];
  measured: boolean;
}

export interface SystemStorage {
  system_id: string;
  root_id: string;
  games: number;
  bytes: number;
  parts: PartSize[];
}

/** Two locations of one disk, from before the rule. */
export interface DiskNotice {
  volume_id: string;
  roots: string[];
}

export interface LocationRule {
  system_id: string;
  root_id: string;
}

/** Games of a system that are not where its rule says. */
export interface Misplaced {
  system_id: string;
  to: string;
  games: string[];
}

export interface StorageView {
  /** The main one first. */
  locations: LocationStorage[];
  games: GameStorage[];
  systems: SystemStorage[];
  notices: DiskNotice[];
  rules: LocationRule[];
  misplaced: Misplaced[];
  /** Connected locations whose disk has no Trash; absent when all do. */
  without_trash?: string[];
}

export interface ProblemFile {
  game_id: string;
  title: string;
  rel_path: string;
  size: number;
  /** Unix seconds. */
  since: number;
}

export interface LocationProblems {
  missing: ProblemFile[];
  changed: ProblemFile[];
}

export const MOVE_REFUSALS = [
  'taken',
  'changed',
  'missing',
  'offline',
  'read-only',
  'same-location',
  'halfway',
  'symlink',
  'too-big-fat32',
  'licence',
] as const;
export type MoveRefusalReason = (typeof MOVE_REFUSALS)[number];

export interface RefusedGame {
  game_id: string;
  title: string;
  reason: MoveRefusalReason;
  /** `taken`: what is there. */
  path?: string;
  /** `offline`, `read-only`: the location. */
  label?: string;
  /** `too-big-fat32`. */
  file?: string;
  /** `licence`. */
  files?: string[];
}

export interface MovedUnit {
  game_id: string;
  item: number;
  from_rel: string;
  to_rel: string;
  unit_from: string;
  unit_to: string;
  size: number;
}

export interface MovePreview {
  plan_id: number;
  to: string;
  /** One per location games leave. */
  legs: { from: string; games: MovedUnit[] }[];
  refused: RefusedGame[];
  /** Titles that move with a chosen game (they share its folder). */
  along: string[];
  bytes: number;
  free: number | null;
  /** What has to be free there: 0 on the same disk. */
  needed: number;
  enough: boolean;
  /** Systems whose `gamelist.xml` does not follow. */
  gamelist_systems: string[];
  /** Set when the apply asks for a confirmation (`LargeConfirm`). */
  large?: LargeTransferDetail;
}

export interface ReclaimItem {
  id: string;
  kind: 'old-update' | 'demo';
  root_id: string;
  game_id: string;
  title: string;
  system_id: string;
  files: string[];
  /** 0 for a file with another name on the disk. */
  bytes: number;
  /** A folder: goes to `_Duplicados` even with the Trash chosen. */
  folder: boolean;
  version: string | null;
  /** What stays: the newest update, or the full game. */
  kept: string;
  /** The licences in it: with any it stays where it is. */
  licences: string[];
}

/** A move, in the history. */
export interface MovedHistory {
  from: string;
  to: string;
  games: number;
}
