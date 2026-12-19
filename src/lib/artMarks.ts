import type { ArtMark, EntryView, Media } from '@/ipc/types';

/** The mark of `media` on `entry`; a slot the wire left out (a new slot
 * the layout lacks, with nothing kept) is `unsupported`. */
export function artMark(entry: Pick<EntryView, 'art'>, media: Media): ArtMark {
  return entry.art[media] ?? 'unsupported';
}
