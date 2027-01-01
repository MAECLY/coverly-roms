import { useEffect, type RefObject } from 'react';

import { useImagesStore } from '@/stores/imagesStore';

/** Gives the focus to the screen itself: what had it is not there. */
export const focusScreen = () =>
  document.querySelector<HTMLElement>('.images')?.focus();

/**
 * Serves `askFocus`: scrolls to the current image or gap and leaves its key
 * in `wantedRef`, for the list to focus once it is drawn. `ready`: the list
 * has its rows.
 */
export function useFocusBack(
  ready: boolean,
  rowOf: (key: string) => number | undefined,
  scrollTo: (row: number) => void,
  wantedRef: RefObject<string | null>,
): void {
  const asked = useImagesStore((s) => s.focusAsked);
  useEffect(() => {
    if (!asked || !ready) return;
    const { current, focusGiven } = useImagesStore.getState();
    const row = current === null ? undefined : rowOf(current);
    if (row === undefined) focusScreen();
    else {
      wantedRef.current = current;
      scrollTo(row);
    }
    focusGiven();
  });
}
