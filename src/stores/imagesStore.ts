/**
 * «Imágenes»: whether the screen is open, what it shows and how, and the
 * images of the library as the backend lists them. The list belongs to one
 * generation; `refresh` reads it again when art changed elsewhere.
 */
import { create } from 'zustand';

import { getBackend } from '@/ipc/backend';
import { toBackendError, type BackendError } from '@/ipc/errors';
import type { LibraryImage, RemovedImage } from '@/ipc/imageTypes';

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
  /** The image or gap the Tab key reaches (`entry:slot`); it outlives the
   * list, which the full sheet of a game takes the place of. */
  current: string | null;
  /** The focus is to go back to `current`. */
  focusAsked: boolean;
  /** The ids of the systems `filters.system` counts in. */
  systems: readonly string[];
  setOpen(open: boolean): void;
  setTab(tab: ImagesTab): void;
  setFilters(patch: Partial<ImageFilters>): void;
  setGroup(group: ImageGroup): void;
  setSize(size: number): void;
  view(key: string | null): void;
  setCurrent(key: string): void;
  /** What covered the screen, or was beside it, was closed. */
  askFocus(): void;
  focusGiven(): void;
  /** The systems of the library as it is read now: the filter goes on with
   * its own, or goes when that one is not there. */
  setSystems(ids: readonly string[]): void;
  /** Reads the number for the sidebar. */
  loadCount(generation: number): Promise<void>;
  refresh(generation: number): Promise<void>;
  /** Removes an image, and a viewer still on it goes on to `next`; answers
   * what brings it back. */
  remove(
    generation: number,
    image: LibraryImage,
    next: string | null,
  ): Promise<RemovedImage>;
  /** Brings it back to the library as it is read now, also when it was
   * another reading (`generation`) it was removed from. */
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
  current: null,
  focusAsked: false,
  systems: [],
};

export const useImagesStore = create<ImagesStore>((set, get) => {
  let asked = 0;
  let counted = 0;
  const without = (image: LibraryImage) => {
    const key = imageKey(image.entry, image.slot);
    return get().images.filter((i) => imageKey(i.entry, i.slot) !== key);
  };
  const setImages = (images: readonly LibraryImage[]) => {
    counted += 1;
    set({ images, count: images.filter((i) => i.mine).length });
  };
  /** Shows a change at once, when the list it is of is the one here. */
  const change = (generation: number, images: () => LibraryImage[]) => {
    if (get().generation !== generation || get().loading) return;
    // A list asked for before the change would take it back.
    asked += 1;
    setImages(images());
  };
  return {
    ...initial,
    setOpen: (open) =>
      set(open ? { open } : { open, viewing: null, focusAsked: false }),
    setTab: (tab) => set({ tab }),
    setFilters: (patch) => set({ filters: { ...get().filters, ...patch } }),
    setGroup: (group) => set({ group }),
    setSize: (size) => set({ size }),
    view: (viewing) => set({ viewing }),
    setCurrent: (current) => set({ current }),
    askFocus: () => set({ focusAsked: true }),
    focusGiven: () => set({ focusAsked: false }),
    setSystems(ids) {
      const { systems, filters } = get();
      if (
        ids.length === systems.length &&
        ids.every((s, i) => s === systems[i])
      )
        return;
      const at =
        filters.system === null
          ? -1
          : ids.indexOf(systems[filters.system] ?? '');
      set({
        systems: ids,
        filters: { ...filters, system: at < 0 ? null : at },
      });
    },
    async loadCount(generation) {
      const mine = ++counted;
      try {
        const count = await (await getBackend()).countLibraryImages(generation);
        if (mine === counted) set({ count });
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
      const removed = await b.removeLibraryImage(
        generation,
        image.entry,
        image.slot,
      );
      if (get().viewing === imageKey(image.entry, image.slot))
        set({ viewing: next });
      change(generation, () => without(image));
      useLibraryStore.getState().applyArtUpdates(generation, removed.entries);
      return removed;
    },
    async recover(generation, image, ticket) {
      const b = await getBackend();
      const now = useLibraryStore.getState().view?.generation ?? generation;
      const entries = await b.undoRemoveLibraryImage(now, ticket);
      if (now === generation)
        change(generation, () => [...without(image), image]);
      useLibraryStore.getState().applyArtUpdates(now, entries);
    },
    reset: () => {
      asked += 1;
      counted += 1;
      set(initial);
    },
  };
});

/** With «Imágenes» open, sends the focus back to where it was in it. */
export function focusImages(): boolean {
  const { open, askFocus } = useImagesStore.getState();
  if (open) askFocus();
  return open;
}
