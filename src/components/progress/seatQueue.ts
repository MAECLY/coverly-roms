/** What the scene of a fill shows, kept apart from the component so that it
 * can be tried without a browser. */
import type {
  Ending,
  JobProgressEvent,
  Phase,
  SourceTrouble,
  Tally,
} from '@/ipc/types';

import { FLY_CAP } from './stageQueue';

/** The endings kept: those that stand on the shelf, and one more. */
export const TRAIL = 12;
/** Slots drawn before the one in turn, and after it. */
const BEHIND = 11;
const AHEAD = 6;
/** The most places the belt moves at once: many games may end between two
 * moves, and it shows the last ones. */
const STRIDE = 4;

/** Where a fill is, with the last endings it told. It outlives the run, so
 * a paused or finished fill keeps its last picture. */
export interface FillStage {
  job: number;
  phase: Phase;
  done: number;
  total: number;
  label: string;
  tally: Tally;
  troubles: SourceTrouble[];
  trail: Ending[];
}

/** `prev` once `e` is heard. Two events in one render lose no ending. */
export function stageAfter(
  prev: FillStage | null,
  e: JobProgressEvent,
): FillStage | null {
  const mine = prev?.job === e.job ? prev : null;
  // Before the first game, and while a source is waited for.
  if (e.asking !== undefined || e.total === 0) return mine;
  const goesOn = mine !== null && mine.phase === e.phase && e.done >= mine.done;
  return {
    job: e.job,
    phase: e.phase,
    done: e.done,
    total: e.total,
    label: e.label,
    tally: e.tally,
    troubles: e.troubles ?? [],
    trail: [...(goesOn ? mine.trail : []), ...(e.landed ?? [])].slice(-TRAIL),
  };
}

/** One place that is over. */
export interface Seat {
  id: number;
  ending: Ending;
}

/** What is drawn: a snapshot of a {@link FillStage}. */
export interface Shown {
  of: FillStage;
  seats: Seat[];
  /** The place in turn: the next one to be told. */
  at: number;
  /** The last places, those that move now. */
  fresh: number;
  /** Places drawn after the one in turn, it included. */
  waiting: number;
}

/** The picture of `stage` after `prev`. `still`: nothing moves. */
export function show(
  prev: Shown | null,
  stage: FillStage,
  still: boolean,
): Shown {
  if (prev?.of === stage) return prev;
  const waiting = Math.min(AHEAD, Math.max(0, stage.total - stage.done));
  const goesOn =
    prev !== null &&
    prev.of.job === stage.job &&
    prev.of.phase === stage.phase &&
    stage.done >= prev.of.done;
  if (!goesOn) {
    const seats = stage.trail
      .slice(-BEHIND)
      .map((ending, id) => ({ id, ending }));
    return { of: stage, seats, at: seats.length, fresh: 0, waiting };
  }
  const n = Math.min(stage.done - prev.of.done, stage.trail.length, STRIDE);
  const next = n > 0 ? stage.trail.slice(-n) : [];
  const seats = [
    ...prev.seats,
    ...next.map((ending, i) => ({ id: prev.at + i, ending })),
  ];
  return {
    of: stage,
    seats: seats.slice(-BEHIND),
    at: prev.at + n,
    fresh: still ? 0 : Math.min(n, FLY_CAP),
    waiting,
  };
}
