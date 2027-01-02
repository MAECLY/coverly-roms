/**
 * What the user said of what a device and the library do not agree on
 * (devices spec §9.2). It waits here while its list is open, and also when
 * the list is closed and opened again. When the list runs, what has its own
 * confirmation stays until it is done or changed.
 */
import { create } from 'zustand';

import type {
  BothAnswers,
  ConflictAnswer,
  ConflictKind,
  DeviceConflict,
} from '@/ipc/types';

export interface SaidOfKind {
  answer: ConflictAnswer;
  /** The games that were there when it was said: a newer one has none. */
  seen: ReadonlySet<string>;
}
export interface Said {
  kinds: Partial<Record<ConflictKind, SaidOfKind>>;
  /** Of one game, by its id. It counts more than the one of its kind. */
  games: Readonly<Record<string, ConflictAnswer>>;
}
export const NOTHING_SAID: Said = { kinds: {}, games: {} };

/** These have a confirmation of their own, later. */
export interface ToFollow {
  change: string[];
  remove: string[];
  pair: string[];
}
const pending = ({ games }: Said, answer: ConflictAnswer) =>
  Object.keys(games).filter((id) => games[id] === answer);
/** What is left of those after a list ran: each game has its own answer. */
export const leftToFollow = (said: Said): ToFollow => ({
  change: pending(said, 'put-back'),
  remove: pending(said, 'remove'),
  pair: pending(said, 'pair'),
});
export const followCount = (f: ToFollow): number =>
  f.change.length + f.remove.length + f.pair.length;

const FOLLOW: readonly (ConflictAnswer | undefined)[] = [
  'put-back',
  'remove',
  'pair',
];
export const isToFollow = (answer: ConflictAnswer | undefined): boolean =>
  FOLLOW.includes(answer);

/** What counts now for `c`. */
export function answerOf(said: Said, c: DeviceConflict): ConflictAnswer {
  const own = said.games[c.id];
  if (own && c.offers.includes(own)) return own;
  const all = said.kinds[c.conflict];
  return !own && all?.seen.has(c.id) && c.offers.includes(all.answer)
    ? all.answer
    : 'leave';
}

/** The ones that were answered and have a confirmation of their own. */
export function toFollow(
  said: Said,
  conflicts: readonly DeviceConflict[],
): ToFollow {
  const of = (answer: ConflictAnswer) =>
    conflicts.filter((c) => answerOf(said, c) === answer).map((c) => c.id);
  return { change: of('put-back'), remove: of('remove'), pair: of('pair') };
}

/** Answers that change nothing on either side, and are only stored. */
export const keptCount = (
  said: Said,
  conflicts: readonly DeviceConflict[],
): number =>
  conflicts.filter((c) =>
    ['keep-theirs', 'both', 'copy-again', 'stop-picking'].includes(
      answerOf(said, c),
    ),
  ).length;

/** The same, as the backend takes it. `shown`: what was on screen. */
export function answersFor(
  said: Said,
  shown: readonly DeviceConflict[],
): BothAnswers {
  const of_kind: BothAnswers['of_kind'] = {};
  const of_game: BothAnswers['of_game'] = { ...said.games };
  const kinds = Object.entries(said.kinds) as [ConflictKind, SaidOfKind][];
  for (const [kind, { answer }] of kinds) of_kind[kind] = answer;
  for (const c of shown) {
    const all = said.kinds[c.conflict];
    if (all && !all.seen.has(c.id)) of_game[c.id] ??= 'leave';
  }
  if (kinds.length === 0) return { of_kind, of_game, seen: null };
  const seen = new Set(shown.map((c) => c.id));
  // Before the first list, only what was said tells which ones they were.
  if (shown.length === 0)
    for (const [, all] of kinds) for (const id of all.seen) seen.add(id);
  return { of_kind, of_game, seen: [...seen] };
}

/** How many answers of `before` do not count in `now`. */
export function lostAnswers(
  said: Said,
  before: readonly DeviceConflict[],
  now: readonly DeviceConflict[],
): number {
  const left = new Map(now.map((c) => [c.id, c]));
  return before.filter((c) => {
    const answer = answerOf(said, c);
    if (answer === 'leave') return false;
    const after = left.get(c.id);
    return !after || answerOf(said, after) !== answer;
  }).length;
}

interface DeviceAnswersState {
  /** By device. */
  said: Readonly<Record<string, Said>>;
  /** Its list ran, and what is left to follow is of it. */
  after: Readonly<Record<string, boolean>>;
  /** The answers that the last list ran with. */
  before: Readonly<Record<string, Said>>;
  /** What counts for one game. */
  sayOf(id: string, game: string, answer: ConflictAnswer): void;
  /** The same for the games `seen` of a kind; null: for none of them. */
  sayOfKind(
    id: string,
    kind: ConflictKind,
    answer: ConflictAnswer | null,
    seen: ReadonlySet<string>,
  ): void;
  /** That game has no answer of its own any more. */
  unsay(id: string, game: string): void;
  /** The games that are gone take their answers with them. One that cannot
   * have its own any more has none: nobody said of it the one of its kind. */
  keepOnly(id: string, now: readonly DeviceConflict[]): void;
  /** Its list ran: what is left is what has its own confirmation. */
  ran(id: string, conflicts: readonly DeviceConflict[]): void;
  /** Nothing of it was brought: all that was said is said still. */
  notBrought(id: string): void;
  /** That was begun for `games`: nothing is left to follow of them. */
  followed(id: string, answer: ConflictAnswer, games: readonly string[]): void;
}

const INITIAL = {
  said: {} as Record<string, Said>,
  after: {} as Record<string, boolean>,
  before: {} as Record<string, Said>,
};

export const useDeviceAnswers = create<DeviceAnswersState>()((set, get) => {
  const change = (id: string, how: (said: Said) => Said) =>
    set((s) => ({
      said: { ...s.said, [id]: how(s.said[id] ?? NOTHING_SAID) },
    }));
  return {
    ...INITIAL,
    sayOf: (id, game, answer) =>
      change(id, (s) => ({ ...s, games: { ...s.games, [game]: answer } })),
    sayOfKind: (id, kind, answer, seen) =>
      change(id, (s) => {
        const { [kind]: _, ...kinds } = s.kinds;
        return {
          ...s,
          kinds: answer ? { ...kinds, [kind]: { answer, seen } } : kinds,
        };
      }),
    unsay: (id, game) =>
      change(id, (s) => {
        const { [game]: _, ...games } = s.games;
        return { ...s, games };
      }),
    keepOnly: (id, now) =>
      change(id, (s) => {
        const by = new Map(now.map((c) => [c.id, c]));
        const games: Record<string, ConflictAnswer> = {};
        for (const [game, answer] of Object.entries(s.games)) {
          const c = by.get(game);
          if (c?.offers.includes(answer)) games[game] = answer;
          else if (c && s.kinds[c.conflict]) games[game] = 'leave';
        }
        return { ...s, games };
      }),
    ran(id, conflicts) {
      const { said, after, before } = get();
      const mine = said[id] ?? NOTHING_SAID;
      const left = Object.fromEntries(
        conflicts
          .map((c) => [c.id, answerOf(mine, c)] as const)
          .filter(([, answer]) => isToFollow(answer)),
      );
      set({
        said: { ...said, [id]: { kinds: {}, games: left } },
        after: { ...after, [id]: true },
        before: {
          ...before,
          [id]: { ...mine, games: { ...mine.games, ...left } },
        },
      });
    },
    notBrought(id) {
      const mine = get().before[id];
      if (mine) change(id, () => mine);
    },
    followed: (id, answer, games) =>
      change(id, (s) => {
        const done = new Set(games);
        return {
          ...s,
          games: Object.fromEntries(
            Object.entries(s.games).filter(
              ([game, a]) => a !== answer || !done.has(game),
            ),
          ),
        };
      }),
  };
});

export function resetDeviceAnswers(): void {
  useDeviceAnswers.setState(INITIAL);
}
