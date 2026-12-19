import type { CollectionView } from '@/ipc/collectionTypes';

/** The interface name of collection `c` (system ones are named here). */
export function collectionName(
  c: Pick<CollectionView, 'name' | 'system_key'>,
  t: (key: string) => string,
): string {
  if (c.system_key === 'favorites') return t('collections.favorites');
  if (c.system_key === 'hidden') return t('collections.hidden');
  return c.name;
}

/** The views where a game can sit in two sections (K12). */
export const COLLECTION_GROUP_VIEWS: ReadonlySet<string> = new Set([
  'covers',
  'details',
  'shelves',
]);
