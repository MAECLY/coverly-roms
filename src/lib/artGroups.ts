import {
  BOX_MEDIA,
  LEGACY_MEDIA,
  MEDIA,
  type LibraryView,
  type Media,
} from '@/ipc/types';

/** The types listed first, on their own. */
export const MAIN_MEDIA: readonly Media[] = MEDIA.filter(
  (m) => !BOX_MEDIA.includes(m),
);

/** How many of the box, media and arcade types pass `test`. */
export const countBox = (test: (m: Media) => boolean) =>
  BOX_MEDIA.filter(test).length;

/** The types the filters, «Huecos de arte» and the reports count (N18): the
 * three every view knows, then the ones that are on in Ajustes › Arte and
 * that this layout stores, in display order. */
export function shownArtTypes(
  view: Pick<LibraryView, 'profile'>,
  active: readonly Media[],
): Media[] {
  const legacy = LEGACY_MEDIA as readonly Media[];
  return [
    ...legacy,
    ...MEDIA.filter(
      (m) =>
        !legacy.includes(m) &&
        active.includes(m) &&
        view.profile.media.includes(m),
    ),
  ];
}
