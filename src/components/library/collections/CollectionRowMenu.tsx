import {
  Download,
  MoreHorizontal,
  Palette,
  Pencil,
  Pin,
  PinOff,
  SlidersHorizontal,
  Trash2,
  Upload,
  Wand2,
} from 'lucide-react';
import type { JSX } from 'react';

import { Button } from '@/components/ui/button';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { useT } from '@/i18n/useT';
import type { CollectionView } from '@/ipc/collectionTypes';
import { collectionName } from '@/lib/collectionName';
import type { Game } from '@/lib/games';
import { useCollectionsUiStore } from '@/stores/collectionsUiStore';

import { useCollectionActions } from './useCollectionActions';

export interface CollectionRowMenuProps {
  collection: CollectionView;
  /** The smart collection's members now («Convertir en manual»). */
  members: readonly Game[];
  className?: string;
}

/**
 * A collection's «⋯» menu (§9.2): Renombrar, Icono y color, Fijar /
 * Desfijar, Editar reglas and Convertir en manual (smart), Exportar…,
 * Borrar (with undo). Favoritos: Importar favoritos…, Exportar…;
 * Ocultos: Exportar….
 */
export function CollectionRowMenu({
  collection: c,
  members,
  className,
}: CollectionRowMenuProps): JSX.Element {
  const t = useT();
  const open = useCollectionsUiStore((s) => s.open);
  const actions = useCollectionActions();
  const name = collectionName(c, t);
  const system = c.kind === 'system';
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          variant="ghost"
          size="icon-sm"
          className={className}
          aria-label={t('collections.menu', { name })}
        >
          <MoreHorizontal aria-hidden />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end">
        {!system && (
          <>
            <DropdownMenuItem
              onSelect={() => open({ kind: 'rename', collection: c })}
            >
              <Pencil aria-hidden />
              {t('collections.rename')}
            </DropdownMenuItem>
            <DropdownMenuItem
              onSelect={() => open({ kind: 'style', collection: c })}
            >
              <Palette aria-hidden />
              {t('collections.style')}
            </DropdownMenuItem>
            <DropdownMenuItem
              onSelect={() =>
                void actions.update(
                  c.id,
                  { pinned: !c.pinned },
                  t(c.pinned ? 'collections.unpin' : 'collections.pin'),
                )
              }
            >
              {c.pinned ? <PinOff aria-hidden /> : <Pin aria-hidden />}
              {t(c.pinned ? 'collections.unpin' : 'collections.pin')}
            </DropdownMenuItem>
          </>
        )}
        {c.kind === 'smart' && (
          <>
            <DropdownMenuItem
              disabled={c.rule_unreadable === true}
              onSelect={() => open({ kind: 'rules', collection: c })}
            >
              <SlidersHorizontal aria-hidden />
              {t('collections.editRules')}
            </DropdownMenuItem>
            <DropdownMenuItem
              onSelect={() => void actions.convert(c.id, members)}
            >
              <Wand2 aria-hidden />
              {t('collections.convert')}
            </DropdownMenuItem>
          </>
        )}
        {c.system_key === 'favorites' && (
          <DropdownMenuItem
            onSelect={() => open({ kind: 'import', favorites: true })}
          >
            <Upload aria-hidden />
            {t('import.favorites')}
          </DropdownMenuItem>
        )}
        <DropdownMenuItem
          onSelect={() => open({ kind: 'export', collections: [c] })}
        >
          <Download aria-hidden />
          {t('collections.export')}
        </DropdownMenuItem>
        {!system && (
          <>
            <DropdownMenuSeparator />
            <DropdownMenuItem
              variant="destructive"
              onSelect={() => void actions.remove_collection(c)}
            >
              <Trash2 aria-hidden />
              {t('collections.delete')}
            </DropdownMenuItem>
          </>
        )}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
