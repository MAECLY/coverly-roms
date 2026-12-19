/**
 * The open game's sheet (tanda B §7.2, §8): one sheet at a time, keyed by
 * `generation:id`. Loads and refreshes are numbered like the panel's
 * details: an answer that is not the latest, or for a game no longer
 * open, is dropped. Every edit answers the whole sheet again, which
 * replaces the one on screen when it is still that game's.
 */
import { create } from 'zustand';

import { getBackend } from '@/ipc/backend';
import { toBackendError, type BackendError } from '@/ipc/errors';
import type {
  FieldId,
  FieldValueView,
  GameIdKind,
  GameSheetView,
} from '@/ipc/types';

/** What the sheet is waiting for: a field (`field:qualifier`), an id
 * (`id:kind`) or a refresh. */
export type SheetBusy = `field:${string}` | `id:${GameIdKind}` | 'refresh';

interface SheetState {
  /** `generation:id` of the sheet asked for last. */
  key: string | null;
  sheet: GameSheetView | null;
  loading: boolean;
  busy: SheetBusy | null;
  /** The last load, refresh or edit that failed. */
  error: BackendError | null;
  load(generation: number, id: number): Promise<void>;
  /** «Actualizar desde las fuentes». */
  refresh(generation: number, id: number): Promise<void>;
  setField(
    generation: number,
    id: number,
    field: FieldId,
    qualifier: string,
    value: FieldValueView | null,
  ): Promise<boolean>;
  revertField(
    generation: number,
    id: number,
    field: FieldId,
    qualifier: string,
  ): Promise<boolean>;
  setExtId(
    generation: number,
    id: number,
    kind: GameIdKind,
    value: string | null,
  ): Promise<boolean>;
  revertExtId(
    generation: number,
    id: number,
    kind: GameIdKind,
  ): Promise<boolean>;
  clear(): void;
}

const keyOf = (generation: number, id: number) => `${generation}:${id}`;

let request = 0;

export const useSheetStore = create<SheetState>()((set, get) => {
  /** Runs one edit: the answer replaces the sheet of the same game. */
  async function write(
    generation: number,
    id: number,
    busy: SheetBusy,
    run: (b: Awaited<ReturnType<typeof getBackend>>) => Promise<GameSheetView>,
  ): Promise<boolean> {
    const key = keyOf(generation, id);
    set({ busy, error: null });
    try {
      const sheet = await run(await getBackend());
      if (get().key === key) set({ sheet, busy: null });
      return true;
    } catch (e) {
      if (get().key === key) set({ busy: null, error: toBackendError(e) });
      return false;
    }
  }

  return {
    key: null,
    sheet: null,
    loading: false,
    busy: null,
    error: null,
    async load(generation, id) {
      const key = keyOf(generation, id);
      const mine = ++request;
      const same = get().key === key;
      set({
        key,
        loading: true,
        error: null,
        ...(same ? {} : { sheet: null, busy: null }),
      });
      try {
        const sheet = await (
          await getBackend()
        ).gameSheet(generation, id, mine);
        if (sheet.request !== request || get().key !== key) return;
        set({ sheet, loading: false });
      } catch (e) {
        if (mine !== request || get().key !== key) return;
        set({ loading: false, error: toBackendError(e) });
      }
    },
    async refresh(generation, id) {
      const key = keyOf(generation, id);
      const mine = ++request;
      set({ busy: 'refresh', error: null });
      try {
        const sheet = await (
          await getBackend()
        ).refreshGameSheet(generation, id, mine);
        if (get().key !== key) return;
        // A refresh outlives a newer load of the same game: its answer is
        // the newer sheet.
        set({ sheet, busy: null });
      } catch (e) {
        if (get().key !== key) return;
        set({ busy: null, error: toBackendError(e) });
      }
    },
    setField: (generation, id, field, qualifier, value) =>
      write(generation, id, `field:${field}:${qualifier}`, (b) =>
        b.setGameField(generation, id, field, qualifier, value),
      ),
    revertField: (generation, id, field, qualifier) =>
      write(generation, id, `field:${field}:${qualifier}`, (b) =>
        b.revertGameField(generation, id, field, qualifier),
      ),
    setExtId: (generation, id, kind, value) =>
      write(generation, id, `id:${kind}`, (b) =>
        b.setGameExtId(generation, id, kind, value),
      ),
    revertExtId: (generation, id, kind) =>
      write(generation, id, `id:${kind}`, (b) =>
        b.revertGameExtId(generation, id, kind),
      ),
    clear: () =>
      set({ key: null, sheet: null, loading: false, busy: null, error: null }),
  };
});
