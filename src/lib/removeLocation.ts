import { getBackend } from '@/ipc/backend';

/** How many collections lose games with location `id`; null when it cannot
 * be read. */
export async function collectionsOf(id: string): Promise<number | null> {
  try {
    return await (await getBackend()).locationCollectionCount(id);
  } catch {
    return null;
  }
}
