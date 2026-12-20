/**
 * A collection keeps its own sort (tanda 3.3 §9.4): opening it puts its
 * sort in the view; changing the sort while it is open saves it to the
 * collection; leaving it brings back the sort from before.
 */
import { useEffect, useRef } from 'react';

import { getBackend } from '@/ipc/backend';
import type {
  CollectionSortField,
  CollectionView,
} from '@/ipc/collectionTypes';
import type { Sort, SortKey } from '@/lib/sort';
import { fieldOfSortKey, sortKeyOfField } from '@/lib/sort';

import { useCollectionsStore } from './collectionsStore';
import { useViewStore } from './viewStore';

export const COLLECTION_SORT_KEYS: readonly CollectionSortField[] = [
  'name',
  'system',
  'year',
  'added',
  'last-played',
  'manual',
];

/** The sort keys a collection offers: «Manual» only for manual ones. */
export function collectionSortKeys(c: CollectionView): SortKey[] {
  return COLLECTION_SORT_KEYS.filter(
    (k) => k !== 'manual' || c.kind === 'manual',
  ).map(sortKeyOfField);
}

/** Saves `sort` as collection `id`'s, quietly (no toast, no undo). */
export async function saveCollectionSort(id: string, sort: Sort) {
  const field = fieldOfSortKey(sort.key);
  if (field === null) return;
  try {
    const change = await (
      await getBackend()
    ).updateCollection(id, { sort: { field, dir: sort.dir } });
    useCollectionsStore.getState().applyChange(change);
  } catch {
    // The view keeps the sort; the collection keeps its old one.
  }
}

export function useCollectionSortSync(): void {
  const scope = useViewStore((s) => s.scope);
  const sort = useViewStore((s) => s.sort);
  const collections = useCollectionsStore((s) => s.collections);
  const id = scope.kind === 'collection' ? scope.id : null;
  const before = useRef<Sort | null>(null);
  const applied = useRef<string | null>(null);

  // Entering or leaving a collection.
  useEffect(() => {
    const st = useViewStore.getState();
    if (id === null) {
      if (applied.current !== null && before.current)
        st.setSort(before.current);
      applied.current = null;
      before.current = null;
      return;
    }
    const c = useCollectionsStore
      .getState()
      .collections.find((x) => x.id === id);
    if (!c) return;
    if (applied.current === null) before.current = st.sort;
    applied.current = id;
    const field =
      c.sort.field === 'manual' && c.kind !== 'manual' ? 'name' : c.sort.field;
    st.setSort({ key: sortKeyOfField(field), dir: c.sort.dir });
    // Only the scope moves this; the collection list changing does not.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id, collections.length > 0]);

  // A sort chosen while the collection is open is saved to it (not the
  // one in place on the render that opened it).
  const seen = useRef<{ id: string | null; sort: Sort } | null>(null);
  useEffect(() => {
    const last = seen.current;
    seen.current = { id, sort };
    if (!last || last.id !== id || last.sort === sort) return;
    if (id === null || applied.current !== id) return;
    const c = collections.find((x) => x.id === id);
    const field = fieldOfSortKey(sort.key);
    if (!c || field === null) return;
    if (field === 'manual' && c.kind !== 'manual') return;
    if (c.sort.field === field && c.sort.dir === sort.dir) return;
    void saveCollectionSort(id, sort);
  }, [id, sort, collections]);
}
