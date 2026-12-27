import type { Ending } from '@/ipc/types';

import type { Shown } from './seatQueue';
import { SHELF_Y } from './stageArt';
import { WorkStage } from './WorkStage';

/** 3:4, the Slot, standing on the shelf. */
const SLOT = { w: 30, h: 40, step: 38, y: SHELF_Y - 41 } as const;
/** Where the place in turn stands: under the reading line in a search, and
 * to the right in a write, which has more to show behind it. */
const TURN_X = { gather: 165, apply: 262 } as const;
const LINE_X = TURN_X.gather + SLOT.w / 2;
/** A cover that was found shows above its slot: it is not in yet. */
const PEEK = -12;
/** The frame without the empty band over the shelf. */
const VIEW = { y: 14, h: 90 } as const;
/** The slots alone: once it is over nothing falls from above. */
const LOW_VIEW = { y: 54, h: 50 } as const;

export interface SeatStageProps {
  shown: Shown;
  /** Nothing moves: paused, hidden or reduced motion. */
  still: boolean;
  /** Only the slots, without the band the covers fall through. */
  low?: boolean;
  /** What the drawing shows, read by assistive tech in place of the art. */
  label: string;
}

function Slot({ waits = false }: { waits?: boolean }) {
  return (
    <rect
      className={`ws-slot${waits ? ' is-wait' : ''}`}
      width={SLOT.w}
      height={SLOT.h}
      rx="2"
    />
  );
}

function Cover({ tab = false }: { tab?: boolean }) {
  return (
    <>
      <rect className="ws-cover" width={SLOT.w} height={SLOT.h} rx="2" />
      <path className="ws-lines" d="M7 27h16M7 32h10" />
      {tab && <path className="ws-now" d="M17 0h11a2 2 0 0 1 2 2v11z" />}
    </>
  );
}

/** One place that is over. `moves`: it has just ended. */
function Place({ ending, moves }: { ending: Ending; moves: boolean }) {
  switch (ending) {
    case 'found':
    case 'found-partly':
      return (
        <>
          <Slot />
          <g transform={`translate(0 ${PEEK})`}>
            <g className={moves ? 'ws-peek' : undefined}>
              <Cover />
            </g>
          </g>
          {ending === 'found-partly' && (
            <g>
              <circle className="ws-dot" cx="26" cy="-9" r="8" />
              <text className="ws-q is-small" x="26" y="-5">
                ?
              </text>
            </g>
          )}
        </>
      );
    case 'not-searched':
      return (
        <>
          <Slot />
          <text className="ws-q" x="15" y="26">
            ?
          </text>
        </>
      );
    case 'filled':
    case 'replaced':
    case 'kept':
      return (
        <>
          <Slot />
          <g className={moves ? 'ws-seat' : undefined}>
            <Cover tab={ending !== 'kept'} />
          </g>
        </>
      );
    case 'no-art':
    case 'failed':
      return (
        <>
          <Slot />
          <path className="ws-alert" d="M15 13v9M15 28v.01" />
        </>
      );
    case 'nothing':
      return <Slot />;
  }
}

function Belt({ shown }: { shown: Shown }) {
  const { of, seats, at, fresh, waiting } = shown;
  const turn = waiting > 0 ? at : at - 1;
  const x = TURN_X[of.phase] - turn * SLOT.step;
  return (
    <g className="ws-belt" style={{ transform: `translateX(${x}px)` }}>
      {seats.map(({ id, ending }) => (
        <g
          key={id}
          data-seat={ending}
          transform={`translate(${id * SLOT.step} ${SLOT.y})`}
        >
          <Place ending={ending} moves={id >= at - fresh} />
        </g>
      ))}
      {Array.from({ length: waiting }, (_, i) => (
        <g
          key={at + i}
          data-seat="waiting"
          transform={`translate(${(at + i) * SLOT.step} ${SLOT.y})`}
        >
          <Slot waits={of.phase === 'gather'} />
        </g>
      ))}
    </g>
  );
}

/** With nothing to do there are only empty slots. */
const EMPTY = Array.from({ length: 9 }, (_, i) => 13 + i * SLOT.step);

/**
 * The scene of a fill (integration status spec §6). In a search each game
 * passes under the reading line and shows its cover above the slot when
 * there is one. In a write a cover drops into its slot once it is written.
 * A piece moves when something is over, never when it begins, so nothing
 * drawn here is taken back later.
 */
export function SeatStage({
  shown,
  still,
  low = false,
  label,
}: SeatStageProps) {
  const nothing = shown.seats.length === 0 && shown.waiting === 0;
  return (
    <WorkStage label={label} view={low ? LOW_VIEW : VIEW} still={still}>
      {nothing ? (
        EMPTY.map((x) => (
          <g key={x} transform={`translate(${x} ${SLOT.y})`}>
            <Slot />
          </g>
        ))
      ) : (
        <Belt shown={shown} />
      )}
      {shown.of.phase === 'gather' && !nothing && (
        <line
          className="ws-reading"
          x1={LINE_X}
          x2={LINE_X}
          y1="17"
          y2={SLOT.y + PEEK - 4}
        />
      )}
    </WorkStage>
  );
}
