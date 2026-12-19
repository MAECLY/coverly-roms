import { Plus, Sparkles } from 'lucide-react';
import type { JSX } from 'react';

import { Button } from '@/components/ui/button';
import { useT } from '@/i18n/useT';
import type { CollectionView } from '@/ipc/collectionTypes';
import { sameScope, type Scope } from '@/lib/scope';
import {
  collectionCount,
  orderedCollections,
  type Membership,
} from '@/stores/collectionsStore';
import { useCollectionsUiStore } from '@/stores/collectionsUiStore';

import { CollectionRow } from './CollectionRow';

export interface CollectionListProps {
  collections: readonly CollectionView[];
  membership: Membership;
  showHidden: boolean;
  scope: Scope;
  onChoose(scope: Scope): void;
}

function rows(
  list: readonly CollectionView[],
  { membership, showHidden, scope, onChoose }: CollectionListProps,
) {
  return list.map((c) => {
    const target: Scope = { kind: 'collection', id: c.id };
    return (
      <li key={c.id}>
        <CollectionRow
          collection={c}
          count={collectionCount(c, membership, showHidden)}
          members={membership.games.get(c.id) ?? []}
          current={sameScope(scope, target)}
          onChoose={() => onChoose(target)}
        />
      </li>
    );
  });
}

/**
 * The «Colecciones» tab (§9.2): «Ver todas», Favoritos and Ocultos, the
 * person's collections in their order, and the two «Nueva…» buttons;
 * with none of their own, a line saying what a collection is.
 */
export function CollectionsTab(props: CollectionListProps): JSX.Element {
  const t = useT();
  const open = useCollectionsUiStore((s) => s.open);
  const setGridOpen = useCollectionsUiStore((s) => s.setGridOpen);
  const list = orderedCollections(props.collections);
  const own = list.some((c) => c.kind !== 'system');
  return (
    <>
      <li className="flex items-center justify-between px-3 pb-1 pt-0.5">
        <span className="text-caption text-cr-text-secondary">
          {t('collections.tab')}
        </span>
        <Button
          variant="link"
          size="sm"
          className="text-caption"
          onClick={() => setGridOpen(true)}
        >
          {t('collections.all')}
        </Button>
      </li>
      {rows(list, props)}
      {!own && (
        <li className="px-3 py-2 text-caption text-cr-text-secondary">
          {t('collections.empty')}
        </li>
      )}
      <li>
        <Button
          variant="ghost"
          className="h-auto min-h-control-sm w-full justify-start gap-2 px-3 py-1 font-normal text-cr-text-secondary"
          onClick={() => open({ kind: 'create' })}
        >
          <Plus aria-hidden className="size-4" />
          {t('collections.new')}
        </Button>
      </li>
      <li>
        <Button
          variant="ghost"
          className="h-auto min-h-control-sm w-full justify-start gap-2 px-3 py-1 font-normal text-cr-text-secondary"
          onClick={() => open({ kind: 'rules' })}
        >
          <Sparkles aria-hidden className="size-4" />
          {t('collections.newSmart')}
        </Button>
      </li>
    </>
  );
}

/** «Fijadas» above the tabs, in every tab (§9.2); nothing when none. */
export function PinnedCollections(
  props: CollectionListProps,
): JSX.Element | null {
  const t = useT();
  const pinned = orderedCollections(props.collections).filter((c) => c.pinned);
  if (pinned.length === 0) return null;
  return (
    <section
      aria-label={t('collections.pinned')}
      className="border-b border-cr-border px-1 py-1.5"
    >
      <h2 className="m-0 px-3 pb-1 text-caption font-normal text-cr-text-secondary">
        {t('collections.pinned')}
      </h2>
      <ul className="m-0 grid list-none grid-cols-[minmax(0,1fr)] gap-px p-0">
        {rows(pinned, props)}
      </ul>
    </section>
  );
}
