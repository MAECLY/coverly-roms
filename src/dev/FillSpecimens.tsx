import { useEffect, useState } from 'react';

import { FillScene } from '@/components/fill/FillScene';
import { stageAfter, type FillStage } from '@/components/progress/seatQueue';
import type { Ending, JobProgressEvent, Phase, Tally } from '@/ipc/types';

const NONE: Tally = {
  found: 0,
  not_searched: 0,
  filled: 0,
  replaced: 0,
  no_art: 0,
  failed: 0,
};
const SEARCH: Ending[] = [
  'found',
  'found',
  'nothing',
  'found-partly',
  'found',
  'not-searched',
];
const WRITE: Ending[] = ['filled', 'filled', 'filled', 'failed', 'filled'];
const FIELD: Partial<Record<Ending, keyof Tally>> = {
  found: 'found',
  'found-partly': 'found',
  'not-searched': 'not_searched',
  filled: 'filled',
  failed: 'failed',
};

/** An invented fill: `done` of `total` games, ending as `cycle` says. */
function at(
  phase: Phase,
  cycle: Ending[],
  done: number,
  total: number,
  prev: FillStage | null = null,
  more: Partial<JobProgressEvent> = {},
): FillStage {
  const tally = { ...NONE };
  const all = Array.from({ length: done }, (_, i) => cycle[i % cycle.length]!);
  for (const e of all) {
    const k = FIELD[e];
    if (k) tally[k] += 1;
  }
  const landed = all.slice(prev && prev.done < done ? prev.done : 0).slice(-32);
  const label = `Quarry ${done + 1}`;
  const base = { job: 1, phase, done, total, label, tally, landed };
  return stageAfter(prev, { ...base, ...more })!;
}

function Running({
  phase,
  cycle,
  every,
}: {
  phase: Phase;
  cycle: Ending[];
  every: number;
}) {
  const [stage, setStage] = useState(() => at(phase, cycle, 0, 158));
  useEffect(() => {
    const id = window.setInterval(
      () =>
        setStage((s) =>
          at(phase, cycle, s.done >= s.total ? 0 : s.done + 1, s.total, s),
        ),
      every,
    );
    return () => window.clearInterval(id);
  }, [phase, cycle, every]);
  return <FillScene stage={stage} stopped={false} />;
}

/** Every state of the scene of a fill, side by side. */
export function FillSpecimens() {
  const down = { troubles: [{ source: 'libretro', kind: 'not-responding' }] };
  return (
    <div className="grid gap-6 md:grid-cols-2">
      <Running phase="gather" cycle={SEARCH} every={60} />
      <Running phase="apply" cycle={WRITE} every={430} />
      <FillScene
        stage={at(
          'gather',
          ['not-searched'],
          40,
          158,
          null,
          down as Partial<JobProgressEvent>,
        )}
        stopped={false}
      />
      <FillScene stage={at('apply', WRITE, 18, 48)} stopped />
      <FillScene
        stage={{ ...at('apply', WRITE, 0, 1), total: 0 }}
        stopped
        over
      />
    </div>
  );
}
