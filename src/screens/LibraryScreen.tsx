import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react';

import { FillWizard } from '@/components/fill/FillWizard';
import { JobsPanel } from '@/components/fill/JobsPanel';
import { ReviewQueue } from '@/components/fill/ReviewQueue';
import { CheckDialog } from '@/components/library/CheckDialog';
import { ContentFilters } from '@/components/library/ContentFilters';
import { DetailDrawer } from '@/components/library/DetailDrawer';
import { GameSheet } from '@/components/library/sheet/GameSheet';
import { FilterPanel } from '@/components/library/FilterPanel';
import { OfflineBanner } from '@/components/library/OfflineBanner';
import { OtherCoversNote } from '@/components/library/OtherCoversNote';
import { OrphansList } from '@/components/library/OrphansList';
import { Sidebar } from '@/components/library/Sidebar';
import { StatusBar } from '@/components/library/StatusBar';
import { Toolbar } from '@/components/library/Toolbar';
import { ColumnsView } from '@/components/library/views/ColumnsView';
import { CoversView } from '@/components/library/views/CoversView';
import {
  DetailsView,
  type DetailsViewProps,
} from '@/components/library/views/DetailsView';
import { GalleryView } from '@/components/library/views/GalleryView';
import { MountsView } from '@/components/library/views/MountsView';
import { QuickLook } from '@/components/library/views/QuickLook';
import { ShelvesView } from '@/components/library/views/ShelvesView';
import { ShowcaseView } from '@/components/library/views/ShowcaseView';
import type { ViewContent, ViewProps } from '@/components/library/views/types';
import { MiniPlayer } from '@/components/media/MiniPlayer';
import { ReportsPanel } from '@/components/reports/ReportsPanel';
import { Button } from '@/components/ui/button';
import { EmptyState } from '@/components/ui/empty-state';
import { EmptySystem } from '@/components/library/EmptySystem';
import {
  MisplacedCoversDialog,
  MisplacedCoversNote,
} from '@/components/library/MisplacedCovers';
import { ImagesBody } from '@/components/images/ImagesBody';
import { ImagesHeader, ImagesStatus } from '@/components/images/ImagesHeader';
import { UpdateBanner } from '@/components/update/UpdateBanner';
import { useViewShortcuts } from '@/hooks/useViewShortcuts';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { LEGACY_MEDIA, type Media } from '@/ipc/types';
import { shownArtTypes } from '@/lib/artGroups';
import { misplacedLocations, type MisplacedLocation } from '@/lib/misplaced';
import { hasContent as gamesHaveContent } from '@/lib/addonSummary';
import { ensureContentColumns } from '@/lib/detailsColumns';
import { isTyping } from '@/lib/keyboard';
import { newChildren } from '@/lib/seen';
import { inspectorDocked, shownView, type ViewId } from '@/lib/viewPrefs';
import { useFilterStore } from '@/stores/filterStore';
import { useJobStore } from '@/stores/jobStore';
import { useLibraryStore } from '@/stores/libraryStore';
import { useNavStore } from '@/stores/navStore';
import { useSelectionStore } from '@/stores/selectionStore';
import { useViewerStore } from '@/stores/viewerStore';
import { useVisibleEntries } from '@/stores/useVisibleEntries';
import {
  collectionCount,
  useCollectionsStore,
  useCollectionsSync,
} from '@/stores/collectionsStore';
import { useOnDevicesSync } from '@/stores/onDevicesStore';
import { useTagsSync } from '@/stores/tagsStore';
import { CollectionHeader } from '@/components/library/collections/CollectionHeader';
import { CollectionsGrid } from '@/components/library/collections/CollectionsGrid';
import { useManualReorder } from '@/components/library/collections/useManualReorder';
import { CollectionsDialogs } from '@/components/library/collections/CollectionsDialogs';
import { LibraryPlayDialogs } from '@/components/library/player/LibraryPlayDialogs';
import { CollectionsSurface } from '@/components/library/collections/CollectionsSurface';
import { CollectionMarksContext } from '@/components/library/collections/marks';
import { useMarks } from '@/components/library/collections/useMarks';
import { useCollectionsUiStore } from '@/stores/collectionsUiStore';
import { useCollectionSortSync } from '@/stores/useCollectionSort';
import { focusImages, useImagesStore } from '@/stores/imagesStore';
import { useImagesCount } from '@/stores/useImagesCount';
import { useSettingsStore } from '@/stores/settingsStore';
import { useViewStore } from '@/stores/viewStore';
import { awayLocations, duplicatesRoot, viewOffline } from '@/lib/locations';

export function LibraryScreen() {
  const t = useT();
  const view = useLibraryStore((s) => s.view);
  const activeArt = useSettingsStore(
    (s) => s.settings?.art.media ?? (LEGACY_MEDIA as readonly Media[]),
  );
  const artTypes = useMemo(
    () => (view ? shownArtTypes(view, activeArt) : undefined),
    [view, activeArt],
  );
  const {
    visible,
    visibleGames,
    sections,
    facets,
    deviceCounts,
    contentCounts,
    now,
    games,
    orphans,
    counts,
    shownCounts,
    byEntry,
    membership,
  } = useVisibleEntries();
  const collections = useCollectionsStore((s) => s.collections);
  useCollectionSortSync();
  const gridOpen = useCollectionsUiStore((s) => s.gridOpen);
  // «Ver todas» belongs to this library session.
  useEffect(
    () => () => useCollectionsUiStore.getState().setGridOpen(false),
    [],
  );
  // «Imágenes» takes the place of the view and its bar, not of the full
  // sheet; it belongs to this library session too.
  const imagesOpen = useImagesStore((s) => s.open);
  useImagesCount(view);
  useEffect(() => () => useImagesStore.getState().reset(), []);
  useEffect(() => {
    if (gridOpen) useImagesStore.getState().setOpen(false);
  }, [gridOpen]);
  const showHidden = useCollectionsStore((s) => s.showHidden);
  const marks = useMarks(view, byEntry, membership);
  useCollectionsSync(view);
  useTagsSync(view?.library?.id ?? null);
  useOnDevicesSync(view?.library?.id ?? null);
  const scope = useViewStore((s) => s.scope);
  // «Complementos sin juego base» is a list, whatever the view mode (D13).
  const orphansOpen = scope.kind === 'orphans' && orphans.length > 0;
  const prefs = useViewStore((s) => s.prefs);
  const filtersOpen = useViewStore((s) => s.filtersOpen);
  const drawerOpen = useViewStore((s) => s.drawerOpen);
  const fullSheet = useViewStore((s) => s.fullSheet);
  const closeFullSheet = useViewStore((s) => s.closeFullSheet);
  const sort = useViewStore((s) => s.sort);
  const openCollection =
    scope.kind === 'collection'
      ? collections.find((c) => c.id === scope.id)
      : undefined;
  const reorder = useManualReorder(openCollection, membership, sort.key);
  const toggleSort = useViewStore((s) => s.toggleSort);
  const openDrawer = useViewStore((s) => s.openDrawer);
  const closeDrawer = useViewStore((s) => s.closeDrawer);
  const overlay = useViewStore((s) => s.overlay);
  const setOverlay = useViewStore((s) => s.setOverlay);
  const closeOverlay = useViewStore((s) => s.closeOverlay);
  const selectedId = useSelectionStore((s) => s.selectedId);
  const select = useSelectionStore((s) => s.select);
  const clearFilters = useFilterStore((s) => s.clear);
  const setQuery = useFilterStore((s) => s.setQuery);
  const searchRef = useRef<HTMLInputElement>(null);
  // Space in a view: the entry shown large in Quick look, if any.
  /** The folder whose misplaced pictures the window is about. */
  const [moving, setMoving] = useState<MisplacedLocation | null>(null);
  const [, redraw] = useState(0);
  const [previewId, setPreviewId] = useState<number | null>(null);
  // Art slots: the slot the art workspace opens on (Enter on a slot).
  const [workspaceMedia, setWorkspaceMedia] = useState<Media | null>(null);
  const root = view?.root;
  // «Nuevo» (D18): read against this viewer's seen set once per open; the
  // set's baseline is kept for the session, so this is idempotent.
  const fresh = useMemo<ReadonlySet<string>>(
    () => (root === undefined ? new Set() : newChildren(root, games)),
    [root, games],
  );
  // A library flag, from every game: filters never change row heights.
  const contentLine = useMemo(() => gamesHaveContent(games), [games]);
  const loadPrefsFor = useViewStore((s) => s.loadFor);
  const setPrefs = useViewStore((s) => s.setPrefs);
  const contentRef = useRef<HTMLDivElement>(null);
  // The view on screen and the library it belongs to: a view that comes
  // with another library is an opening, not a switch.
  const prefsRoot = useViewStore((s) => s.root);
  const shown = useRef({ root: prefsRoot, view: prefs.view });

  // ⌘1–⌘6: views; ⌘+ / ⌘− / ⌘0 and ⌘/Ctrl + wheel: cover size (Covers, Shelves);
  // ⌘I: the docked inspector.
  useViewShortcuts({
    prefs,
    setPrefs,
    enabled: overlay === 'none' && previewId === null && !imagesOpen,
    library: Boolean(view?.library),
  });

  // Each library opens with its own view prefs (or the last ones used).
  // Before paint, so the last library's view never flashes or mounts.
  useLayoutEffect(() => {
    if (root !== undefined) loadPrefsFor(root);
  }, [root, loadPrefsFor]);

  // D19 (b): the first library with updates, DLC, revisions or demos adds
  // Versión and Contenido to the Details columns, once.
  const hasContent =
    counts.updates +
      counts.dlc +
      counts.moreRevisions +
      counts.demos +
      counts.orphans >
    0;
  useEffect(() => {
    if (root === undefined || prefsRoot !== root || !hasContent) return;
    const next = ensureContentColumns(prefs, hasContent);
    if (next !== prefs) setPrefs(next);
  }, [root, prefsRoot, hasContent, prefs, setPrefs]);

  // After a view switch (not on first mount, nor on opening a library) the
  // new view takes the focus: its name ("Columns view") is the
  // announcement, so there is no live region. The selected item stays the
  // active one and is scrolled into sight.
  useEffect(() => {
    const was = shown.current;
    shown.current = { root: prefsRoot, view: prefs.view };
    if (was.view === prefs.view || was.root !== prefsRoot) return;
    const content = contentRef.current;
    const viewRoot = content?.querySelector<HTMLElement>('[data-view-root]');
    if (!viewRoot) return;
    viewRoot.focus({ preventScroll: true });
    const { selectedId: id } = useSelectionStore.getState();
    if (id === null) return;
    const item = viewRoot.querySelector<HTMLElement>(
      `[id="entry-${String(id)}"]`,
    );
    // jsdom has no scrollIntoView.
    item?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
  }, [prefsRoot, prefs.view]);

  // Job events while this screen lives (shared with App's subscription).
  useEffect(() => {
    let alive = true;
    let off: (() => void) | undefined;
    void useJobStore
      .getState()
      .connect()
      .then((unsubscribe) => {
        if (alive) off = unsubscribe;
        else unsubscribe();
      });
    return () => {
      alive = false;
      off?.();
    };
  }, []);

  useEffect(() => {
    function onKey(ev: KeyboardEvent) {
      // A modal owns the keyboard; the search sits behind it. A Radix layer
      // (alert dialog, tooltip) that already handled Escape marks it
      // defaultPrevented: the drawer stays open.
      if (overlay !== 'none' || ev.defaultPrevented) return;
      // The Extras media viewer owns `/` and Escape while open (D23).
      if (useViewerStore.getState().open !== null) return;
      const find = ev.key === 'f' && (ev.metaKey || ev.ctrlKey);
      if (find || (ev.key === '/' && !isTyping(ev.target))) {
        ev.preventDefault();
        searchRef.current?.focus();
      } else if (ev.key === 'Escape') {
        // A docked inspector is a pane, not a popover: Escape leaves it.
        const panel = document.querySelector('.drawer:not([data-docked])');
        if (panel?.contains(document.activeElement)) focusImages();
        closeDrawer();
      }
    }
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [closeDrawer, overlay]);

  if (!view) return null;
  const offline = viewOffline(view);
  const away = awayLocations(view);

  // Entry ids are indexes into `view.entries`.
  const selected =
    selectedId === null ? null : (view.entries[selectedId] ?? null);
  // Docked, the inspector follows the selection; otherwise Enter opens it.
  const docked = inspectorDocked(prefs);

  // The full sheet (tanda B §8.3), for a game of this library.
  const sheetEntry =
    fullSheet && fullSheet.generation === view.generation
      ? (view.entries[fullSheet.id] ?? null)
      : null;
  const closeSheet = () => {
    const id = sheetEntry?.id;
    closeFullSheet();
    // Back to the game in the view once the view is reachable again (the
    // view root holds the focus; the selection marks the game).
    if (id !== undefined) select(id);
    if (focusImages()) return;
    requestAnimationFrame(() =>
      document
        .querySelector<HTMLElement>('.library-content [data-view-root]')
        ?.focus(),
    );
  };
  const onOpen = (id: number) => {
    setWorkspaceMedia(null);
    select(id);
    openDrawer();
  };
  // Enter on (or a click in) an Art slots slot: straight to the fix.
  const onOpenArt = (id: number, media: Media) => {
    setWorkspaceMedia(media);
    select(id);
    openDrawer();
  };
  // A click on a cover's add-on summary: the panel, at Versión (§8.2).
  const onOpenVersion = (id: number) => {
    setWorkspaceMedia(null);
    select(id);
    openDrawer('version');
  };
  // A click on an update or DLC in the Galería tray: the panel, at it (§8.3).
  const onOpenChild = (id: number, childIndex: number) => {
    setWorkspaceMedia(null);
    select(id);
    openDrawer(`child-${childIndex}`);
  };
  const viewContent: ViewContent = {
    byEntry,
    line: contentLine,
    fresh,
    onOpenVersion,
    onOpenChild,
    membership,
    now,
  };
  const list = {
    entries: visible,
    systems: view.systems,
    generation: view.generation,
    selectedId,
    onSelect: (id: number) => {
      // The keyboard moved on: the next game opens on its own first slot.
      setWorkspaceMedia(null);
      select(id);
    },
    onOpen,
  };

  // A library's system with no games yet, or no games at all (A.2 D52).
  const scopedSystem =
    scope.kind === 'system'
      ? view.systems.find((s) => s.index === scope.system)
      : undefined;
  const emptySystem =
    scopedSystem && scopedSystem.roms === 0 ? scopedSystem : undefined;

  const misplaced = misplacedLocations(view.locations);
  let content: ReactNode;
  if (view.library && (view.entries.length === 0 || emptySystem)) {
    content = (
      <EmptySystem
        system={emptySystem}
        enabled={overlay === 'none' && !drawerOpen && previewId === null}
        onImport={() => void importHere()}
        onDrop={importDrop}
        blocked={importBlockedReason()}
      />
    );
  } else if (view.entries.length === 0) {
    content = (
      <EmptyState
        className="h-full justify-center"
        title={t('library.empty')}
        description={t('library.emptyHint', { n: view.warnings.length })}
      />
    );
  } else if (visible.length === 0) {
    content = (
      <EmptyState
        className="h-full justify-center"
        title={t('library.noMatch')}
        actions={
          <Button
            variant="outline"
            onClick={() => {
              clearFilters();
              setQuery('');
            }}
          >
            {t('filters.clear')}
          </Button>
        }
      />
    );
  } else if (orphansOpen) {
    content = (
      <OrphansList
        orphans={visibleGames}
        systems={view.systems}
        byEntry={byEntry}
      />
    );
  } else {
    content = renderView(
      shownView(prefs.view, Boolean(view.library)),
      {
        ...list,
        sections,
        prefs,
        onPreview: setPreviewId,
        onOpenArt,
        artTypes,
        content: viewContent,
      },
      { sort, onSort: toggleSort, setPrefs },
    );
  }

  /** «Importar…» (library spec §8.5): a folder into this root. */
  async function importHere() {
    const library = view?.library;
    // The main one is away: into another, which the import lets change.
    const main =
      view?.locations.find((l) => l.main && l.state === 'online') ??
      view?.locations.find((l) => l.state === 'online') ??
      view?.locations[0];
    if (!view || !library || !main?.id) return;
    const path = await (await getBackend()).pickFolder().catch(() => null);
    if (!path) return;
    useNavStore.getState().openOrganize(path, {
      layout: view.profile.id,
      mode: 'copy',
      locked: true,
      import: {
        rootId: main.id,
        libraryName: library.name,
        rootPath: main.path,
      },
    });
  }

  /** Why nothing dropped can be imported now: no location is connected
   * (the main one's drive is named). `undefined` when one can take it. */
  function importBlockedReason(): string | undefined {
    if (!view?.library) return undefined;
    if (view.locations.some((l) => l.id && l.state === 'online'))
      return undefined;
    const away = view.locations.find((l) => l.main) ?? view.locations[0];
    return away
      ? t('start.library.importNeedsVolume', { name: away.label })
      : t('start.library.importNone');
  }

  /** Files dropped on an empty system: imported by copy into the main
   * location (the first connected one when it is away). */
  function importDrop(token: number) {
    const library = view?.library;
    const into =
      view?.locations.find((l) => l.main && l.state === 'online') ??
      view?.locations.find((l) => l.state === 'online');
    if (!view || !library || !into?.id) return;
    useNavStore.getState().openOrganize(`drop:${token}`, {
      layout: view.profile.id,
      mode: 'copy',
      locked: true,
      import: {
        rootId: into.id,
        libraryName: library.name,
        rootPath: into.path,
      },
      drop: token,
    });
  }

  const imagesShown = imagesOpen && !sheetEntry;
  return (
    <div className="library-shell">
      {imagesShown && <ImagesHeader view={view} searchRef={searchRef} />}
      {!imagesShown && (
        <Toolbar
          view={view}
          searchRef={searchRef}
          onSettings={() => useNavStore.getState().openSettings()}
          onStorage={
            view.library
              ? () => useNavStore.getState().openStorage()
              : undefined
          }
          onFill={() => setOverlay('wizard')}
          onJobs={() => setOverlay('jobs')}
          onReports={() => setOverlay('reports')}
          onDuplicates={() => {
            const root = duplicatesRoot(view);
            if (root !== null) useNavStore.getState().openDuplicates(root);
          }}
          onImport={() => void importHere()}
          misplaced={
            misplaced.action
              ? {
                  frontend: misplaced.action.misplaced.profile,
                  onOpen: () => setMoving(misplaced.action),
                }
              : undefined
          }
          onOrganizeLoose={(root) => {
            useNavStore.getState().openOrganize(root, {
              layout: view.profile.id,
              mode: 'move',
              locked: true,
              flat: view.profile.fitted,
            });
          }}
        />
      )}
      <CollectionMarksContext.Provider value={marks}>
        <div className="library-body">
          <Sidebar
            key={view.generation}
            view={view}
            games={games}
            orphans={orphans.length}
            now={now}
            {...(view.library
              ? { collections: { list: collections, membership, showHidden } }
              : {})}
          />
          {imagesShown && (
            <main className="library-main">
              <ImagesBody
                view={view}
                artTypes={(artTypes ?? []).filter((m) =>
                  view.profile.media.includes(m),
                )}
                onOpenArt={(id, media) => {
                  onOpenArt(id, media);
                  // The slot itself, not the top of the panel.
                  openDrawer('art');
                }}
                onOpenGame={(id) => {
                  select(id);
                  useViewStore.getState().openFullSheet(view.generation, id);
                }}
              />
            </main>
          )}
          <main className="library-main" hidden={imagesShown || undefined}>
            {away.length > 0 && <OfflineBanner away={away} />}
            {misplaced.note ? (
              <MisplacedCoversNote
                location={misplaced.note}
                onOpen={() => setMoving(misplaced.note)}
                onClose={() => redraw((k) => k + 1)}
              />
            ) : (
              view.library && <OtherCoversNote locations={view.locations} />
            )}
            <UpdateBanner />
            {/* «Mostrar juegos que» above the views (D14, Q5); the orphans
              list is add-ons, not games, so it has no chips. */}
            {!orphansOpen && (
              <ContentFilters
                counts={contentCounts}
                shown={visibleGames.length}
              />
            )}
            {filtersOpen && (
              <FilterPanel view={view} facets={facets} devices={deviceCounts} />
            )}
            {openCollection && !gridOpen && (
              <CollectionHeader
                collection={openCollection}
                view={view}
                count={collectionCount(openCollection, membership, showHidden)}
                games={membership.games.get(openCollection.id) ?? []}
              />
            )}
            {gridOpen && view.library && (
              <CollectionsGrid
                view={view}
                collections={collections}
                membership={membership}
              />
            )}
            <div
              hidden={gridOpen && view.library ? true : undefined}
              ref={contentRef}
              className="library-content"
              data-offline={offline ? '' : undefined}
              // Under the full sheet the view is out of reach (tanda B §8.3).
              aria-hidden={sheetEntry ? true : undefined}
              inert={sheetEntry ? true : undefined}
            >
              <CollectionsSurface
                view={view}
                visible={visible}
                byEntry={byEntry}
                membership={membership}
                collections={collections}
                scope={scope}
                multi={MULTI_VIEWS.has(
                  shownView(prefs.view, Boolean(view.library)),
                )}
                onReorder={reorder?.onReorder}
                onStep={reorder?.onStep}
              >
                {content}
              </CollectionsSurface>
            </div>
            {sheetEntry && (
              <GameSheet
                key={`${view.generation}:${sheetEntry.id}`}
                view={view}
                entry={sheetEntry}
                game={byEntry.get(sheetEntry.id)}
                onClose={closeSheet}
                onEditArt={(media) => {
                  // The art workspace lives in the panel: back to the view
                  // with the panel open on that slot.
                  closeFullSheet();
                  onOpenArt(sheetEntry.id, media);
                }}
              />
            )}
          </main>
          {/* The full sheet takes the panel's room too: the panel would only
            repeat the same facts beside it. */}
          {(docked || drawerOpen) && selected && !sheetEntry && (
            <DetailDrawer
              view={view}
              entry={selected}
              game={byEntry.get(selected.id)}
              docked={docked}
              workspaceMedia={workspaceMedia}
              fresh={fresh}
              onClose={() => {
                // Docked, the close button undocks the pane. Either way the
                // button that held the focus is gone: the view takes it back.
                if (docked) setPrefs({ inspector: false });
                closeDrawer();
                if (focusImages()) return;
                document
                  .querySelector<HTMLElement>(
                    '.library-content [data-view-root]',
                  )
                  ?.focus();
              }}
            />
          )}
        </div>
        {view.library && <CollectionsDialogs view={view} games={games} />}
        {view.library && <LibraryPlayDialogs />}
        {view.library && <CheckDialog view={view} />}
        {moving && (
          <MisplacedCoversDialog
            key={view.generation}
            view={view}
            location={moving}
            onClose={() => setMoving(null)}
          />
        )}
      </CollectionMarksContext.Provider>
      {/* With the panel closed the mini player folds into a strip; the
          panel docks its own (extras D19). */}
      {!((docked || drawerOpen) && selected && !sheetEntry) && (
        <MiniPlayer variant="strip" />
      )}
      {imagesShown ? (
        <ImagesStatus view={view} />
      ) : (
        <StatusBar
          total={counts}
          shown={orphansOpen ? counts : shownCounts}
          filtered={!orphansOpen && visibleGames.length !== counts.games}
          games={orphansOpen ? games : visibleGames}
          scanMs={view.scan_ms}
          library={Boolean(view.library)}
        />
      )}
      <QuickLook
        entries={visible}
        systems={view.systems}
        generation={view.generation}
        media={prefs.art}
        previewId={previewId}
        onSelect={(id) => {
          select(id);
          setPreviewId(id);
        }}
        onClose={() => setPreviewId(null)}
      />
      {overlay === 'wizard' && (
        <FillWizard
          view={view}
          visible={visible}
          games={byEntry}
          selectedId={selectedId}
          onClose={closeOverlay}
        />
      )}
      {overlay === 'review' && (
        <ReviewQueue
          view={view}
          onClose={() =>
            // Back to where it was opened: a finished job is in Trabajos.
            setOverlay(
              useJobStore.getState().job?.state === 'done' ? 'jobs' : 'wizard',
            )
          }
        />
      )}
      {overlay === 'jobs' && <JobsPanel view={view} onClose={closeOverlay} />}
      {overlay === 'reports' && (
        <ReportsPanel view={view} onClose={closeOverlay} />
      )}
    </div>
  );
}

/** The views that take ⌘/Shift-click and ⌘A (tanda 3.3 K17). */
const MULTI_VIEWS: ReadonlySet<ViewId> = new Set<ViewId>([
  'covers',
  'details',
  'shelves',
  'showcase',
]);

/** The library view for `prefs.view`; Details also sorts and sizes columns. */
function renderView(
  id: ViewId,
  props: ViewProps,
  details: Pick<DetailsViewProps, 'sort' | 'onSort' | 'setPrefs'>,
): ReactNode {
  switch (id) {
    case 'covers':
      return <CoversView {...props} />;
    case 'details':
      return <DetailsView {...props} {...details} />;
    case 'columns':
      return <ColumnsView {...props} />;
    case 'gallery':
      return <GalleryView {...props} />;
    case 'mounts':
      return <MountsView {...props} />;
    case 'shelves':
      return <ShelvesView {...props} />;
    case 'showcase':
      return <ShowcaseView {...props} />;
  }
}
