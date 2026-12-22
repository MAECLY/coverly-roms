import {
  CircleCheck,
  CirclePlay,
  Eye,
  EyeOff,
  FileText,
  FolderMinus,
  FolderOutput,
  FolderPlus,
  Star,
  Tags,
} from 'lucide-react';
import { useRef, type JSX } from 'react';

import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { useT } from '@/i18n/useT';
import type { CollectionView } from '@/ipc/collectionTypes';

import { collectionName } from './useCollectionActions';

export interface MenuAnchor {
  x: number;
  y: number;
}

export interface GameMenuProps {
  /** The games the menu acts on (the selection, or the one clicked). */
  entryIds: readonly number[];
  anchor: MenuAnchor | null;
  /** Every game is a favourite / hidden (the items then take them out). */
  allFavorite: boolean;
  allHidden: boolean;
  /** The manual collection open in the scope, for «Quitar de …». */
  scopeCollection?: CollectionView | undefined;
  /** Some game's drive is away: membership changes are refused (K8). */
  offline: string | null;
  onClose(): void;
  onAddTo(): void;
  onRemoveFromScope(): void;
  onFavorite(): void;
  onHide(): void;
  onOpenSheet(): void;
  /** «Mover a otra ubicación…»; with two locations or more. */
  onMove?: (() => void) | undefined;
  /** Tanda C: «Etiquetar…», «Marcar como jugado / completado». */
  onTag?: (() => void) | undefined;
  onMarkStatus?: ((status: 'played' | 'completed') => void) | undefined;
}

/**
 * The game menu (K18): right click, the ContextMenu key or Shift+F10 on a
 * game, in every view. Opens at the pointer (or the game) and returns
 * the focus to the view on close.
 */
export function GameMenu({
  entryIds,
  anchor,
  allFavorite,
  allHidden,
  scopeCollection,
  offline,
  onClose,
  onAddTo,
  onRemoveFromScope,
  onFavorite,
  onHide,
  onOpenSheet,
  onMove,
  onTag,
  onMarkStatus,
}: GameMenuProps): JSX.Element | null {
  const t = useT();
  // The picker takes the focus after the menu: no return to the view.
  const handOff = useRef(false);
  if (anchor === null || entryIds.length === 0) return null;
  const blocked = offline !== null;
  const why = blocked
    ? t('collections.offline', { volume: offline })
    : undefined;
  return (
    <DropdownMenu open onOpenChange={(open) => !open && onClose()} modal>
      <DropdownMenuTrigger asChild>
        <span
          aria-hidden
          className="pointer-events-none fixed size-0"
          style={{ left: anchor.x, top: anchor.y }}
        />
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="start"
        side="bottom"
        sideOffset={2}
        aria-label={t('collections.gameMenu')}
        // The trigger is an invisible anchor: the menu names itself.
        aria-labelledby={undefined}
        onCloseAutoFocus={(ev) => {
          ev.preventDefault();
          if (handOff.current) {
            handOff.current = false;
            return;
          }
          document
            .querySelector<HTMLElement>('.library-content [data-view-root]')
            ?.focus();
        }}
      >
        <DropdownMenuItem
          disabled={blocked}
          title={why}
          onSelect={() => {
            handOff.current = true;
            onAddTo();
          }}
        >
          <FolderPlus aria-hidden className="size-4" />
          {t('collections.addTo')}
        </DropdownMenuItem>
        {scopeCollection && scopeCollection.kind === 'manual' && (
          <DropdownMenuItem
            disabled={blocked}
            title={why}
            onSelect={onRemoveFromScope}
          >
            <FolderMinus aria-hidden className="size-4" />
            {t('collections.removeFrom', {
              name: collectionName(scopeCollection, t),
            })}
          </DropdownMenuItem>
        )}
        <DropdownMenuItem disabled={blocked} title={why} onSelect={onFavorite}>
          <Star
            aria-hidden
            className="size-4"
            fill={allFavorite ? 'currentColor' : 'none'}
          />
          {t(allFavorite ? 'collections.unfavorite' : 'collections.favorite')}
        </DropdownMenuItem>
        <DropdownMenuItem disabled={blocked} title={why} onSelect={onHide}>
          {allHidden ? (
            <Eye aria-hidden className="size-4" />
          ) : (
            <EyeOff aria-hidden className="size-4" />
          )}
          {t(allHidden ? 'collections.unhide' : 'collections.hide')}
        </DropdownMenuItem>
        {(onTag || onMarkStatus) && <DropdownMenuSeparator />}
        {onTag && (
          <DropdownMenuItem
            disabled={blocked}
            title={why}
            onSelect={() => {
              handOff.current = true;
              onTag();
            }}
          >
            <Tags aria-hidden className="size-4" />
            {t('tags.menu')}
          </DropdownMenuItem>
        )}
        {onMarkStatus && (
          <>
            <DropdownMenuItem onSelect={() => onMarkStatus('played')}>
              <CirclePlay aria-hidden className="size-4" />
              {t('player.markPlayed')}
            </DropdownMenuItem>
            <DropdownMenuItem onSelect={() => onMarkStatus('completed')}>
              <CircleCheck aria-hidden className="size-4" />
              {t('player.markCompleted')}
            </DropdownMenuItem>
          </>
        )}
        {onMove && (
          <>
            <DropdownMenuSeparator />
            <DropdownMenuItem disabled={blocked} title={why} onSelect={onMove}>
              <FolderOutput aria-hidden className="size-4" />
              {t('storage.actionMove')}
            </DropdownMenuItem>
          </>
        )}
        {entryIds.length === 1 && (
          <>
            <DropdownMenuSeparator />
            <DropdownMenuItem onSelect={onOpenSheet}>
              <FileText aria-hidden className="size-4" />
              {t('showcase.openSheet')}
            </DropdownMenuItem>
          </>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
