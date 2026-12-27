/**
 * «Imágenes»: whether the screen is open, what it shows and how, and the
 * images of the library as the backend lists them. The list belongs to one
 * generation; `refresh` reads it again when art changed elsewhere.
 */
import { create } from 'zustand';

import { getBackend } from '@/ipc/backend';
import { toBackendError, type BackendError } from '@/ipc/errors';
import type { LibraryImage } from '@/ipc/imageTypes';

import {
  NO_FILTERS,
  imageKey,
  type ImageFilters,
  type ImageGroup,
} from '@/lib/images';

import { useLibraryStore } from './libraryStore';

export type ImagesTab = 'wall' | 'games';
export const MIN_SIZE = 80;
export const MAX_SIZE = 260;

interface ImagesStore {
  open: boolean;
  tab: ImagesTab;
  filters: ImageFilters;
  group: ImageGroup;
  /** Height of a row of the wall, in px. */
  size: number;
  generation: number | null;
  images: readonly LibraryImage[];
  /** The first list of this generation has not come yet. */
  loading: boolean;
  error: BackendError | null;
  /** How many the user added, before the list is read. */
  count: number | null;
  /** The image in the viewer (`entry:slot`). */
  viewing: string | null;
  setOpen(open: boolean): void;
  setTab(tab: ImagesTab): void;
  setFilters(patch: Partial<ImageFilters>): void;
  setGroup(group: ImageGroup): void;
  setSize(size: number): void;
  view(key: string | null): void;
  /** Reads the number for the sidebar. */
  loadCount(generation: number): Promise<void>;
  refresh(generation: number): Promise<void>;
  /** Removes an image, and the viewer goes on to `next` with it; answers
   * what brings it back. */
  remove(
    generation: number,
    image: LibraryImage,
    next: string | null,
  ): Promise<number>;
  recover(
    generation: number,
    image: LibraryImage,
    ticket: number,
  ): Promise<void>;
  reset(): void;
}

const initial = {
  open: false,
  tab: 'wall' as ImagesTab,
  filters: { ...NO_FILTERS, scope: 'mine' as const },
  group: 'day' as ImageGroup,
  size: 150,
  generation: null,
  images: [],
  loading: false,
  error: null,
  count: null,
  viewing: null,
};

export const useImagesStore = create<ImagesStore>((set, get) => {
  let asked = 0;
  const without = (image: LibraryImage) => {
    const key = imageKey(image.entry, image.slot);
    return get().images.filter((i) => imageKey(i.entry, i.slot) !== key);
  };
  const setImages = (images: readonly LibraryImage[]) =>
    set({ images, count: images.filter((i) => i.mine).length });
  return {
    ...initial,
    setOpen: (open) => set(open ? { open } : { open, viewing: null }),
    setTab: (tab) => set({ tab }),
    setFilters: (patch) => set({ filters: { ...get().filters, ...patch } }),
    setGroup: (group) => set({ group }),
    setSize: (size) => set({ size }),
    view: (viewing) => set({ viewing }),
    async loadCount(generation) {
      try {
        const count = await (await getBackend()).countLibraryImages(generation);
        if (useLibraryStore.getState().view?.generation === generation)
          set({ count });
      } catch {
        // The entry goes without its number.
      }
    },
    async refresh(generation) {
      const mine = ++asked;
      if (get().generation !== generation)
        set({ generation, images: [], loading: true, error: null });
      try {
        const images = await (await getBackend()).libraryImages(generation);
        if (mine !== asked) return;
        set({ loading: false, error: null });
        setImages(images);
      } catch (e) {
        if (mine === asked) set({ loading: false, error: toBackendError(e) });
      }
    },
    async remove(generation, image, next) {
      const b = await getBackend();
      const { entries, ticket } = await b.removeLibraryImage(
        generation,
        image.entry,
        image.slot,
      );
      // A list asked for before the removal would bring it back.
      asked += 1;
      if (get().viewing !== null) set({ viewing: next });
      setImages(without(image));
      useLibraryStore.getState().applyArtUpdates(generation, entries);
      return ticket;
    },
    async recover(generation, image, ticket) {
      const b = await getBackend();
      const entries = await b.undoRemoveLibraryImage(generation, ticket);
      asked += 1;
      setImages([...without(image), image]);
      useLibraryStore.getState().applyArtUpdates(generation, entries);
    },
    reset: () => {
      asked += 1;
      set(initial);
    },
  };
});
