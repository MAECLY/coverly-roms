import type { JSX } from 'react';

import { useCollectionsUiStore } from '@/stores/collectionsUiStore';

import type { LibraryView } from '@/ipc/types';
import type { Game } from '@/lib/games';

import { CollectionDialog } from './CollectionDialog';
import { RuleEditor } from './RuleEditor';

/** The one collection dialog open now, whoever opened it (§9). */
export function CollectionsDialogs({
  view,
  games,
}: {
  view: LibraryView;
  /** Every game of the library, hidden ones too. */
  games: readonly Game[];
}): JSX.Element | null {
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
    case 'rules':
      return (
        <RuleEditor
          {...(dialog.collection ? { collection: dialog.collection } : {})}
          {...(dialog.rule ? { rule: dialog.rule } : {})}
          {...(dialog.dropped ? { dropped: dialog.dropped } : {})}
          view={view}
          games={games}
          onClose={close}
        />
      );
    default:
      return null;
  }
}
