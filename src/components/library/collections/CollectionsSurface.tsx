import {
  useCallback,
  useMemo,
  useState,
  type JSX,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
} from 'react';

import type { CollectionView } from '@/ipc/collectionTypes';
import type { EntryView, LibraryView } from '@/ipc/types';
import type { Game } from '@/lib/games';
import type { Scope } from '@/lib/scope';
import { toast } from '@/components/ui/toaster';
import { getBackend } from '@/ipc/backend';
import { errorKey, toBackendError } from '@/ipc/errors';
import { useCheckStore } from '@/stores/checkStore';
import {
  gameIdsOf,
  isFavoriteGame,
  useCollectionsStore,
  type Membership,
} from '@/stores/collectionsStore';
import { useSelectionStore } from '@/stores/selectionStore';
import { useStorageJobStore } from '@/stores/storageJobStore';
import { useViewStore } from '@/stores/viewStore';

import { entryIdOf } from '../views/types';
import { AddToCollection } from './AddToCollection';
import { useCollectionsUiStore } from '@/stores/collectionsUiStore';
import { GameMenu, type MenuAnchor } from './GameMenu';
import { SelectionBar } from './SelectionBar';
import { TagsPopover } from '../tags/TagsPopover';
import { useCollectionActions } from './useCollectionActions';
import { usePointerDrag } from './usePointerDrag';
import { useTakeTo } from './useTakeTo';
import { useT } from '@/i18n/useT';

export interface CollectionsSurfaceProps {
  view: LibraryView;
  /** The games on screen, in order (Shift-click and ⌘A walk them). */
  visible: readonly EntryView[];
  byEntry: ReadonlyMap<number, Game>;
  membership: Membership;
  collections: readonly CollectionView[];
  scope: Scope;
  /** The view takes ⌘/Shift-click and ⌘A (Covers, Details, Estantes,
   * Vitrina); the others keep single selection (K17). */
  multi: boolean;
  /** Dropping games on games reorders them (a manual collection sorted
   * by hand, §9.4). */
  onReorder?:
    | ((ids: number[], target: { entryId: number; after: boolean }) => void)
    | undefined;
  /** Alt+arrows move the selected games one place (manual order). */
  onStep?: ((ids: number[], dir: -1 | 1) => void) | undefined;
  children: ReactNode;
}

type Picker = { anchor: HTMLElement | MenuAnchor; games: readonly Game[] };

/**
 * «Marcar como jugado / completado» on many games (tanda C §8.2): one
 * write per game; games on a drive that is away are skipped and counted.
 */
async function markStatus(
  games: readonly Game[],
  status: 'played' | 'completed',
  offlineOf: (entryId: number) => string | null,
  t: (key: string, vars?: Record<string, string | number>) => string,
) {
  const backend = await getBackend();
  let done = 0;
  let skipped = 0;
  let failure: unknown = null;
  for (const g of games) {
    const id = g.entry.game_id;
    if (!id) continue;
    if (offlineOf(g.entry.id)) {
      skipped += 1;
      continue;
    }
    try {
      await backend.setPlayerField(id, 'status', status, 'set');
      done += 1;
    } catch (e) {
      failure = e;
    }
  }
  await useCollectionsStore.getState().reloadFacts();
  if (failure && done === 0) {
    const err = toBackendError(failure);
    toast.error(t(errorKey(err.code), { detail: err.detail ?? '' }));
    return;
  }
  const label = t(`player.statusOptions.${status}`);
  toast(
    done === 1
      ? t('player.markedOne', { status: label })
      : t('player.marked', { status: label, count: done }),
    skipped > 0
      ? { description: t('player.markSkipped', { count: skipped }) }
      : undefined,
  );
}

/**
 * Collections around a library view (tanda 3.3 K17, K18): the star and
 * «Oculto» marks, ⌘/Ctrl-click and Shift-click selection, the game menu
 * (right click, the ContextMenu key, Shift+F10), the picker and the
 * selection bar. Library mode only; folder mode renders the view alone.
 */
export function CollectionsSurface({
  view,
  visible,
  byEntry,
  membership,
  collections,
  scope,
  multi,
  onReorder,
  onStep,
  children,
}: CollectionsSurfaceProps): JSX.Element {
  const t = useT();
  const actions = useCollectionActions();
  const selected = useSelectionStore((s) => s.selected);
  const [menu, setMenu] = useState<{
    anchor: MenuAnchor;
    ids: readonly number[];
  } | null>(null);
  const [picker, setPicker] = useState<Picker | null>(null);
  const [tagger, setTagger] = useState<Picker | null>(null);
  const library = view.library !== null && view.library !== undefined;

  const takeTo = useTakeTo(library);
  const canMove = library && view.locations.length > 1;
  const move = (games: readonly Game[]) =>
    useStorageJobStore.getState().openMove(games.flatMap((g) => gameIdsOf(g)));

  const gamesOf = useCallback(
    (ids: Iterable<number>): Game[] => {
      const out: Game[] = [];
      const seen = new Set<number>();
      for (const id of ids) {
        const g = byEntry.get(id);
        if (g && !seen.has(g.id)) {
          seen.add(g.id);
          out.push(g);
        }
      }
      return out;
    },
    [byEntry],
  );
  const offlineOf = useCallback(
    (entryId: number): string | null => {
      const e = view.entries[entryId];
      const loc = e ? view.locations[e.location ?? 0] : undefined;
      return loc && loc.state !== 'online' ? loc.label : null;
    },
    [view],
  );
  const offlineAmong = useCallback(
    (games: readonly Game[]): string | null => {
      for (const g of games) {
        const away = offlineOf(g.entry.id);
        if (away) return away;
      }
      return null;
    },
    [offlineOf],
  );

  const scopeCollection =
    scope.kind === 'collection'
      ? collections.find((c) => c.id === scope.id)
      : undefined;

  const selectedGames = useMemo(() => gamesOf(selected), [gamesOf, selected]);

  // Drag games onto a sidebar collection (K19), or onto each other in a
  // manual collection (§9.4).
  const { onPointerDown, drag } = usePointerDrag({
    enabled: library,
    reorder: onReorder !== undefined,
    ids: (id) => {
      const sel = useSelectionStore.getState().selected;
      return sel.has(id) && sel.size > 1 ? [...sel] : [id];
    },
    onDrop: (target, ids) => {
      if (target.kind === 'collection')
        void actions.add(target.id, gamesOf(ids));
      else onReorder?.(ids, target);
    },
  });
  const ordered = useMemo(() => visible.map((e) => e.id), [visible]);

  function openMenuFor(id: number, anchor: MenuAnchor) {
    const sel = useSelectionStore.getState();
    if (sel.selected.has(id) && sel.selected.size > 1) {
      setMenu({ anchor, ids: [...sel.selected] });
    } else {
      sel.select(id);
      setMenu({ anchor, ids: [id] });
    }
  }

  function onClickCapture(ev: MouseEvent<HTMLDivElement>) {
    // Which copy was clicked, when a game sits in two sections (K12).
    const at = (ev.target as Element).closest?.('[data-entry-index]');
    const raw = at?.getAttribute('data-entry-index');
    if (raw != null) useSelectionStore.getState().setActiveIndex(Number(raw));
    if (!library || !multi) return;
    const toggle = ev.metaKey || ev.ctrlKey;
    if (!toggle && !ev.shiftKey) return;
    if ((ev.target as Element).closest('[data-favorite-star]')) return;
    const id = entryIdOf(ev.target);
    if (id === null) return;
    ev.preventDefault();
    ev.stopPropagation();
    const sel = useSelectionStore.getState();
    if (ev.shiftKey) sel.extendTo(id, ordered);
    else sel.toggle(id);
  }

  function onMouseDownCapture(ev: MouseEvent<HTMLDivElement>) {
    // Shift-click extends the selection, not a text selection.
    if (library && multi && ev.shiftKey && entryIdOf(ev.target) !== null)
      ev.preventDefault();
  }

  function onContextMenu(ev: MouseEvent<HTMLDivElement>) {
    if (!library) return;
    const id = entryIdOf(ev.target);
    if (id === null) return;
    ev.preventDefault();
    openMenuFor(id, { x: ev.clientX, y: ev.clientY });
  }

  function onKeyDownCapture(ev: KeyboardEvent<HTMLDivElement>) {
    if (!library) return;
    const target = ev.target as HTMLElement;
    if (target.closest('input, textarea, [contenteditable="true"]')) return;
    if (ev.key === 'ContextMenu' || (ev.key === 'F10' && ev.shiftKey)) {
      const id = useSelectionStore.getState().selectedId;
      if (id === null) return;
      ev.preventDefault();
      ev.stopPropagation();
      const el = document.getElementById(`entry-${String(id)}`);
      const r = el?.getBoundingClientRect();
      openMenuFor(
        id,
        r ? { x: r.left + 12, y: r.top + 12 } : { x: 200, y: 200 },
      );
    } else if (
      onStep &&
      ev.altKey &&
      !ev.metaKey &&
      !ev.ctrlKey &&
      ['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight'].includes(ev.key)
    ) {
      const sel = useSelectionStore.getState();
      if (sel.selectedId === null) return;
      ev.preventDefault();
      ev.stopPropagation();
      const ids = sel.selected.has(sel.selectedId)
        ? [...sel.selected]
        : [sel.selectedId];
      onStep(ids, ev.key === 'ArrowUp' || ev.key === 'ArrowLeft' ? -1 : 1);
    } else if (
      multi &&
      (ev.metaKey || ev.ctrlKey) &&
      !ev.altKey &&
      ev.key.toLowerCase() === 'a'
    ) {
      ev.preventDefault();
      ev.stopPropagation();
      useSelectionStore.getState().selectAll(ordered);
    }
  }

  const menuGames = menu ? gamesOf(menu.ids) : [];
  const allFavorite = (games: readonly Game[]) =>
    games.length > 0 && games.every((g) => isFavoriteGame(membership, g));
  const allHidden = (games: readonly Game[]) =>
    games.length > 0 &&
    games.every((g) => membership.hiddenEntries.has(g.entry.id));

  return (
    <>
      <div
        className="collections-surface"
        onClickCapture={onClickCapture}
        onMouseDownCapture={onMouseDownCapture}
        onContextMenu={onContextMenu}
        onKeyDownCapture={onKeyDownCapture}
        onPointerDown={onPointerDown}
      >
        {children}
        {drag && (
          <div
            aria-hidden
            className="drag-label"
            data-refused={drag.refused ? '' : undefined}
            style={{ left: drag.x + 14, top: drag.y + 14 }}
          >
            {drag.count === 1
              ? t('collections.countOne')
              : t('collections.count', { count: drag.count })}
          </div>
        )}
        {library && (
          <>
            {multi && selected.size > 1 && (
              <SelectionBar
                count={selectedGames.length}
                allFavorite={allFavorite(selectedGames)}
                allHidden={allHidden(selectedGames)}
                offline={offlineAmong(selectedGames)}
                onAddTo={(anchor) =>
                  setPicker({ anchor, games: selectedGames })
                }
                onTag={(anchor) => setTagger({ anchor, games: selectedGames })}
                onFavorite={() =>
                  void actions.toggleFavorite(selectedGames, membership)
                }
                onHide={() =>
                  void actions.toggleHidden(selectedGames, membership)
                }
                onCheck={() =>
                  useCheckStore
                    .getState()
                    .open(selectedGames.flatMap((g) => gameIdsOf(g)))
                }
                devices={takeTo.devices}
                onTake={(id) => takeTo.take(id, selectedGames)}
                onMove={canMove ? () => move(selectedGames) : undefined}
                onClear={() => useSelectionStore.getState().clear()}
              />
            )}
          </>
        )}
      </div>
      {library && (
        <>
          <GameMenu
            entryIds={menu?.ids ?? []}
            anchor={menu?.anchor ?? null}
            allFavorite={allFavorite(menuGames)}
            allHidden={allHidden(menuGames)}
            scopeCollection={scopeCollection}
            offline={offlineAmong(menuGames)}
            onClose={() => setMenu(null)}
            onAddTo={() => {
              if (menu) setPicker({ anchor: menu.anchor, games: menuGames });
            }}
            onRemoveFromScope={() => {
              if (scopeCollection)
                void actions.remove(scopeCollection.id, menuGames);
            }}
            onFavorite={() =>
              void actions.toggleFavorite(menuGames, membership)
            }
            onHide={() => void actions.toggleHidden(menuGames, membership)}
            onTag={() => {
              if (menu) setTagger({ anchor: menu.anchor, games: menuGames });
            }}
            onMarkStatus={(status) =>
              void markStatus(menuGames, status, offlineOf, t)
            }
            devices={takeTo.devices}
            onTake={(id) => takeTo.take(id, menuGames)}
            onMove={canMove ? () => move(menuGames) : undefined}
            onOpenSheet={() => {
              const g = menuGames[0];
              if (g)
                useViewStore
                  .getState()
                  .openFullSheet(view.generation, g.entry.id);
            }}
          />
          {tagger && (
            <TagsPopover
              games={tagger.games}
              anchor={tagger.anchor}
              onClose={() => setTagger(null)}
            />
          )}
          {picker && (
            <AddToCollection
              games={picker.games}
              collections={collections}
              membership={membership}
              actions={actions}
              anchor={picker.anchor}
              onClose={() => setPicker(null)}
              onNewCollection={() =>
                useCollectionsUiStore
                  .getState()
                  .open({ kind: 'create', games: picker.games })
              }
            />
          )}
        </>
      )}
    </>
  );
}
