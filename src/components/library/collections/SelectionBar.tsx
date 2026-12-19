import { EyeOff, FolderPlus, Star, X } from 'lucide-react';
import type { JSX } from 'react';

import { Button } from '@/components/ui/button';
import { useT } from '@/i18n/useT';

export interface SelectionBarProps {
  count: number;
  allFavorite: boolean;
  allHidden: boolean;
  offline: string | null;
  onAddTo(anchor: HTMLElement): void;
  onFavorite(): void;
  onHide(): void;
  onClear(): void;
}

/** With two or more games selected (K17): what can be done to all of
 * them, at the bottom of the central area. */
export function SelectionBar({
  count,
  allFavorite,
  allHidden,
  offline,
  onAddTo,
  onFavorite,
  onHide,
  onClear,
}: SelectionBarProps): JSX.Element | null {
  const t = useT();
  if (count < 2) return null;
  const blocked = offline !== null;
  const why = blocked
    ? t('collections.offline', { volume: offline })
    : undefined;
  return (
    <div
      role="toolbar"
      aria-label={t('selection.count', { count })}
      className="selection-bar"
    >
      <span className="selection-bar__count" aria-live="polite">
        {t('selection.count', { count })}
      </span>
      <Button
        variant="outline"
        size="sm"
        disabled={blocked}
        title={why}
        onClick={(ev) => onAddTo(ev.currentTarget)}
      >
        <FolderPlus aria-hidden className="size-4" />
        {t('collections.addTo')}
      </Button>
      <Button
        variant="outline"
        size="sm"
        disabled={blocked}
        title={why}
        aria-pressed={allFavorite}
        onClick={onFavorite}
      >
        <Star
          aria-hidden
          className="size-4"
          fill={allFavorite ? 'currentColor' : 'none'}
        />
        {t(allFavorite ? 'collections.unfavorite' : 'collections.favorite')}
      </Button>
      <Button
        variant="outline"
        size="sm"
        disabled={blocked}
        title={why}
        onClick={onHide}
      >
        <EyeOff aria-hidden className="size-4" />
        {t(allHidden ? 'collections.unhide' : 'collections.hide')}
      </Button>
      <Button variant="ghost" size="sm" onClick={onClear}>
        <X aria-hidden className="size-4" />
        {t('selection.clear')}
      </Button>
    </div>
  );
}
