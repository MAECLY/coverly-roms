/**
 * Manual collection order helpers (tanda 3.3 §9.4): the member id each
 * shown game stands for, and the new member list after a move.
 */
import type { CollectionView } from '@/ipc/collectionTypes';

import type { Game } from './games';

/** The member id `g` stands for in `c` (one of its revisions'). */
export function memberIdOf(
  g: Game,
  members: ReadonlySet<string>,
): string | undefined {
  for (const e of g.revisions.length > 0 ? g.revisions : [g.entry])
    if (e.game_id && members.has(e.game_id)) return e.game_id;
  return undefined;
}

/**
 * `c`'s members with the games of entries `moving` placed before (or
 * after) the game of entry `target`, keeping the rest in order. Members
 * with no game on screen (an offline drive) keep their places at the end.
 */
export function moveMembers(
  c: CollectionView,
  list: readonly Game[],
  moving: ReadonlySet<number>,
  target: number,
  after: boolean,
): string[] | null {
  const members = new Set(c.members ?? []);
  const isMoving = (g: Game) =>
    (g.revisions.length > 0 ? g.revisions : [g.entry]).some((e) =>
      moving.has(e.id),
    );
  const isTarget = (g: Game) =>
    (g.revisions.length > 0 ? g.revisions : [g.entry]).some(
      (e) => e.id === target,
    );
  const moved = list.filter(isMoving);
  const rest = list.filter((g) => !isMoving(g));
  const at = rest.findIndex(isTarget);
  if (moved.length === 0 || at < 0) return null;
  const next = [
    ...rest.slice(0, at + (after ? 1 : 0)),
    ...moved,
    ...rest.slice(at + (after ? 1 : 0)),
  ];
  const ids = next.flatMap((g) => {
    const id = memberIdOf(g, members);
    return id ? [id] : [];
  });
  const shown = new Set(ids);
  return [...ids, ...(c.members ?? []).filter((id) => !shown.has(id))];
}

/** `c`'s members with the games of `moving` one step up or down. */
export function stepMembers(
  c: CollectionView,
  list: readonly Game[],
  moving: ReadonlySet<number>,
  dir: -1 | 1,
): string[] | null {
  const idx = list
    .map((g, i) =>
      (g.revisions.length > 0 ? g.revisions : [g.entry]).some((e) =>
        moving.has(e.id),
      )
        ? i
        : -1,
    )
    .filter((i) => i >= 0);
  if (idx.length === 0) return null;
  const edge = dir < 0 ? idx[0]! - 1 : idx[idx.length - 1]! + 1;
  const neighbour = list[edge];
  if (!neighbour) return null;
  return moveMembers(c, list, moving, neighbour.entry.id, dir > 0);
}
