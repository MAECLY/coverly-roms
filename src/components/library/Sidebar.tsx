import {
  ChartBar,
  ChevronDown,
  ChevronRight,
  Image as ImageIcon,
  Star,
  Unplug,
} from 'lucide-react';
import {
  useContext,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react';

import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from '@/components/ui/collapsible';
import { SystemIcon } from '@/components/system/SystemIcon';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { LocaleContext } from '@/i18n/core';

import { useT } from '@/i18n/useT';
import { cn, focusRing } from '@/lib/utils';
import type { LibraryView } from '@/ipc/types';
import { fitTabs } from '@/lib/fitTabs';
import { buildFolderTree, type FolderNode } from '@/lib/folderTree';
import { multiLocation } from '@/lib/locations';
import type { Game } from '@/lib/games';
import {
  DATE_BUCKETS,
  dateBucket,
  sameScope,
  type DateBucket,
  type Scope,
} from '@/lib/scope';
import type { CollectionView } from '@/ipc/collectionTypes';
import type { Membership } from '@/stores/collectionsStore';
import { useCollectionsUiStore } from '@/stores/collectionsUiStore';
import { useImagesStore } from '@/stores/imagesStore';
import { useNavStore } from '@/stores/navStore';
import { useViewStore } from '@/stores/viewStore';

import {
  CollectionsTab,
  PinnedCollections,
} from './collections/CollectionsTab';

type Tab = 'folders' | 'systems' | 'date' | 'locations' | 'collections' | 'all';

/** The trigger's own classes, shared by the tab and its hidden measure. */
const TAB_CLASS = 'shrink-0 justify-center px-1 text-caption';

/**
 * The room of the tab row and each label's natural width, read from a
 * hidden copy of the labels (they never truncate) and kept current with a
 * ResizeObserver: a window resize, the language or the location tab
 * coming or going.
 */
function useTabRoom(deps: readonly unknown[]) {
  const row = useRef<HTMLDivElement>(null);
  const measures = useRef<HTMLDivElement>(null);
  const [room, setRoom] = useState({
    available: 0,
    more: 0,
    widths: {} as Record<string, number>,
  });
  useLayoutEffect(() => {
    const read = () => {
      const r = row.current;
      const m = measures.current;
      if (!r || !m) return;
      const widths: Record<string, number> = {};
      let more = 0;
      for (const el of Array.from(m.children) as HTMLElement[]) {
        // `scrollWidth` (whole pixels, rounded): one more keeps a label
        // that measures 60.5 from being cut by half a pixel.
        const w = el.scrollWidth > 0 ? el.scrollWidth + 1 : 0;
        if (el.dataset.tabMeasure) widths[el.dataset.tabMeasure] = w;
        else if (el.dataset.moreMeasure !== undefined) more = w;
      }
      const cs = getComputedStyle(r);
      const pad =
        (parseFloat(cs.paddingLeft) || 0) + (parseFloat(cs.paddingRight) || 0);
      const available = Math.floor(r.getBoundingClientRect().width - pad);
      setRoom((now) =>
        now.available === available &&
        now.more === more &&
        JSON.stringify(now.widths) === JSON.stringify(widths)
          ? now
          : { available, more, widths },
      );
    };
    read();
    if (typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(read);
    if (row.current) observer.observe(row.current);
    if (measures.current) observer.observe(measures.current);
    return () => observer.disconnect();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, deps);
  return { row, measures, room };
}
const TABS: readonly Tab[] = [
  'folders',
  'systems',
  'date',
  'locations',
  'collections',
  'all',
];

/** The tabs a library shows: «Ubicaciones» with two locations (A.2
 * D46), «Colecciones» in library mode (tanda 3.3). */
function tabsFor(multi: boolean, collections: boolean): readonly Tab[] {
  return TABS.filter(
    (x) => (multi || x !== 'locations') && (collections || x !== 'collections'),
  );
}

function tabOf(scope: Scope): Tab {
  switch (scope.kind) {
    case 'location':
      return 'locations';
    case 'folder':
      return 'folders';
    case 'system':
      return 'systems';
    case 'date':
      return 'date';
    case 'collection':
      return 'collections';
    case 'all':
    case 'orphans':
    case 'recent':
    case 'continue':
      return 'all';
  }
}

/** Folders on the single-child chain from the root start expanded. */
function initialExpanded(root: FolderNode): Set<string> {
  const open = new Set<string>();
  let node = root;
  while (node.children.length === 1) {
    const only = node.children[0]!;
    open.add(only.key ?? only.path);
    node = only;
  }
  return open;
}

/**
 * Library navigation. Every count is an unfiltered library total of games
 * (addon views D4: a game is 1, its revisions, updates and DLC are not
 * counted, add-ons without their game have their own entry); the search
 * and filters only change the status bar and the filter panel facets.
 */
export function Sidebar({
  view,
  games,
  orphans,
  now,
  collections,
}: {
  view: LibraryView;
  /** Library mode (tanda 3.3): the collections and who is in them. */
  collections?: {
    list: readonly CollectionView[];
    membership: Membership;
    showHidden: boolean;
  };
  /** Every game of the library that is not an orphan add-on. */
  games: readonly Game[];
  /** How many add-ons have no game in their folder (D13). */
  orphans: number;
  now: number;
}) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const n = useMemo(() => new Intl.NumberFormat(locale), [locale]);
  const scope = useViewStore((s) => s.scope);
  const setScope = useViewStore((s) => s.setScope);
  const setSort = useViewStore((s) => s.setSort);
  const [tab, setTab] = useState<Tab>(() => tabOf(scope));
  const imagesOpen = useImagesStore((s) => s.open);
  const imageCount = useImagesStore((s) => s.count);
  // The location tab, facet and grouping need two locations (A.2 D46).
  const multi = multiLocation(view);
  const hasCollections = collections !== undefined;
  const tabs = useMemo(
    () => tabsFor(multi, hasCollections),
    [multi, hasCollections],
  );
  const shownTab = tabs.includes(tab) ? tab : 'all';
  // One row of tabs (A.2 follow-up): those that do not fit go under
  // «Más», the open one always stays in the row.
  const { row, measures, room } = useTabRoom([locale, tabs.length]);
  const fit = fitTabs(
    tabs,
    tabs.map((id) => room.widths[id] ?? 0),
    room.available,
    room.more,
    shownTab,
  );
  // Each game by its representative (default) file.
  const entries = useMemo(() => games.map((g) => g.entry), [games]);
  const treeOpts = useMemo(
    () => ({
      byLocation: multi,
      labels: view.locations.map((l) => l.label),
    }),
    [multi, view.locations],
  );
  const tree = useMemo(
    () => buildFolderTree(entries, treeOpts),
    [entries, treeOpts],
  );
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(() =>
    initialExpanded(buildFolderTree(entries, treeOpts)),
  );
  const locationTotals = useMemo(() => {
    const counts = new Map<number, number>();
    for (const e of entries) {
      const k = e.location ?? 0;
      counts.set(k, (counts.get(k) ?? 0) + 1);
    }
    return counts;
  }, [entries]);
  const systemTotals = useMemo(() => {
    const counts = new Map<number, number>();
    for (const e of entries)
      counts.set(e.system, (counts.get(e.system) ?? 0) + 1);
    return counts;
  }, [entries]);
  const buckets = useMemo(() => {
    const counts: Record<DateBucket, number> = {
      week: 0,
      month: 0,
      year: 0,
      older: 0,
    };
    for (const e of entries) counts[dateBucket(e.mtime, now)] += 1;
    return counts;
  }, [entries, now]);

  function choose(target: Scope) {
    setScope(target);
    useCollectionsUiStore.getState().setGridOpen(false);
    useImagesStore.getState().setOpen(false);
    if (target.kind === 'date') setSort({ key: 'mtime', dir: 'desc' });
  }

  function activate(id: Tab) {
    setTab(id);
    if (id === 'all') choose({ kind: 'all' });
  }

  function toggle(path: string) {
    setExpanded((prev) => {
      const next = new Set(prev);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
  }

  const scopeButton = (
    target: Scope,
    label: string,
    count: number,
    icon?: ReactNode,
    extra?: { note?: string; muted?: boolean; description?: string },
  ) => (
    <Button
      variant="ghost"
      className={cn(
        'h-auto min-h-control-sm w-full min-w-0 flex-1 justify-between gap-2 px-3 py-1 text-left font-normal',
        'aria-[current=true]:bg-cr-primary-subtle aria-[current=true]:font-semibold aria-[current=true]:text-cr-primary-subtle-fg',
        extra?.muted && 'text-cr-text-secondary',
      )}
      aria-current={
        !imagesOpen && sameScope(scope, target) ? 'true' : undefined
      }
      aria-description={extra?.description}
      onClick={() => choose(target)}
    >
      <span className="flex min-w-0 items-center gap-1.5">
        {icon}
        <span className="flex min-w-0 flex-col">
          <span className="truncate" title={label}>
            {label}
          </span>
          {extra?.note && (
            <span className="truncate text-caption text-cr-text-secondary">
              {extra.note}
            </span>
          )}
        </span>
      </span>
      <Badge mono className="bg-transparent px-0">
        {n.format(count)}
      </Badge>
    </Button>
  );

  /** A location's row: star for the main one, unplug and «No conectada»
   * for one whose drive is away, muted (library A.2 §24.1). */
  function locationRow(index: number, target: Scope, count: number) {
    const loc = view.locations[index];
    const label = loc?.label ?? String(index);
    const away = loc !== undefined && loc.state !== 'online';
    const icon = away ? (
      <Unplug aria-hidden className="size-4 shrink-0" />
    ) : loc?.main ? (
      <Star
        aria-hidden
        className="size-4 shrink-0 fill-current text-cr-primary"
      />
    ) : (
      <span className="size-4 shrink-0" aria-hidden="true" />
    );
    return scopeButton(target, label, count, icon, {
      muted: away,
      ...(away && {
        note: t('library.locationOffline'),
        description: t('library.awayEntry', { volume: label }),
      }),
    });
  }

  function folderScope(node: FolderNode): Scope {
    return node.location === undefined
      ? { kind: 'folder', path: node.path }
      : node.isLocation
        ? { kind: 'location', location: node.location }
        : { kind: 'folder', path: node.path, location: node.location };
  }

  function folder(node: FolderNode, depth: number): ReactNode {
    const indent = { paddingLeft: `${depth * 0.75}rem` };
    const id = node.key ?? node.path;
    const row = node.isLocation
      ? locationRow(node.location!, folderScope(node), node.count)
      : scopeButton(folderScope(node), node.name, node.count);
    if (node.children.length === 0) {
      return (
        <li key={id}>
          <div className="flex items-center" style={indent}>
            <span className="size-7 shrink-0" aria-hidden="true" />
            {row}
          </div>
        </li>
      );
    }
    const open = expanded.has(id);
    return (
      <li key={id}>
        <Collapsible open={open} onOpenChange={() => toggle(id)}>
          <div className="flex items-center" style={indent}>
            <CollapsibleTrigger asChild>
              <Button
                variant="ghost"
                size="icon-sm"
                className="group text-cr-text-secondary"
                aria-label={t(open ? 'sidebar.collapse' : 'sidebar.expand', {
                  name: node.name,
                })}
              >
                <ChevronRight
                  aria-hidden
                  className="transition-transform duration-fast group-data-[state=open]:rotate-90 motion-reduce:transition-none"
                />
              </Button>
            </CollapsibleTrigger>
            {row}
          </div>
          <CollapsibleContent asChild>
            <ul className="m-0 list-none p-0">
              {node.children.map((c) => folder(c, depth + 1))}
            </ul>
          </CollapsibleContent>
        </Collapsible>
      </li>
    );
  }

  const panel = (id: Tab): ReactNode => {
    switch (id) {
      case 'all':
        return (
          <li>
            {scopeButton({ kind: 'all' }, t('views.allGames'), games.length)}
          </li>
        );
      case 'systems':
        // A library lists its empty system folders too, muted (A.2 D52).
        return view.systems
          .filter(
            (s) =>
              (systemTotals.get(s.index) ?? 0) > 0 ||
              (view.library != null && s.roms === 0),
          )
          .map((s) => (
            <li key={s.index}>
              {scopeButton(
                { kind: 'system', system: s.index },
                s.name,
                systemTotals.get(s.index) ?? 0,
                <SystemIcon systemId={s.system_id} size={16} />,
                s.roms === 0 ? { muted: true } : undefined,
              )}
            </li>
          ));
      case 'date':
        return DATE_BUCKETS.map((b) => (
          <li key={b}>
            {scopeButton(
              { kind: 'date', bucket: b },
              t(`date.${b}`),
              buckets[b],
            )}
          </li>
        ));
      case 'folders':
        return tree.children.map((c) => folder(c, 0));
      case 'collections':
        return collections ? (
          <CollectionsTab
            collections={collections.list}
            membership={collections.membership}
            showHidden={collections.showHidden}
            scope={scope}
            onChoose={choose}
          />
        ) : null;
      case 'locations':
        return [
          <li key="all">
            {scopeButton(
              { kind: 'all' },
              t('views.allLocations'),
              games.length,
              <span className="size-4 shrink-0" aria-hidden="true" />,
            )}
          </li>,
          ...view.locations.map((l) => (
            <li key={l.index}>
              {locationRow(
                l.index,
                { kind: 'location', location: l.index },
                locationTotals.get(l.index) ?? 0,
              )}
            </li>
          )),
          ...(view.library
            ? [
                <li key="storage" className="px-1 pt-2">
                  <Button
                    variant="link"
                    size="sm"
                    onClick={() => useNavStore.getState().openStorage()}
                  >
                    <ChartBar aria-hidden />
                    {t('storage.open')}
                  </Button>
                </li>,
              ]
            : []),
        ];
    }
  };

  return (
    <nav className="sidebar" aria-label={t('sidebar.label')}>
      {collections && (
        <PinnedCollections
          collections={collections.list}
          membership={collections.membership}
          showHidden={collections.showHidden}
          scope={scope}
          onChoose={choose}
        />
      )}
      <Tabs
        value={shownTab}
        onValueChange={(v) => activate(v as Tab)}
        className="min-h-0 flex-1 gap-0"
      >
        <div
          ref={row}
          data-tab-row=""
          className="relative flex min-w-0 items-end border-b border-cr-border px-1"
        >
          <TabsList
            aria-label={t('sidebar.label')}
            className="min-w-0 flex-nowrap border-b-0 data-[orientation=horizontal]:gap-0 data-[orientation=horizontal]:border-b-0"
          >
            {fit.shown.map((id) => (
              <TabsTrigger
                key={id}
                value={id}
                className={cn(
                  TAB_CLASS,
                  'data-[orientation=horizontal]:after:inset-x-0.5',
                )}
              >
                {t(`views.${id}`)}
              </TabsTrigger>
            ))}
          </TabsList>
          {fit.more.length > 0 && (
            <DropdownMenu>
              <DropdownMenuTrigger
                aria-label={t('sidebar.more')}
                className={cn(
                  'ml-auto inline-flex h-control shrink-0 items-center gap-0.5 rounded-sm px-1.5 text-caption font-medium text-cr-text-secondary',
                  'transition-colors duration-fast ease-standard hover:text-cr-text',
                  focusRing,
                  'focus-visible:outline-offset-0',
                )}
              >
                {t('sidebar.moreShort')}
                <ChevronDown aria-hidden className="size-3.5" />
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end">
                {fit.more.map((id) => (
                  <DropdownMenuItem key={id} onSelect={() => activate(id)}>
                    {t(`views.${id}`)}
                  </DropdownMenuItem>
                ))}
              </DropdownMenuContent>
            </DropdownMenu>
          )}
          <div
            ref={measures}
            aria-hidden
            className="pointer-events-none invisible absolute left-0 top-0 flex whitespace-nowrap font-medium"
          >
            {tabs.map((id) => (
              <span
                key={id}
                data-tab-measure={id}
                className={cn(TAB_CLASS, 'inline-flex')}
              >
                {t(`views.${id}`)}
              </span>
            ))}
            <span
              data-more-measure=""
              className="inline-flex shrink-0 items-center gap-0.5 px-1.5 text-caption"
            >
              {t('sidebar.moreShort')}
              <span className="size-3.5" />
            </span>
          </div>
        </div>
        {tabs.map((id) => (
          <TabsContent
            key={id}
            value={id}
            className="min-h-0 flex-1 overflow-auto px-1 py-2"
          >
            <ul className="m-0 grid list-none grid-cols-[minmax(0,1fr)] gap-px p-0">
              {panel(id)}
            </ul>
          </TabsContent>
        ))}
      </Tabs>
      <ul className="m-0 grid list-none grid-cols-[minmax(0,1fr)] border-t border-cr-border p-1">
        <li>
          <Button
            variant="ghost"
            className="h-auto min-h-control-sm w-full min-w-0 justify-between gap-2 px-3 py-1 text-left font-normal aria-[current=true]:bg-cr-primary-subtle aria-[current=true]:font-semibold aria-[current=true]:text-cr-primary-subtle-fg"
            aria-current={imagesOpen ? 'true' : undefined}
            onClick={() => {
              useCollectionsUiStore.getState().setGridOpen(false);
              useImagesStore.getState().setOpen(true);
            }}
          >
            <span className="flex min-w-0 items-center gap-1.5">
              <ImageIcon aria-hidden className="size-4 shrink-0" />
              {t('images.title')}
            </span>
            {imageCount !== null && (
              <Badge mono className="bg-transparent px-0">
                {n.format(imageCount)}
              </Badge>
            )}
          </Button>
        </li>
      </ul>
      {orphans > 0 && (
        // Under the views, whatever tab is open (D13): updates and DLC
        // whose game is not in their folder. Gone with the last of them.
        <ul className="m-0 grid list-none grid-cols-[minmax(0,1fr)] border-t border-cr-border p-1">
          <li>
            {scopeButton({ kind: 'orphans' }, t('orphans.title'), orphans)}
          </li>
        </ul>
      )}
    </nav>
  );
}
