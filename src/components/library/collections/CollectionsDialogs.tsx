import type { JSX } from 'react';

import { useCollectionsUiStore } from '@/stores/collectionsUiStore';

import { CollectionDialog } from './CollectionDialog';

/** The one collection dialog open now, whoever opened it (§9). */
export function CollectionsDialogs(): JSX.Element | null {
  const dialog = useCollectionsUiStore((s) => s.dialog);
  const close = useCollectionsUiStore((s) => s.close);
  if (!dialog) return null;
  switch (dialog.kind) {
    case 'create':
      return (
        <CollectionDialog
          mode="create"
          {...(dialog.games ? { games: dialog.games } : {})}
          onClose={close}
        />
      );
    case 'rename':
    case 'style':
      return (
        <CollectionDialog
          mode={dialog.kind}
          collection={dialog.collection}
          onClose={close}
        />
      );
    default:
      return null;
  }
}
