import { BOX_MEDIA, MEDIA, type Media } from '@/ipc/types';

/** The types listed first, on their own. */
export const MAIN_MEDIA: readonly Media[] = MEDIA.filter(
  (m) => !BOX_MEDIA.includes(m),
);

/** How many of the box, media and arcade types pass `test`. */
export const countBox = (test: (m: Media) => boolean) =>
  BOX_MEDIA.filter(test).length;
