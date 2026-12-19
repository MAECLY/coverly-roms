import {
  Bookmark,
  Clock,
  EyeOff,
  Flag,
  Folder,
  Gamepad2,
  Heart,
  Sparkles,
  Star,
  Trophy,
} from 'lucide-react';
import type { JSX } from 'react';

import type { CollectionView } from '@/ipc/collectionTypes';
import { cn } from '@/lib/utils';

export interface CollectionIconProps {
  /** One of `COLLECTION_ICONS`; anything else draws the folder. */
  name: string | undefined;
  className?: string;
  fill?: string;
}

/** The icon named `name`, from the eight a collection can take (§6.4). */
export function CollectionIcon({
  name,
  className = 'size-4',
  fill = 'none',
}: CollectionIconProps): JSX.Element {
  const p = { 'aria-hidden': true, className, strokeWidth: 1.75, fill };
  switch (name) {
    case 'star':
      return <Star {...p} />;
    case 'heart':
      return <Heart {...p} />;
    case 'gamepad-2':
      return <Gamepad2 {...p} />;
    case 'trophy':
      return <Trophy {...p} />;
    case 'clock':
      return <Clock {...p} />;
    case 'bookmark':
      return <Bookmark {...p} />;
    case 'flag':
      return <Flag {...p} />;
    case 'sparkles':
      return <Sparkles {...p} />;
    case 'eye-off':
      return <EyeOff {...p} />;
    default:
      return <Folder {...p} />;
  }
}

/** A collection's icon (smart ones a spark, system ones their own) and,
 * when it has one, its colour swatch. Decorative: the name says it all. */
export function CollectionGlyph({
  collection,
  className,
}: {
  collection: Pick<CollectionView, 'kind' | 'system_key' | 'icon' | 'color'>;
  className?: string;
}): JSX.Element {
  const name =
    collection.system_key === 'favorites'
      ? 'star'
      : collection.system_key === 'hidden'
        ? 'eye-off'
        : collection.kind === 'smart' && !collection.icon
          ? 'sparkles'
          : collection.icon;
  return (
    <span className={cn('collection-glyph', className)} aria-hidden>
      <CollectionIcon
        name={name}
        fill={collection.system_key === 'favorites' ? 'currentColor' : 'none'}
      />
      {collection.color && (
        <span
          className="collection-glyph__swatch"
          style={{ background: `var(--${collection.color})` }}
        />
      )}
    </span>
  );
}
