import type { PlayFactsView } from '@/ipc/playerTypes';
import type { EntryView } from '@/ipc/types';

export type DateBucket = 'week' | 'month' | 'year' | 'older';
export const DATE_BUCKETS: readonly DateBucket[] = [
  'week',
  'month',
  'year',
  'older',
];

/**
 * What the sidebar shows: one folder subtree, one system, one date bucket,
 * the add-ons without their game (addon views D13), or all.
 */
export type Scope =
  | { kind: 'all' }
  | { kind: 'orphans' }
  | { kind: 'system'; system: number }
  /** A folder subtree; `location` pins it to one library location (the
   * same folder on two drives is two folders, library A.2 F21). */
  | { kind: 'folder'; path: string; location?: number }
  /** One library location (library A.2 D46). */
  | { kind: 'location'; location: number }
  | { kind: 'date'; bucket: DateBucket }
  /** One collection (tanda 3.3); its members come from `members`. */
  | { kind: 'collection'; id: string }
  /** «Añadidos recientemente»: first seen in the last 30 days (K6). */
  | { kind: 'recent' }
  /** «Seguir jugando» (tanda C C18): played, not completed. */
  | { kind: 'continue' };

/** «Añadidos recientemente» reaches this far back (K6). */
export const RECENT_DAYS = 30;

/** A collection's members: entry ids of every revision of its games. */
export type MembersOf = (id: string) => ReadonlySet<number> | undefined;

const DAY = 86_400;

export function dateBucket(mtime: number, now: number): DateBucket {
  const age = now - mtime;
  if (age < 7 * DAY) return 'week';
  if (age < 30 * DAY) return 'month';
  if (age < 365 * DAY) return 'year';
  return 'older';
}

/** Whether «Seguir jugando» holds a game: played at some time, not
 * completed (C18). */
export function continuePlaying(play: PlayFactsView | undefined): boolean {
  return play?.last_played !== undefined && play.status !== 'completed';
}

export function inScope(
  e: EntryView,
  scope: Scope,
  now: number,
  members?: MembersOf,
  playOf?: (e: EntryView) => PlayFactsView | undefined,
): boolean {
  switch (scope.kind) {
    case 'all':
      return true;
    case 'orphans':
      return e.orphan !== undefined;
    case 'system':
      return e.system === scope.system;
    case 'folder':
      if (scope.location !== undefined && (e.location ?? 0) !== scope.location)
        return false;
      return (
        scope.path === '' ||
        e.dir === scope.path ||
        e.dir.startsWith(`${scope.path}/`)
      );
    case 'location':
      return (e.location ?? 0) === scope.location;
    case 'date':
      return dateBucket(e.mtime, now) === scope.bucket;
    case 'collection':
      return members?.(scope.id)?.has(e.id) ?? false;
    case 'recent':
      return e.added !== undefined && e.added >= now - RECENT_DAYS * DAY;
    case 'continue':
      return continuePlaying(playOf?.(e));
  }
}

const ALL: Scope = Object.freeze({ kind: 'all' });

/**
 * The scope actually shown: «Complementos sin juego base» falls back to
 * all once the library has no orphan left (D13); every other scope is
 * kept as it is.
 */
export function resolveScope(scope: Scope, orphans: number): Scope {
  return scope.kind === 'orphans' && orphans === 0 ? ALL : scope;
}

export function sameScope(a: Scope, b: Scope): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}
