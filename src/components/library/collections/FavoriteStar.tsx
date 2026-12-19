import { Star } from 'lucide-react';
import type { JSX, MouseEvent } from 'react';

import { useT } from '@/i18n/useT';
import type { EntryView } from '@/ipc/types';
import { cn } from '@/lib/utils';

import { useCollectionMarks } from './marks';

export interface FavoriteStarProps {
  entry: EntryView;
  /** `tile`: on a cover, mouse only (the game menu is the keyboard
   * path); `panel`: a focusable toggle in the panel's title row. */
  variant?: 'tile' | 'panel';
  className?: string;
}

/**
 * «Añadir a Favoritos» as a star (K18): filled in the text colour when
 * on (colour would read as status, §9.1). Offline games keep their
 * membership: the star is disabled and says why.
 */
export function FavoriteStar({
  entry,
  variant = 'panel',
  className,
}: FavoriteStarProps): JSX.Element | null {
  const t = useT();
  const marks = useCollectionMarks();
  if (!marks || entry.game_id === undefined) return null;
  const on = marks.isFavorite(entry.id);
  const offline = marks.offlineOf(entry.id);
  const label = offline
    ? t('collections.offline', { volume: offline })
    : t(on ? 'collections.unfavorite' : 'collections.favorite');
  function onClick(ev: MouseEvent<HTMLButtonElement>) {
    ev.stopPropagation();
    ev.preventDefault();
    if (offline || !marks) return;
    marks.toggleFavorite(entry.id);
  }
  return (
    <button
      type="button"
      className={cn(
        'favorite-star',
        `favorite-star--${variant}`,
        on && 'favorite-star--on',
        className,
      )}
      aria-pressed={on}
      aria-label={label}
      title={label}
      aria-disabled={offline ? true : undefined}
      data-favorite-star=""
      tabIndex={variant === 'tile' ? -1 : undefined}
      onClick={onClick}
    >
      <Star
        aria-hidden
        className="size-4"
        strokeWidth={1.75}
        fill={on ? 'currentColor' : 'none'}
      />
    </button>
  );
}
