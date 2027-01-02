/**
 * The library itself, as Inicio shows it (library spec §7.2, §8): its
 * roots and their state, the shelf, the last imports. Every change
 * answers the whole home, which replaces the old one; only the latest
 * load may change the state.
 */
import { create } from 'zustand';

import { getBackend, type Backend } from '@/ipc/backend';
import { toBackendError, type BackendError } from '@/ipc/errors';
import type { ImportAppliedView } from '@/ipc/libraryDTypes';
import type { LibraryHome, PathCheck, StructureUndo } from '@/ipc/types';

import { useDevicesStore } from './devicesStore';
import { useLibraryStore } from './libraryStore';

export type MyLibraryStatus = 'idle' | 'loading' | 'ready' | 'error';

interface MyLibraryState {
  home: LibraryHome | null;
  status: MyLibraryStatus;
  /** Why the database could not be read (`library-corrupt`…), or the last
   * refused change. */
  error: BackendError | null;
  /** System display names by id, for the shelf. */
  systemNames: Readonly<Record<string, string>>;
  load(): Promise<void>;
  create(name: string, layout: string, roots: string[]): Promise<boolean>;
  /** «Empiezo de cero» (A.2 D51): the system folders, then the library;
   * answers the structure job to undo, null when refused (in `error`). */
  createFresh(
    name: string,
    layout: string,
    location: string,
    systems: string[],
  ): Promise<string | null>;
  /** «Deshacer las carpetas creadas»: empty folders go, the rest stay. */
  undoStructure(job: string): Promise<StructureUndo | null>;
  addRoot(path: string): Promise<boolean>;
  /** Takes a location out, its games too (confirmed first); no file is
   * touched. */
  removeLocation(id: string): Promise<boolean>;
  /** What «Actualizar ruta» would check at `path` (throws its refusal;
   * nothing is written, library A.2 D48). */
  checkPath(id: string, path: string): Promise<PathCheck>;
  /** Points location `id` at `path` (after the check). */
  updatePath(id: string, path: string): Promise<boolean>;
  /** «Añadir ubicación…»: `location-matches` stays in `error` with the
   * offline location's name when the folder is one already known. */
  addLocation(path: string): Promise<boolean>;
  pick(id: string, path: string): Promise<boolean>;
  /** Opens a root in the library screen. */
  openRoot(id: string): Promise<void>;
  restore(name: string): Promise<boolean>;
  /** Applies the library import previewed as `token` (tanda D §8.6) and
   * loads the new home; throws its refusal. An open library is closed: its
   * view was of the database just set aside. */
  applyImport(token: string): Promise<ImportAppliedView>;
  /** «Deshacer» of this session's last import; throws its refusal. */
  undoImport(): Promise<void>;
  clearError(): void;
}

let seq = 0;

/** The library changed under its open view: back to Inicio. A plain folder
 * stays open. */
function closeLibraryView(): void {
  const open = useLibraryStore.getState();
  if (open.view?.library) open.close();
}

const initial = {
  home: null as LibraryHome | null,
  status: 'idle' as MyLibraryStatus,
  error: null as BackendError | null,
  systemNames: {} as Readonly<Record<string, string>>,
};

export const useMyLibraryStore = create<MyLibraryState>()((set, get) => {
  /** Runs a change that answers the home; a refusal stays in `error`
   * while the last home is kept. */
  async function change(
    run: (b: Backend) => Promise<LibraryHome>,
  ): Promise<boolean> {
    const mine = (seq += 1);
    try {
      const home = await run(await getBackend());
      if (mine !== seq) return true;
      set({ home, status: 'ready', error: null });
      return true;
    } catch (e) {
      if (mine === seq) set({ error: toBackendError(e) });
      return false;
    }
  }

  return {
    ...initial,
    async load() {
      const mine = (seq += 1);
      set({ status: get().home ? 'ready' : 'loading' });
      try {
        const backend = await getBackend();
        const home = await backend.libraryHome();
        if (mine !== seq) return;
        set({ home, status: 'ready', error: null });
        if (home.library && Object.keys(get().systemNames).length === 0) {
          const systems = await backend.listSystems().catch(() => []);
          set({
            systemNames: Object.fromEntries(
              (Array.isArray(systems) ? systems : []).map((s) => [
                s.id,
                s.name,
              ]),
            ),
          });
        }
      } catch (e) {
        if (mine !== seq) return;
        set({ status: 'error', error: toBackendError(e), home: null });
      }
    },
    async create(name, layout, roots) {
      const ok = await change((b) => b.createLibrary(name, layout, roots));
      if (ok) void get().load();
      return ok;
    },
    async createFresh(name, layout, location, systems) {
      let job: string | null = null;
      const ok = await change(async (b) => {
        const made = await b.createLibraryStructure(
          name,
          layout,
          location,
          systems,
        );
        job = made.job;
        return made.home;
      });
      if (ok) void get().load();
      return ok ? job : null;
    },
    async undoStructure(job) {
      try {
        const undone = await (await getBackend()).undoLibraryStructure(job);
        set({ error: null });
        return undone;
      } catch (e) {
        set({ error: toBackendError(e) });
        return null;
      }
    },
    addRoot: (path) => change((b) => b.addLibraryRoot(path)),
    removeLocation: (id) => change((b) => b.removeLibraryLocation(id, true)),
    checkPath: async (id, path) =>
      (await getBackend()).checkLocationPath(id, path),
    updatePath: (id, path) => change((b) => b.updateLocationPath(id, path)),
    addLocation: (path) => change((b) => b.addLibraryLocation(path)),
    pick: (id, path) => change((b) => b.pickLibraryRoot(id, path)),
    async openRoot(id) {
      const root = get().home?.roots.find((r) => r.id === id);
      if (!root) return;
      await useLibraryStore.getState().openRoot(id, root.path);
    },
    async restore(name) {
      const ok = await change((b) => b.restoreLibraryBackup(name));
      if (ok) void get().load();
      return ok;
    },
    async applyImport(token) {
      const done = await (await getBackend()).applyLibraryImport(token);
      closeLibraryView();
      // They are the ones of this library.
      void useDevicesStore.getState().load();
      await get().load();
      return done;
    },
    async undoImport() {
      const home = await (await getBackend()).undoLibraryImport();
      closeLibraryView();
      seq += 1;
      set({ home, status: 'ready', error: null });
      void useDevicesStore.getState().load();
      void get().load();
    },
    clearError: () => set({ error: null }),
  };
});

export function resetMyLibraryStore(): void {
  seq += 1;
  useMyLibraryStore.setState(initial);
}
