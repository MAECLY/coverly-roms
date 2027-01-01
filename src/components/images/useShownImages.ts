import { useContext, useMemo } from 'react';

import { LocaleContext } from '@/i18n/core';
import type { LibraryImage } from '@/ipc/imageTypes';
import type { EntryView, LibraryView } from '@/ipc/types';
import {
  filterImages,
  gameRows,
  groupImages,
  withGames,
  type ImageFilters,
  type ImageGroup,
} from '@/lib/images';
import { titleWithoutRegions } from '@/lib/tileLabel';
import { useImagesStore, type ImagesTab } from '@/stores/imagesStore';

/** Keeps the last answer: the header, the body and the status bar ask for
 * the same thing. */
function last<A extends readonly unknown[], R>(f: (...args: A) => R) {
  let was: { args: A; out: R } | null = null;
  return (...args: A): R => {
    if (!was || args.some((a, i) => a !== was!.args[i]))
      was = { args, out: f(...args) };
    return was.out;
  };
}

const known = last(
  (images: readonly LibraryImage[], entries: readonly EntryView[]) => {
    const all = withGames(images, entries, (e) => titleWithoutRegions(e.name));
    return { all, byKey: new Map(all.map((i) => [i.key, i])) };
  },
);
const collatorOf = last(
  (locale: string) =>
    new Intl.Collator(locale, { numeric: true, sensitivity: 'base' }),
);
const shownOf = last(
  (
    images: readonly LibraryImage[],
    entries: readonly EntryView[],
    filters: ImageFilters,
    tab: ImagesTab,
    group: ImageGroup,
    locale: string,
  ) => {
    const { all, byKey } = known(images, entries);
    const shown = filterImages(all, filters);
    const collator = collatorOf(locale);
    const games = gameRows(shown, collator);
    const groups = groupImages(
      shown,
      tab === 'wall' ? group : 'game',
      collator,
    );
    return {
      all,
      byKey,
      shown,
      games,
      groups,
      /** In the order they are seen: the viewer steps through it. */
      inOrder: groups.flatMap((g) => g.images),
    };
  },
);

/** The images on screen, from the list of the store and the library. */
export function useShownImages(view: LibraryView) {
  const locale = useContext(LocaleContext);
  const images = useImagesStore((s) => s.images);
  const filters = useImagesStore((s) => s.filters);
  const tab = useImagesStore((s) => s.tab);
  const group = useImagesStore((s) => s.group);
  return useMemo(
    () => shownOf(images, view.entries, filters, tab, group, locale),
    [images, view.entries, filters, tab, group, locale],
  );
}
