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
  /**
   * Which copy of the anchor the view shows as active, when a game sits
   * in two sections (group by collection, K12): its index in the view's
   * entries. Views use it only while it still points at the anchor.
   */
  activeIndex: number | null;
  setActiveIndex(i: number | null): void;
}

/** The index of the anchor in `entries`: the active copy when it is
 * still the anchor, else the first copy (`firstIndex`), else -1. */
export function anchorIndex(
  entries: readonly { id: number }[],
  selectedId: number | null,
  firstIndex: ReadonlyMap<number, number>,
  activeIndex: number | null,
): number {
  if (selectedId === null) return -1;
  if (activeIndex !== null && entries[activeIndex]?.id === selectedId)
    return activeIndex;
  return firstIndex.get(selectedId) ?? -1;
}

/** id → its first index in `entries` (a game may appear twice, K12). */
export function firstIndexOf(
  entries: readonly { id: number }[],
): Map<number, number> {
  const m = new Map<number, number>();
  entries.forEach((e, i) => {
    if (!m.has(e.id)) m.set(e.id, i);
  });
  return m;
}

/** The DOM id of the entry at `index`: `entry-<id>` for its first copy,
 * `entry-<id>-at<index>` for a later one. */
export function entryDomId(
  id: number,
  index: number,
  firstIndex: ReadonlyMap<number, number>,
): string {
  const first = firstIndex.get(id);
  return first === undefined || first === index
    ? `entry-${id}`
    : `entry-${id}-at${index}`;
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
  activeIndex: null,
  setActiveIndex: (activeIndex) => set({ activeIndex }),
}));
