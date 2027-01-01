import { useEffect, useRef, useState, useSyncExternalStore } from 'react';

import { useReducedMotion } from '@/lib/useReducedMotion';

import { show, type FillStage, type Shown } from './seatQueue';

/** The scene moves at most once in this time, however fast the work goes. */
export const STEP_MS = 400;

function onVisibility(cb: () => void): () => void {
  document.addEventListener('visibilitychange', cb);
  return () => document.removeEventListener('visibilitychange', cb);
}

/** Whether the window is hidden or minimised. */
const useHidden = (): boolean =>
  useSyncExternalStore(
    onVisibility,
    () => document.hidden,
    () => false,
  );

/** What the scene of `stage` draws now. It follows the events, never the
 * other way round: the numbers beside it change on each one. `stopped`: the
 * work is paused or over. A hidden window draws nothing until it is back. */
export function useStage(
  stage: FillStage,
  stopped: boolean,
): { shown: Shown; still: boolean } {
  const reduced = useReducedMotion();
  const hidden = useHidden();
  const still = stopped || reduced || hidden;
  const [shown, setShown] = useState(() => show(null, stage, true));
  const last = useRef(Number.NEGATIVE_INFINITY);
  useEffect(() => {
    if (hidden) return;
    const step = () => {
      last.current = performance.now();
      setShown((prev) => show(prev, stage, still));
    };
    const wait = stopped ? 0 : last.current + STEP_MS - performance.now();
    const id = window.setTimeout(step, Math.max(0, wait));
    return () => window.clearTimeout(id);
  }, [stage, still, stopped, hidden]);
  return { shown, still };
}
