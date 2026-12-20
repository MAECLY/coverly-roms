/**
 * The library's free tags (tanda C §7.2): the list Rust keeps and the
 * changes the sheet, the selection bar and the tag manager make. Every
 * change takes Rust's answer, refreshes the facts filters and rules read,
 * and hands back the undo id (`0` when nothing changed) for the toast
 * (`useTagActions`).
 */
import { useEffect, useRef } from 'react';
import { create } from 'zustand';

import { getBackend } from '@/ipc/backend';
import { toBackendError, type BackendError } from '@/ipc/errors';
import type { TagChange, TagView } from '@/ipc/playerTypes';

import { useCollectionsStore } from './collectionsStore';

interface TagsState {
  /** By name, as Rust sorts them. */
  tags: TagView[];
  byId: ReadonlyMap<string, TagView>;
  error: BackendError | null;
  /** The tags of the open library (again). */
  load(): Promise<void>;
  /** Folder mode or a closed library. */
  reset(): void;
  create(name: string): Promise<TagChange>;
  rename(id: string, name: string): Promise<TagChange>;
  remove(id: string): Promise<TagChange>;
  /** Adds tags by name and removes tags by id on every game. */
  tagGames(
    games: string[],
    add: string[],
    remove: string[],
  ): Promise<TagChange>;
  undo(undo: number): Promise<void>;
  /** «Gestionar etiquetas…» is open. */
  managerOpen: boolean;
  openManager(): void;
  closeManager(): void;
}

const NO_TAGS: ReadonlyMap<string, TagView> = new Map();

function index(tags: readonly TagView[]): ReadonlyMap<string, TagView> {
  return new Map(tags.map((t) => [t.id, t]));
}

let loads = 0;

export const useTagsStore = create<TagsState>((set) => {
  const take = (tags: TagView[]) =>
    set({ tags, byId: index(tags), error: null });
  const changed = async (change: TagChange) => {
    take(change.tags);
    await useCollectionsStore.getState().reloadFacts();
    return change;
  };
  return {
    tags: [],
    byId: NO_TAGS,
    error: null,
    managerOpen: false,
    openManager: () => set({ managerOpen: true }),
    closeManager: () => set({ managerOpen: false }),
    async load() {
      loads += 1;
      const mine = loads;
      try {
        const tags = await (await getBackend()).libraryTags();
        if (mine === loads) take(tags);
      } catch (e) {
        if (mine === loads) set({ error: toBackendError(e) });
      }
    },
    reset() {
      loads += 1;
      set({ tags: [], byId: NO_TAGS, error: null, managerOpen: false });
    },
    async create(name) {
      return changed(await (await getBackend()).createTag(name));
    },
    async rename(id, name) {
      return changed(await (await getBackend()).renameTag(id, name));
    },
    async remove(id) {
      return changed(await (await getBackend()).deleteTag(id));
    },
    async tagGames(games, add, remove) {
      return changed(await (await getBackend()).tagGames(games, add, remove));
    },
    async undo(undo) {
      const tags = await (await getBackend()).undoTagChange(undo);
      take(tags);
      await useCollectionsStore.getState().reloadFacts();
    },
  };
});

/** Keeps the tags on the open library: loads them when a library opens,
 * empties them in folder mode. */
export function useTagsSync(library: string | null): void {
  const load = useTagsStore((s) => s.load);
  const reset = useTagsStore((s) => s.reset);
  const loaded = useRef<string | null>(null);
  useEffect(() => {
    if (library === null) {
      if (loaded.current !== null) reset();
      loaded.current = null;
      return;
    }
    if (loaded.current !== library) {
      loaded.current = library;
      void load();
    }
  }, [library, load, reset]);
}
