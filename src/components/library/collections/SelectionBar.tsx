import {
  ChevronDown,
  EyeOff,
  FolderOutput,
  FolderPlus,
  Gamepad2,
  ShieldCheck,
  Star,
  Tags,
  X,
} from 'lucide-react';
import type { JSX } from 'react';

import { Button } from '@/components/ui/button';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { useT } from '@/i18n/useT';

import type { TakeTo } from './useTakeTo';

export interface SelectionBarProps {
  count: number;
  allFavorite: boolean;
  allHidden: boolean;
  offline: string | null;
  onAddTo(anchor: HTMLElement): void;
  /** «Etiquetar…» (tanda C §8.1). */
  onTag?: ((anchor: HTMLElement) => void) | undefined;
  /** «Comprobar integridad» (tanda D §8.3); drives away are skipped. */
  onCheck?: (() => void) | undefined;
  /** «Mover a otra ubicación…»; with two locations or more. */
  onMove?: (() => void) | undefined;
  /** «Llevar a…» (devices spec V48); without devices it is not there. */
  devices?: TakeTo['devices'] | undefined;
  onTake?: ((device: string) => void) | undefined;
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
  onTag,
  onCheck,
  onMove,
  devices = [],
  onTake,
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
      {onTag && (
        <Button
          variant="outline"
          size="sm"
          disabled={blocked}
          title={why}
          onClick={(ev) => onTag(ev.currentTarget)}
        >
          <Tags aria-hidden className="size-4" />
          {t('tags.menu')}
        </Button>
      )}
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
      {onCheck && (
        <Button variant="outline" size="sm" onClick={onCheck}>
          <ShieldCheck aria-hidden className="size-4" />
          {t('check.selection')}
        </Button>
      )}
      {onTake && devices.length === 1 && (
        <Button
          variant="outline"
          size="sm"
          onClick={() => onTake(devices[0]!.id)}
        >
          <Gamepad2 aria-hidden className="size-4" />
          {t('devices.sheet.takeTo', { name: devices[0]!.nickname })}
        </Button>
      )}
      {onTake && devices.length > 1 && (
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button variant="outline" size="sm">
              <Gamepad2 aria-hidden className="size-4" />
              {t('devices.sheet.takeToWhich')}
              <ChevronDown aria-hidden className="size-4" />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="center">
            {devices.map((d) => (
              <DropdownMenuItem key={d.id} onSelect={() => onTake(d.id)}>
                {d.nickname}
              </DropdownMenuItem>
            ))}
          </DropdownMenuContent>
        </DropdownMenu>
      )}
      {onMove && (
        <Button variant="outline" size="sm" onClick={onMove}>
          <FolderOutput aria-hidden className="size-4" />
          {t('storage.games.move')}
        </Button>
      )}
      <Button variant="ghost" size="sm" onClick={onClear}>
        <X aria-hidden className="size-4" />
        {t('selection.clear')}
      </Button>
    </div>
  );
}
