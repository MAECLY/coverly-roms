import {
  Clock,
  MoreHorizontal,
  Plus,
  ShieldCheck,
  Sparkles,
  Tags,
  Upload,
} from 'lucide-react';
import { useEffect, useId, useMemo, useRef, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { useT } from '@/i18n/useT';
import type { CollectionView } from '@/ipc/collectionTypes';
import type { LibraryView } from '@/ipc/types';
import {
  collectionCount,
  orderedCollections,
  useCollectionsStore,
  type Membership,
} from '@/stores/collectionsStore';
import { useCollectionsUiStore } from '@/stores/collectionsUiStore';
import { useCheckStore } from '@/stores/checkStore';
import { usePlayImportStore } from '@/stores/playImportStore';
import { useTagsStore } from '@/stores/tagsStore';
import { useViewStore } from '@/stores/viewStore';

import { CollectionTile } from './CollectionTile';
import { sortedByCollection } from './collectionGames';

export interface CollectionsGridProps {
  view: LibraryView;
  collections: readonly CollectionView[];
  membership: Membership;
}

/**
 * «Ver todas» (§9.3): every collection but Ocultos as a tile, over the
 * central area like the full sheet; Escape or opening one returns.
 */
export function CollectionsGrid({
  view,
  collections,
  membership,
}: CollectionsGridProps): JSX.Element {
  const t = useT();
  const headingId = useId();
  const heading = useRef<HTMLHeadingElement>(null);
  const facts = useCollectionsStore((s) => s.facts);
  const showHidden = useCollectionsStore((s) => s.showHidden);
  const open = useCollectionsUiStore((s) => s.open);
  const setGridOpen = useCollectionsUiStore((s) => s.setGridOpen);
  const setScope = useViewStore((s) => s.setScope);
  useEffect(() => heading.current?.focus(), []);
  const shown = useMemo(
    () =>
      orderedCollections(collections).filter((c) => c.system_key !== 'hidden'),
    [collections],
  );
  const own = shown.filter((c) => c.kind !== 'system');
  return (
    // Escape anywhere inside returns to the view, like the full sheet.
    // eslint-disable-next-line jsx-a11y/no-noninteractive-element-interactions -- a key handler for the whole page, not a control
    <section
      className="collections-grid"
      aria-labelledby={headingId}
      onKeyDown={(ev) => {
        if (ev.key !== 'Escape' || ev.defaultPrevented) return;
        ev.preventDefault();
        setGridOpen(false);
      }}
    >
      <header className="collections-grid__head">
        <h2
          id={headingId}
          ref={heading}
          tabIndex={-1}
          className="m-0 text-title font-semibold outline-none"
        >
          {t('collections.gridTitle')}
        </h2>
        <div className="flex items-center gap-1">
          <Button
            variant="outline"
            size="sm"
            onClick={() => open({ kind: 'create' })}
          >
            <Plus aria-hidden />
            {t('collections.new')}
          </Button>
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button
                variant="ghost"
                size="icon-sm"
                aria-label={t('collections.gridMenu')}
              >
                <MoreHorizontal aria-hidden />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              <DropdownMenuItem onSelect={() => open({ kind: 'rules' })}>
                <Sparkles aria-hidden />
                {t('collections.newSmart')}
              </DropdownMenuItem>
              <DropdownMenuItem onSelect={() => open({ kind: 'import' })}>
                <Upload aria-hidden />
                {t('collections.import')}
              </DropdownMenuItem>
              <DropdownMenuItem
                onSelect={() => usePlayImportStore.getState().open()}
              >
                <Clock aria-hidden />
                {t('playImport.open')}
              </DropdownMenuItem>
              <DropdownMenuItem
                onSelect={() => useCheckStore.getState().open()}
              >
                <ShieldCheck aria-hidden />
                {t('check.menu')}
              </DropdownMenuItem>
              <DropdownMenuItem
                onSelect={() => useTagsStore.getState().openManager()}
              >
                <Tags aria-hidden />
                {t('tags.manage')}
              </DropdownMenuItem>
              <DropdownMenuItem
                disabled={own.length === 0}
                onSelect={() => open({ kind: 'export', collections: own })}
              >
                {t('collections.export')}
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
      </header>
      {own.length === 0 && (
        <p className="m-0 px-6 text-ui text-cr-text-secondary">
          {t('collections.empty')}
        </p>
      )}
      <ul className="collections-grid__tiles">
        {shown.map((c) => (
          <li key={c.id}>
            <CollectionTile
              collection={c}
              view={view}
              games={sortedByCollection(
                c,
                membership.games.get(c.id) ?? [],
                view,
                facts,
              )}
              count={collectionCount(c, membership, showHidden)}
              onOpen={() => {
                setScope({ kind: 'collection', id: c.id });
                setGridOpen(false);
              }}
            />
          </li>
        ))}
      </ul>
    </section>
  );
}
