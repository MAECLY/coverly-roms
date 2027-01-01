import { useEffect, useRef } from 'react';

import type { LibraryView } from '@/ipc/types';
import { SETTLE_MS, placesOf } from '@/lib/images';

import { useImagesStore } from './imagesStore';

/** Keeps the number of «Imágenes» in the sidebar: read with the library,
 * and again when its art changes or a drive comes or goes. Open, the
 * screen counts its own list. */
export function useImagesCount(view: LibraryView | null): void {
  const open = useImagesStore((s) => s.open);
  const counted = useRef<number | null>(null);
  const generation = view?.generation;
  const entries = view?.entries;
  const places = view && placesOf(view);
  useEffect(() => {
    if (generation === undefined || open) return;
    const timer = setTimeout(
      () => void useImagesStore.getState().loadCount(generation),
      counted.current === generation ? SETTLE_MS : 0,
    );
    counted.current = generation;
    return () => clearTimeout(timer);
  }, [generation, entries, places, open]);
}
