/**
 * The library's collections and the Vitrina's shelves (tanda 3.3 §8):
 * what Rust keeps, the sheet facts smart rules read, and the session's
 * «Mostrar ocultos». Who belongs to a collection is computed here, from
 * the open view, by `buildMembership` (Rust sends ids, never counts).
 */
import { useEffect, useRef } from 'react';
import { create } from 'zustand';

import { getBackend } from '@/ipc/backend';
import type {
  CollectionChange,
  CollectionRule,
  CollectionView,
  CollectionsView,
  GameFactsView,
  ShelfView,
} from '@/ipc/collectionTypes';
import { toBackendError, type BackendError } from '@/ipc/errors';
import type { LibraryView } from '@/ipc/types';
import { ruleMatches, subjectOf } from '@/lib/collectionRule';
import type { Game } from '@/lib/games';

interface CollectionsState {
  /** The library these belong to; `null` until loaded (folder mode). */
  library: string | null;
  collections: CollectionView[];
  shelves: ShelfView[];
  facts: Readonly<Record<string, GameFactsView>>;
  /** «Mostrar ocultos», for the session only (K7). */
  showHidden: boolean;
  /** Bumped on every change, for memos. */
  version: number;
  error: BackendError | null;
  /** Loads library `library`'s collections and facts (again). */
  load(library: string): Promise<void>;
  /** Facts again (after a sheet edit or a fill). */
  reloadFacts(): Promise<void>;
  /** Folder mode or a closed library. */
  reset(): void;
  /** Takes a change Rust answered; returns its undo id. */
  applyChange(change: CollectionChange): number;
  setView(view: CollectionsView): void;
  setShowHidden(on: boolean): void;
}

const EMPTY_FACTS: Readonly<Record<string, GameFactsView>> = Object.freeze({});

let loads = 0;

export const useCollectionsStore = create<CollectionsState>((set, get) => ({
  library: null,
  collections: [],
  shelves: [],
  facts: EMPTY_FACTS,
  showHidden: false,
  version: 0,
  error: null,
  async load(library) {
    loads += 1;
    const mine = loads;
    try {
      const backend = await getBackend();
      const [view, facts] = await Promise.all([
        backend.libraryCollections(),
        backend.libraryGameFacts().catch(() => EMPTY_FACTS),
      ]);
      if (mine !== loads) return;
      set((s) => ({
        library,
        collections: view.collections,
        shelves: view.shelves,
        facts,
        error: null,
        version: s.version + 1,
      }));
    } catch (e) {
      if (mine !== loads) return;
      set({ error: toBackendError(e) });
    }
  },
  async reloadFacts() {
    if (get().library === null) return;
    try {
      const facts = await (await getBackend()).libraryGameFacts();
      set((s) => ({ facts, version: s.version + 1 }));
    } catch {
      // Facts only feed smart rules; the last ones stay.
    }
  },
  reset() {
    loads += 1;
    set((s) => ({
      library: null,
      collections: [],
      shelves: [],
      facts: EMPTY_FACTS,
      showHidden: false,
      error: null,
      version: s.version + 1,
    }));
  },
  applyChange(change) {
    get().setView(change.view);
    return change.undo;
  },
  setView(view) {
    set((s) => ({
      collections: view.collections,
      shelves: view.shelves,
      version: s.version + 1,
    }));
  },
  setShowHidden(showHidden) {
    set({ showHidden });
  },
}));

/** Favoritos or Ocultos. */
export function systemCollection(
  collections: readonly CollectionView[],
  key: 'favorites' | 'hidden',
): CollectionView | undefined {
  return collections.find((c) => c.system_key === key);
}

/** Who is in what, over the open view (K7: a folded game is a member
 * when any of its revisions is). */
export interface Membership {
  /** Collection id → entry ids of every revision of its member games. */
  readonly members: ReadonlyMap<string, ReadonlySet<number>>;
  /** Collection id → member games, in the collection's order for manual
   * and system collections, library order for smart ones. */
  readonly games: ReadonlyMap<string, readonly Game[]>;
  /** Game ids in Ocultos / Favoritos. */
  readonly hiddenIds: ReadonlySet<string>;
  readonly favoriteIds: ReadonlySet<string>;
  /** Entry ids of hidden games (every revision). */
  readonly hiddenEntries: ReadonlySet<number>;
  /** Entry id → game id, for every entry of the view that has one. */
  readonly gameIdOf: ReadonlyMap<number, string>;
}

export const NO_MEMBERSHIP: Membership = {
  members: new Map(),
  games: new Map(),
  hiddenIds: new Set(),
  favoriteIds: new Set(),
  hiddenEntries: new Set(),
  gameIdOf: new Map(),
};

function revisionIds(g: Game): string[] {
  const out: string[] = [];
  for (const e of g.revisions.length > 0 ? g.revisions : [g.entry])
    if (e.game_id) out.push(e.game_id);
  return out;
}

/** The games rule `rule` takes: one whose revision matches is in (K7);
 * an unknown answer (an offline drive, a missing sheet) is not. */
export function ruleGames(
  rule: CollectionRule,
  games: readonly Game[],
  view: LibraryView,
  facts: Readonly<Record<string, GameFactsView>>,
  favoriteIds: ReadonlySet<string>,
): Game[] {
  return games.filter((g) =>
    (g.revisions.length > 0 ? g.revisions : [g.entry]).some(
      (e) =>
        ruleMatches(
          rule,
          subjectOf(
            e,
            e.game_id ? facts[e.game_id] : undefined,
            view,
            favoriteIds,
          ),
        ) === 'match',
    ),
  );
}

export function buildMembership(
  collections: readonly CollectionView[],
  view: LibraryView | null,
  games: readonly Game[],
  facts: Readonly<Record<string, GameFactsView>>,
): Membership {
  if (!view || collections.length === 0) return NO_MEMBERSHIP;
  const gameIdOf = new Map<number, string>();
  for (const e of view.entries) if (e.game_id) gameIdOf.set(e.id, e.game_id);
  const byGameId = new Map<string, Game>();
  for (const g of games) for (const id of revisionIds(g)) byGameId.set(id, g);
  const favoriteIds = new Set(
    systemCollection(collections, 'favorites')?.members ?? [],
  );
  const hiddenIds = new Set(
    systemCollection(collections, 'hidden')?.members ?? [],
  );
  const entryIdsOf = (g: Game): number[] =>
    (g.revisions.length > 0 ? g.revisions : [g.entry]).map((e) => e.id);
  const members = new Map<string, Set<number>>();
  const lists = new Map<string, Game[]>();
  for (const c of collections) {
    const set = new Set<number>();
    const list: Game[] = [];
    const add = (g: Game) => {
      if (set.has(g.entry.id)) return;
      for (const id of entryIdsOf(g)) set.add(id);
      list.push(g);
    };
    if (c.kind === 'smart') {
      if (c.rule)
        for (const g of ruleGames(c.rule, games, view, facts, favoriteIds))
          add(g);
    } else {
      for (const id of c.members ?? []) {
        const g = byGameId.get(id);
        if (g) add(g);
      }
    }
    members.set(c.id, set);
    lists.set(c.id, list);
  }
  const hiddenEntries = new Set<number>();
  for (const id of hiddenIds) {
    const g = byGameId.get(id);
    if (g) for (const e of entryIdsOf(g)) hiddenEntries.add(e);
  }
  return {
    members,
    games: lists,
    hiddenIds,
    favoriteIds,
    hiddenEntries,
    gameIdOf,
  };
}

/** Whether game `g` is in Ocultos (any revision, K7). */
export function isHiddenGame(m: Membership, g: Game): boolean {
  return m.hiddenEntries.has(g.entry.id);
}

/** Whether game `g` is in Favoritos (any revision). */
export function isFavoriteGame(m: Membership, g: Game): boolean {
  return revisionIds(g).some((id) => m.favoriteIds.has(id));
}

/** The game ids a change to `g` writes: every revision's. */
export function gameIdsOf(g: Game): string[] {
  return revisionIds(g);
}

/**
 * Keeps the store on the open library: loads its collections when a
 * library opens, its facts again on every new read, and empties it in
 * folder mode.
 */
export function useCollectionsSync(view: LibraryView | null): void {
  const library = view?.library?.id ?? null;
  const generation = view?.generation;
  const load = useCollectionsStore((s) => s.load);
  const reset = useCollectionsStore((s) => s.reset);
  const reloadFacts = useCollectionsStore((s) => s.reloadFacts);
  const loaded = useRef<string | null>(null);
  useEffect(() => {
    if (library === null) {
      if (loaded.current !== null) reset();
      loaded.current = null;
      return;
    }
    if (loaded.current !== library) {
      loaded.current = library;
      void load(library);
    } else {
      void reloadFacts();
    }
  }, [library, generation, load, reset, reloadFacts]);
}

/** How many games collection `c` shows: hidden ones left out unless
 * «Mostrar ocultos» (Ocultos always counts its own, §9.2). */
export function collectionCount(
  c: CollectionView,
  m: Membership,
  showHidden: boolean,
): number {
  const games = m.games.get(c.id) ?? [];
  if (showHidden || c.system_key === 'hidden') return games.length;
  return games.filter((g) => !m.hiddenEntries.has(g.entry.id)).length;
}

/** Sidebar order: Favoritos, Ocultos, then the rest by position. */
export function orderedCollections(
  collections: readonly CollectionView[],
): CollectionView[] {
  const rank = (c: CollectionView) =>
    c.system_key === 'favorites' ? 0 : c.system_key === 'hidden' ? 1 : 2;
  return [...collections].sort(
    (a, b) => rank(a) - rank(b) || a.position - b.position,
  );
}
