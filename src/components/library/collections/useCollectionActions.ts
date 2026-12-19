/**
 * Collection changes from the interface (tanda 3.3 §9.6): each calls
 * Rust, takes the answer into the store and says what happened in a
 * toast with «Deshacer». Failures toast their error message.
 */
import { useCallback, useMemo } from 'react';

import { toast } from '@/components/ui/toaster';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import type {
  CollectionChange,
  CollectionPatch,
  CollectionRule,
  CollectionView,
} from '@/ipc/collectionTypes';
import { errorKey, toBackendError } from '@/ipc/errors';
import type { Game } from '@/lib/games';
import {
  gameIdsOf,
  systemCollection,
  useCollectionsStore,
  type Membership,
} from '@/stores/collectionsStore';

export const COLLECTION_TOAST_MS = 10_000;

/** The interface name of collection `c` (system ones are named here). */
export function collectionName(
  c: Pick<CollectionView, 'name' | 'system_key'>,
  t: (key: string) => string,
): string {
  if (c.system_key === 'favorites') return t('collections.favorites');
  if (c.system_key === 'hidden') return t('collections.hidden');
  return c.name;
}

export interface CollectionActions {
  /** Adds `games` (their representative revision) to collection `id`. */
  add(id: string, games: readonly Game[]): Promise<boolean>;
  /** Takes `games` (every revision) out of collection `id`. */
  remove(id: string, games: readonly Game[]): Promise<boolean>;
  /** Favoritos on when any of `games` is not in it, off otherwise. */
  toggleFavorite(
    games: readonly Game[],
    membership: Membership,
  ): Promise<boolean>;
  toggleHidden(
    games: readonly Game[],
    membership: Membership,
  ): Promise<boolean>;
  create(req: {
    name: string;
    kind: 'manual' | 'smart';
    rule?: CollectionRule;
    icon?: string;
    color?: string;
    games?: readonly Game[];
  }): Promise<CollectionView | null>;
  /** `text`, when given, is the toast (with «Deshacer»). */
  update(id: string, patch: CollectionPatch, text?: string): Promise<boolean>;
  remove_collection(c: CollectionView): Promise<boolean>;
  order(id: string, gameIds: string[]): Promise<boolean>;
  orderAll(ids: string[]): Promise<boolean>;
  convert(id: string, games: readonly Game[]): Promise<boolean>;
  /** Runs any change with the toast (for shelves, imports). */
  run(
    op: () => Promise<CollectionChange>,
    text?: string,
  ): Promise<CollectionChange | null>;
}

function firstIds(games: readonly Game[]): string[] {
  return games.flatMap((g) => (g.entry.game_id ? [g.entry.game_id] : []));
}

export function useCollectionActions(): CollectionActions {
  const t = useT();
  const applyChange = useCollectionsStore((s) => s.applyChange);
  const setView = useCollectionsStore((s) => s.setView);

  const fail = useCallback(
    (e: unknown) => {
      const err = toBackendError(e);
      toast.error(t(errorKey(err.code), { detail: err.detail ?? '' }));
    },
    [t],
  );

  const run = useCallback(
    async (
      op: () => Promise<CollectionChange>,
      text?: string,
    ): Promise<CollectionChange | null> => {
      try {
        const change = await op();
        const undo = applyChange(change);
        if (text) {
          toast(text, {
            duration: COLLECTION_TOAST_MS,
            ...(undo > 0
              ? {
                  action: {
                    label: t('collections.undo'),
                    onClick: () => {
                      void (async () => {
                        try {
                          const view = await (
                            await getBackend()
                          ).undoCollectionChange(undo);
                          setView(view);
                          toast(t('collections.undone'));
                        } catch (e) {
                          fail(e);
                        }
                      })();
                    },
                  },
                }
              : {}),
          });
        }
        return change;
      } catch (e) {
        fail(e);
        return null;
      }
    },
    [applyChange, setView, t, fail],
  );

  const nameOf = useCallback(
    (id: string) => {
      const c = useCollectionsStore
        .getState()
        .collections.find((x) => x.id === id);
      return c ? collectionName(c, t) : '';
    },
    [t],
  );

  return useMemo<CollectionActions>(() => {
    const backend = () => getBackend();
    const counted = (key: string, n: number, name: string) =>
      n === 1 ? t(`${key}One`, { name }) : t(key, { count: n, name });
    const add = async (id: string, games: readonly Game[]) => {
      const ids = firstIds(games);
      if (ids.length === 0) return false;
      const done = await run(
        async () => (await backend()).setCollectionMembers(id, ids, []),
        counted('collections.added', games.length, nameOf(id)),
      );
      return done !== null;
    };
    const remove = async (id: string, games: readonly Game[]) => {
      const ids = games.flatMap(gameIdsOf);
      if (ids.length === 0) return false;
      const done = await run(
        async () => (await backend()).setCollectionMembers(id, [], ids),
        counted('collections.removed', games.length, nameOf(id)),
      );
      return done !== null;
    };
    const systemToggle = async (
      key: 'favorites' | 'hidden',
      games: readonly Game[],
      inIt: (g: Game) => boolean,
    ) => {
      const c = systemCollection(
        useCollectionsStore.getState().collections,
        key,
      );
      if (!c) return false;
      return games.every(inIt)
        ? remove(c.id, games)
        : add(
            c.id,
            games.filter((g) => !inIt(g)),
          );
    };
    return {
      add,
      remove,
      toggleFavorite: (games, m) =>
        systemToggle('favorites', games, (g) =>
          gameIdsOf(g).some((id) => m.favoriteIds.has(id)),
        ),
      toggleHidden: (games, m) =>
        systemToggle('hidden', games, (g) => m.hiddenEntries.has(g.entry.id)),
      async create(req) {
        const games = req.games ? firstIds(req.games) : undefined;
        const change = await run(
          async () =>
            (await backend()).createCollection({
              name: req.name,
              kind: req.kind,
              ...(req.rule ? { rule: req.rule } : {}),
              ...(req.icon ? { icon: req.icon } : {}),
              ...(req.color ? { color: req.color } : {}),
              ...(games ? { games } : {}),
            }),
          t('collections.created', { name: req.name.trim() }),
        );
        if (!change) return null;
        const name = req.name.trim().normalize('NFC').toLowerCase();
        return (
          change.view.collections.find(
            (c) =>
              c.kind !== 'system' &&
              c.name.normalize('NFC').toLowerCase() === name,
          ) ?? null
        );
      },
      async update(id, patch, text) {
        const done = await run(
          async () => (await backend()).updateCollection(id, patch),
          text,
        );
        return done !== null;
      },
      async remove_collection(c) {
        const done = await run(
          async () => (await backend()).deleteCollection(c.id),
          t('collections.deleted', { name: collectionName(c, t) }),
        );
        return done !== null;
      },
      async order(id, gameIds) {
        return (
          (await run(async () =>
            (await backend()).orderCollection(id, gameIds),
          )) !== null
        );
      },
      async orderAll(ids) {
        return (
          (await run(async () => (await backend()).orderCollections(ids))) !==
          null
        );
      },
      async convert(id, games) {
        const done = await run(
          async () => (await backend()).convertCollection(id, firstIds(games)),
          t('collections.convert'),
        );
        return done !== null;
      },
      run,
    };
  }, [run, nameOf, t]);
}
