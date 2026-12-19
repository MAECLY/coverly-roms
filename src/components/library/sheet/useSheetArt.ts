import { useEffect, useState } from 'react';

import { useArtUrl } from '@/hooks/useArtUrl';
import type { EntryView, Media } from '@/ipc/types';
import { loadKeptArtUrl } from '@/lib/artCache';
import { artMark } from '@/lib/artMarks';

/**
 * One slot's image for the full sheet: the layout's file while the drive
 * is connected, else the copy the library keeps (tanda B §6.6), so an
 * away game still shows its hero, logo and cover. Null while loading or
 * when there is none.
 */
export function useSheetArt(
  generation: number,
  entry: EntryView,
  media: Media,
  {
    away,
    kept,
    still,
  }: {
    away: boolean;
    /** The library holds this slot's bytes. */
    kept: boolean;
    still: boolean;
  },
): string | null {
  const mark = artMark(entry, media);
  const onDisk = !away && (mark === 'present' || mark === 'kept');
  const layout = useArtUrl(generation, entry.id, media, onDisk, still);
  const fromLibrary = !onDisk && kept;
  const key = `${generation}:${entry.id}:${media}`;
  const [loaded, setLoaded] = useState<{
    key: string;
    url: string | null;
  } | null>(null);
  useEffect(() => {
    if (!fromLibrary) return;
    let alive = true;
    loadKeptArtUrl(generation, entry.id, media).then(
      (url) => alive && setLoaded({ key, url }),
      () => alive && setLoaded({ key, url: null }),
    );
    return () => {
      alive = false;
    };
  }, [fromLibrary, generation, entry.id, media, key]);
  if (onDisk) return layout;
  return fromLibrary && loaded?.key === key ? loaded.url : null;
}
