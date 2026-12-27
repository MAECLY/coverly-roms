/**
 * «Imágenes» in the browser mock: the present art of the open library, a
 * few of them there already, the rest from a source, a file of the user or
 * an unknown place, on several days. `?mockImages=<n>` gives the library
 * that many images of every shape (5000 with `?mockPick=addons-huge`).
 */
import { BackendError } from '../errors';
import type { LibraryImage, RemovedImage } from '../imageTypes';
import {
  MEDIA,
  type ArtImage,
  type EntryArtUpdate,
  type LibraryView,
  type Media,
  type UndoView,
} from '../types';
import { MEDIA_SIZES } from './mockGallery';

const SHOWN: readonly Media[] = [
  'cover',
  'logo',
  'background',
  'screenshot',
  'cover-wide',
  'icon',
];
const SOURCES = ['libretro', 'steamgriddb', 'steamgriddb', 'gametdb'];
const DAY = 86_400;

export function readMockImages(): number {
  try {
    return (
      Number(new URLSearchParams(window.location.search).get('mockImages')) || 0
    );
  } catch {
    return 0; // no window
  }
}

/** The library with `n` images, some gaps between them. */
export function seedImages(view: LibraryView, n: number): LibraryView {
  if (n === 0) return view;
  let left = n;
  return {
    ...view,
    profile: {
      ...view.profile,
      media: MEDIA.filter(
        (m) => view.profile.media.includes(m) || SHOWN.includes(m),
      ),
    },
    entries: view.entries.map((e) => {
      const art = { ...e.art };
      SHOWN.forEach((m, k) => {
        const has = left > 0 && (k === 0 || (e.id * 7 + k * 3) % 5 > 1);
        art[m] = has ? 'present' : 'missing';
        if (has) left -= 1;
      });
      return { ...e, art };
    }),
  };
}

export interface MockImagesHost {
  view(generation: number): LibraryView;
  now(): number;
  readArt(generation: number, id: number, media: Media): Promise<ArtImage>;
  remove(
    generation: number,
    id: number,
    media: Media,
  ): Promise<EntryArtUpdate[]>;
  undo(generation: number): Promise<UndoView>;
}

export function createMockImages(host: MockImagesHost) {
  let ticket = 0;
  let removed = false;
  const of = (view: LibraryView): LibraryImage[] => {
    const out: LibraryImage[] = [];
    for (const e of view.entries)
      MEDIA.forEach((slot, k) => {
        const mark = e.art[slot];
        if (mark !== 'present' && mark !== 'kept') return;
        const [width, height] = MEDIA_SIZES[slot];
        const file = {
          entry: e.id,
          slot,
          width,
          height,
          bytes: 60_000 + ((e.id * 977 + k * 5003) % 400_000),
          format: slot === 'logo' || slot === 'icon' ? 'png' : 'jpg',
        };
        const h = e.id * 5 + k * 3;
        if (h % 9 === 7) {
          // Half of them are older than Coverly; of the rest nobody knows.
          out.push({
            ...file,
            mine: false,
            ...(k % 2 ? {} : { before: true }),
          });
          return;
        }
        const added_at =
          Math.floor(host.now()) - (h % 4) * DAY - ((e.id * 37) % 300) * 60;
        const source =
          h % 11 === 5
            ? {}
            : { source: h % 7 === 3 ? 'upload' : SOURCES[h % 4]! };
        out.push({ ...file, mine: true, added_at, ...source });
      });
    return out;
  };
  return {
    async countLibraryImages(generation: number) {
      return of(host.view(generation)).filter((i) => i.mine).length;
    },
    async libraryImages(generation: number) {
      return of(host.view(generation));
    },
    async libraryImage(generation: number, id: number, media: Media) {
      const image = of(host.view(generation)).find(
        (i) => i.entry === id && i.slot === media,
      );
      if (!image) throw new BackendError('art-missing', media);
      return image;
    },
    libraryImageThumb: (generation: number, id: number, media: Media) =>
      host.readArt(generation, id, media),
    async removeLibraryImage(
      generation: number,
      id: number,
      media: Media,
    ): Promise<RemovedImage> {
      const entries = await host.remove(generation, id, media);
      ticket += 1;
      removed = true;
      return { entries, ticket, in_jobs: true };
    },
    async undoRemoveLibraryImage(generation: number, asked: number) {
      if (!removed || asked !== ticket)
        throw new BackendError('nothing-to-undo');
      const { entries } = await host.undo(generation);
      removed = false;
      return entries;
    },
  };
}
