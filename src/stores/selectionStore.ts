import { create } from 'zustand';

const NONE: ReadonlySet<number> = new Set();

interface SelectionState {
  /** The anchor: the game the panel shows. */
  selectedId: number | null;
  /** Every selected game (tanda 3.3 K17); holds `selectedId` when set. */
  selected: ReadonlySet<number>;
  /** One game: the anchor alone. */
  select(id: number | null): void;
  /** ⌘/Ctrl-click: in or out of the selection; the anchor moves there. */
  toggle(id: number): void;
  /** Shift-click: from the anchor to `id` along `ordered`. */
  extendTo(id: number, ordered: readonly number[]): void;
  /** ⌘/Ctrl-A: every visible game, the anchor kept when among them. */
  selectAll(ids: readonly number[]): void;
  /** Back to the anchor alone. */
  clear(): void;
}

export const useSelectionStore = create<SelectionState>()((set, get) => ({
  selectedId: null,
  selected: NONE,
  select: (selectedId) =>
    set({
      selectedId,
      selected: selectedId === null ? NONE : new Set([selectedId]),
    }),
  toggle(id) {
    const next = new Set(get().selected);
    if (next.has(id)) {
      next.delete(id);
      const anchor =
        get().selectedId === id ? ([...next].at(-1) ?? null) : get().selectedId;
      set({ selected: next, selectedId: anchor });
    } else {
      next.add(id);
      set({ selected: next, selectedId: id });
    }
  },
  extendTo(id, ordered) {
    const anchor = get().selectedId;
    const from = anchor === null ? -1 : ordered.indexOf(anchor);
    const to = ordered.indexOf(id);
    if (from < 0 || to < 0) {
      get().select(id);
      return;
    }
    const [a, b] = from <= to ? [from, to] : [to, from];
    set({ selected: new Set(ordered.slice(a, b + 1)) });
  },
  selectAll(ids) {
    const anchor = get().selectedId;
    set({
      selected: new Set(ids),
      selectedId:
        anchor !== null && ids.includes(anchor) ? anchor : (ids[0] ?? null),
    });
  },
  clear() {
    const anchor = get().selectedId;
    set({ selected: anchor === null ? NONE : new Set([anchor]) });
  },
}));
