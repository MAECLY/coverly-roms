/**
 * «Almacenamiento» (storage spec §7): what each location, system and game
 * takes, with the filter, the order and the games picked. Changes answer
 * the whole view, which replaces the old one; only the latest answer may.
 */
import { create } from 'zustand';

import { getBackend, type Backend } from '@/ipc/backend';
import { toBackendError, type BackendError } from '@/ipc/errors';
import type { StorageView } from '@/ipc/types';
import {
  DEFAULT_STORAGE_SORT,
  nextSort,
  type StorageSort,
  type StorageSortKey,
} from '@/lib/storage';

import { useLibraryStore } from './libraryStore';

export type StorageStatus = 'idle' | 'loading' | 'ready' | 'none' | 'error';

interface StorageState {
  view: StorageView | null;
  /** `none`: there is no library yet. */
  status: StorageStatus;
  /** Why it could not be read, or the last refused change. */
  error: BackendError | null;
  query: string;
  system: string | null;
  location: string | null;
  sort: StorageSort;
  /** Ids of the games picked; they outlive a filter. */
  selected: ReadonlySet<string>;
  /** Something the open library shows changed here. */
  changed: boolean;
  load(): Promise<void>;
  setMain(id: string): Promise<boolean>;
  setRule(system: string, id: string): Promise<boolean>;
  clearRule(system: string): Promise<boolean>;
  dismissNotice(volumeId: string): Promise<boolean>;
  setQuery(query: string): void;
  setSystem(id: string | null): void;
  setLocation(id: string | null): void;
  sortBy(key: StorageSortKey): void;
  pick(ids: Iterable<string>, on: boolean): void;
  clearPicked(): void;
  /** The open library is out of date: it is read again on the way back. */
  markChanged(): void;
  /** Reads the open library again when something of it changed. */
  leave(): Promise<void>;
  clearError(): void;
}

const INITIAL = {
  view: null as StorageView | null,
  status: 'idle' as StorageStatus,
  error: null as BackendError | null,
  query: '',
  system: null as string | null,
  location: null as string | null,
  sort: DEFAULT_STORAGE_SORT,
  selected: new Set<string>() as ReadonlySet<string>,
  changed: false,
};

let seq = 0;

export const useStorageStore = create<StorageState>()((set, get) => {
  /** Shows `view`; picks and filters of what is gone are dropped. */
  function show(view: StorageView) {
    const s = get();
    const games = new Set(view.games.map((g) => g.id));
    const roots = new Set(view.locations.map((l) => l.root.id));
    const systems = new Set(view.games.map((g) => g.system_id));
    set({
      view,
      status: 'ready',
      error: null,
      selected: new Set([...s.selected].filter((id) => games.has(id))),
      location: s.location && roots.has(s.location) ? s.location : null,
      system: s.system && systems.has(s.system) ? s.system : null,
    });
  }

  async function change(
    run: (b: Backend) => Promise<StorageView>,
  ): Promise<boolean> {
    const mine = (seq += 1);
    try {
      const view = await run(await getBackend());
      if (mine === seq) show(view);
      return true;
    } catch (e) {
      if (mine === seq) set({ error: toBackendError(e) });
      return false;
    }
  }

  return {
    ...INITIAL,
    async load() {
      const mine = (seq += 1);
      if (!get().view) set({ status: 'loading' });
      try {
        const b = await getBackend();
        const home = await b.libraryHome();
        if (mine !== seq) return;
        if (!home.library) {
          set({ ...INITIAL, status: 'none' });
          return;
        }
        const view = await b.libraryStorage();
        if (mine === seq) show(view);
      } catch (e) {
        if (mine === seq) set({ status: 'error', error: toBackendError(e) });
      }
    },
    async setMain(id) {
      const ok = await change((b) => b.setMainLocation(id));
      if (ok) set({ changed: true });
      return ok;
    },
    setRule: (system, id) => change((b) => b.setLocationRule(system, id)),
    clearRule: (system) => change((b) => b.clearLocationRule(system)),
    dismissNotice: (volumeId) => change((b) => b.dismissDiskNotice(volumeId)),
    setQuery: (query) => set({ query }),
    setSystem: (system) => set({ system }),
    setLocation: (location) => set({ location }),
    sortBy: (key) => set((s) => ({ sort: nextSort(s.sort, key) })),
    pick: (ids, on) =>
      set((s) => {
        const selected = new Set(s.selected);
        for (const id of ids) {
          if (on) selected.add(id);
          else selected.delete(id);
        }
        return { selected };
      }),
    clearPicked: () => set({ selected: new Set() }),
    markChanged: () => set({ changed: true }),
    async leave() {
      const { changed } = get();
      set({ changed: false, error: null });
      const open = useLibraryStore.getState();
      if (changed && open.view?.library)
        await open.openRoot('', open.view.root);
    },
    clearError: () => set({ error: null }),
  };
});

export function resetStorageStore(): void {
  seq += 1;
  useStorageStore.setState({ ...INITIAL, selected: new Set() });
}
