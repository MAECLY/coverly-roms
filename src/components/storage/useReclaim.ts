import { useEffect, useState } from 'react';

import { getBackend } from '@/ipc/backend';
import type { ReclaimItem, StorageView } from '@/ipc/types';

/** Old updates and demos to set aside (S28), again after every change of
 * `view`; null while they are looked for. */
export function useReclaim(view: StorageView): readonly ReclaimItem[] | null {
  const [items, setItems] = useState<readonly ReclaimItem[] | null>(null);
  useEffect(() => {
    let live = true;
    void getBackend()
      .then((b) => b.reclaimSuggestions())
      .then(
        (found) => live && setItems(found),
        // Nothing to offer is the safe reading of a failure: the storage
        // view itself shows why the library cannot be read.
        () => live && setItems([]),
      );
    return () => {
      live = false;
    };
  }, [view]);
  return items;
}
