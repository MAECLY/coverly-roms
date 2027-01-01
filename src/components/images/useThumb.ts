import { useEffect, useState } from 'react';

import type { Media } from '@/ipc/types';
import { peekArtUrl, thumbKey } from '@/lib/artCache';
import { askThumb } from '@/lib/thumbs';

/** The address of a small picture: `undefined` while it loads, `null` when
 * it cannot be shown. */
export function useThumb(
  generation: number,
  entry: number,
  slot: Media,
): string | null | undefined {
  const key = thumbKey(generation, entry, slot);
  const cached = peekArtUrl(key);
  const [loaded, setLoaded] = useState<{
    key: string;
    url: string | null;
  } | null>(null);
  // Dropped from the cache (many others, or new art): asked again.
  const gone = !cached && loaded?.key === key && loaded.url !== null;
  useEffect(() => {
    if (cached) return;
    return askThumb(generation, entry, slot, (url) => setLoaded({ key, url }));
  }, [cached, gone, key, generation, entry, slot]);
  if (cached) return cached;
  return loaded?.key === key && loaded.url === null ? null : undefined;
}
