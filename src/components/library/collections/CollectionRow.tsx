import { useContext, type JSX } from 'react';

import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { CollectionView } from '@/ipc/collectionTypes';
import { collectionName } from '@/lib/collectionName';
import type { Game } from '@/lib/games';
import { cn } from '@/lib/utils';

import { CollectionGlyph } from './CollectionGlyph';
import { CollectionRowMenu } from './CollectionRowMenu';
import { acceptsDrop } from './triState';

export interface CollectionRowProps {
  collection: CollectionView;
  count: number;
  members: readonly Game[];
  current: boolean;
  onChoose(): void;
}

/** One collection in the sidebar: its scope button, a drop target for
 * dragged games, and its «⋯» menu. */
export function CollectionRow({
  collection: c,
  count,
  members,
  current,
  onChoose,
}: CollectionRowProps): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const name = collectionName(c, t);
  const accepts = acceptsDrop(c);
  return (
    <div
      className="collection-row group/row flex items-center"
      data-collection-drop={c.id}
      data-accepts={accepts ? 'true' : 'false'}
      title={accepts ? undefined : t('collections.dropRefused')}
    >
      <Button
        variant="ghost"
        className={cn(
          'h-auto min-h-control-sm w-full min-w-0 flex-1 justify-between gap-2 px-3 py-1 text-left font-normal',
          'aria-[current=true]:bg-cr-primary-subtle aria-[current=true]:font-semibold aria-[current=true]:text-cr-primary-subtle-fg',
        )}
        aria-current={current ? 'true' : undefined}
        aria-description={
          c.kind === 'smart' ? t('collections.smart') : undefined
        }
        onClick={onChoose}
      >
        <span className="flex min-w-0 items-center gap-2">
          <CollectionGlyph collection={c} />
          <span className="truncate" title={name}>
            {name}
          </span>
        </span>
        <Badge mono className="bg-transparent px-0">
          {new Intl.NumberFormat(locale).format(count)}
        </Badge>
      </Button>
      <CollectionRowMenu
        collection={c}
        members={members}
        className="shrink-0 text-cr-text-secondary opacity-0 focus-visible:opacity-100 group-hover/row:opacity-100 data-[state=open]:opacity-100"
      />
    </div>
  );
}
