import {
  anchorIndex,
  entryDomId,
  firstIndexOf,
  useSelectionStore,
} from '@/stores/selectionStore';
import { useVirtualizer } from '@tanstack/react-virtual';
import {
  useCallback,
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
} from 'react';

import { Button } from '@/components/ui/button';
import {
  SegmentedControl,
  SegmentedControlItem,
} from '@/components/ui/toggle-group';
import { useActiveRange } from '@/hooks/useActiveRange';
import { useElementSize } from '@/hooks/useElementSize';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import {
  LEGACY_MEDIA,
  REGIONS,
  type EntryView,
  type LegacyMedia as Media,
  type SystemView,
} from '@/ipc/types';
import { COVER_GAP, metrics as coverMetrics } from '@/lib/coverSizes';
import { hasFreshChild } from '@/lib/games';
import { groupEntries, sectionLabel, type Section } from '@/lib/grouping';
import { nearestByLeft } from '@/lib/keyboardNav';
import {
  EMPTY_SHELF_STRIP_H,
  SHELF_LIMIT,
  emptyShelfHeight,
  seeAllTarget,
  shelfBoxWidth,
  shelfDlc,
  shelfHeight,
  shelfOfIndex,
} from '@/lib/shelves';
import { useReducedMotion } from '@/lib/useReducedMotion';
import { cn } from '@/lib/utils';
import {
  SHELF_ADDONS_IDS,
  type CoverSize,
  type ShelfAddons,
} from '@/lib/viewPrefs';
import { useFilterStore } from '@/stores/filterStore';
import { useViewStore } from '@/stores/viewStore';

import { CoverTile, type TileSystemMark } from './CoverTile';
import { SECTION_ROW_H, SectionHeaderRow } from './SectionHeaderRow';
import { entryIdOf, type ViewContent, type ViewProps } from './types';
import { useViewKeys } from './useViewKeys';

const GAP = COVER_GAP;

/** Narrow to a shelf's games and show them in Covers. */
function openSeeAll(section: Section, systems: readonly SystemView[]): void {
  const target = seeAllTarget(section, systems);
  const view = useViewStore.getState();
  const filters = useFilterStore.getState();
  if (target.scope) view.setScope(target.scope);
  if (target.art) filters.setArt(target.art);
  if (target.region) {
    const region = target.region;
    useFilterStore.setState((s) => ({
      filters: { ...s.filters, regions: [region] },
    }));
  }
  view.setView('covers');
}

interface ShelfProps {
  section: Section;
  shelfIndex: number;
  entries: readonly EntryView[];
  systems: readonly SystemView[];
  generation: number;
  art: Media;
  size: CoverSize;
  systemMark: TileSystemMark;
  /** The highlighted game, or null while a "See all" cell is active. */
  selectedId: number | null;
  /** The cell to keep rendered and in view, -1 for none. */
  activeCell: number;
  width: number;
  seeAllId: string;
  savedLeft: number;
  onScrolled(key: string, left: number): void;
  style: CSSProperties;
  /** The games behind the entries (part C), if any. */
  content: ViewContent | undefined;
  /** Where each box's DLC stand (§8.7). */
  addons: ShelfAddons;
  /** Edges fan out on hover and selection (no reduced motion). */
  fan: boolean;
  /** id → first index in `entries` (a game may sit on two shelves). */
  indexOf: ReadonlyMap<number, number>;
  /** The Vitrina's additions, if any. */
  extras: ShelfExtras | undefined;
}

/** What the Vitrina adds to Estantes (tanda 3.3 K14): its own shelves,
 * kept even when empty, with a menu in each header. */
export interface ShelfExtras {
  /** The grid's name. */
  label: string;
  /** Beside «Ver todo» in shelf `index`'s header. */
  header(section: Section, index: number): ReactNode;
  /** The line an empty shelf shows. */
  empty(section: Section): string;
  /** Alt+↑/↓ on the grid: move the active shelf. */
  onMove?(index: number, dir: -1 | 1): void;
  /** A line on a tile's art (the time since a game was last played). */
  caption?(section: Section, entry: EntryView): string | undefined;
}

export type ShelvesViewProps = ViewProps & {
  shelfExtras?: ShelfExtras | undefined;
};

/** One shelf: the shelf-rule header with its "See all", over a strip of
 *  tiles that scrolls sideways on its own and is virtualised. */
function Shelf({
  section,
  shelfIndex,
  entries,
  systems,
  generation,
  art,
  size,
  systemMark,
  selectedId,
  activeCell,
  width,
  seeAllId,
  savedLeft,
  onScrolled,
  style,
  content,
  addons,
  fan,
  indexOf,
  extras,
}: ShelfProps) {
  // Multiple selection (tanda 3.3 K17).
  const multi = useSelectionStore((st) => st.selected);
  const t = useT();
  const locale = useContext(LocaleContext);
  const contentLine = content?.line === true;
  const metrics = coverMetrics(size, contentLine);
  const shown = Math.min(section.count, SHELF_LIMIT);
  const more = section.count > SHELF_LIMIT;
  const cells = shown + (more ? 1 : 0);
  const count = section.count.toLocaleString(locale);
  const group = sectionLabel(section, t);
  const stripRef = useRef<HTMLDivElement | null>(null);
  const rangeExtractor = useActiveRange(activeCell, null);
  // A box with its DLC beside it is wider than a tile (§8.7).
  const byEntry = content?.byEntry;
  const cellW = useCallback(
    (i: number) => {
      const entry = i < shown ? entries[section.start + i] : undefined;
      const dlc = entry ? shelfDlc(byEntry?.get(entry.id)) : 0;
      return shelfBoxWidth(size, addons, dlc) + GAP;
    },
    [entries, section.start, shown, byEntry, size, addons],
  );
  const getItemKey = useCallback(
    (i: number) =>
      i < shown ? (entries[section.start + i]?.id ?? i) : 'see-all',
    [entries, section.start, shown],
  );
  // eslint-disable-next-line react-hooks/incompatible-library -- TanStack Virtual is not memoisable by the React Compiler
  const virtualizer = useVirtualizer({
    horizontal: true,
    count: cells,
    getScrollElement: () => stripRef.current,
    estimateSize: cellW,
    paddingStart: GAP,
    paddingEnd: GAP,
    overscan: 2,
    getItemKey,
    rangeExtractor,
    initialOffset: savedLeft,
    initialRect: { width, height: metrics.tileH + 2 * GAP },
  });

  // A shelf scrolled back into view comes back where it was left.
  useLayoutEffect(() => {
    const el = stripRef.current;
    if (el && savedLeft > 0) el.scrollLeft = savedLeft;
    // Only on mount: later scrolls are the user's.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    if (activeCell >= 0)
      virtualizer.scrollToIndex(activeCell, { align: 'auto' });
  }, [activeCell, virtualizer]);

  // When the shelf narrows (the details pane opens beside it), bring the
  // active cell back into view once the strip has its new width.
  const lastWidth = useRef(width);
  useEffect(() => {
    if (lastWidth.current === width) return;
    lastWidth.current = width;
    if (activeCell < 0) return;
    const frame = requestAnimationFrame(() =>
      virtualizer.scrollToIndex(activeCell, { align: 'auto' }),
    );
    return () => cancelAnimationFrame(frame);
  }, [width, activeCell, virtualizer]);

  return (
    <div
      role="rowgroup"
      className="shelf"
      data-shelf-index={shelfIndex}
      data-shelf-key={section.key}
      style={style}
    >
      <SectionHeaderRow
        section={section}
        colSpan={Math.max(1, cells)}
        rowIndex={shelfIndex * 2}
        style={{ position: 'relative', height: SECTION_ROW_H }}
      >
        {extras?.header(section, shelfIndex)}
        <Button
          variant="link"
          size="sm"
          className="shelf__see-all"
          // Not a Tab stop: Tab leaves the view (spec §B.8). The "See all"
          // cell at the end of a long shelf is the keyboard's way in.
          tabIndex={-1}
          aria-label={t('layouts.seeAllIn', { n: count, group })}
          onClick={() => openSeeAll(section, systems)}
        >
          {t('layouts.seeAll')}
        </Button>
      </SectionHeaderRow>
      <div
        ref={stripRef}
        role="row"
        aria-rowindex={shelfIndex * 2 + 2}
        className="shelf__strip"
        // Chromium (WebView2) makes a scroller with no focusable child a
        // Tab stop; the grid owns focus, so the strip never takes it.
        tabIndex={-1}
        style={{
          height:
            cells === 0 && extras
              ? EMPTY_SHELF_STRIP_H
              : metrics.tileH + 2 * GAP,
        }}
        onScroll={(ev) => onScrolled(section.key, ev.currentTarget.scrollLeft)}
      >
        {cells === 0 && extras && (
          <p className="shelf__empty">{extras.empty(section)}</p>
        )}
        <div
          className="shelf__track"
          style={{ width: virtualizer.getTotalSize() }}
        >
          {virtualizer.getVirtualItems().map((item) => {
            const at: CSSProperties = {
              position: 'absolute',
              top: GAP,
              left: 0,
              transform: `translateX(${item.start}px)`,
            };
            if (item.index >= shown) {
              return (
                <div
                  key={item.key}
                  id={seeAllId}
                  role="gridcell"
                  aria-colindex={item.index + 1}
                  aria-selected={activeCell === item.index}
                  aria-label={t('layouts.seeAllCount', { n: count })}
                  data-see-all="true"
                  className={cn(
                    'shelf__more',
                    (size === 'xs' || size === 's') && 'shelf__more--small',
                  )}
                  style={{
                    ...at,
                    width: metrics.tileW,
                    height: metrics.tileH,
                  }}
                >
                  <span aria-hidden="true" className="shelf__more-count">
                    {count}
                  </span>
                  <span aria-hidden="true" className="shelf__more-label">
                    {t('layouts.seeAll')}
                  </span>
                </div>
              );
            }
            const index = section.start + item.index;
            const entry = entries[index];
            if (!entry) return null;
            const game = byEntry?.get(entry.id);
            return (
              <CoverTile
                key={item.key}
                entry={entry}
                system={systems[entry.system]}
                generation={generation}
                art={art}
                size={size}
                selected={entry.id === selectedId || multi.has(entry.id)}
                domId={entryDomId(entry.id, index, indexOf)}
                index={index}
                systemMark={systemMark}
                colIndex={item.index + 1}
                style={at}
                game={game}
                contentLine={contentLine}
                isNew={
                  game !== undefined && hasFreshChild(game, content?.fresh)
                }
                shelf={{ mode: addons, fan }}
                caption={extras?.caption?.(section, entry)}
              />
            );
          })}
        </div>
      </div>
    </div>
  );
}

/**
 * Shelves (⌘6): one shelf per group (by system unless another grouping is
 * chosen), each a sideways strip of at most 60 covers ending in "See all".
 * ←/→ move along a shelf; ↑/↓ go to the game in the next shelf whose left
 * edge is nearest on screen, since every shelf keeps its own scroll.
 */
export function ShelvesView({
  entries: input,
  sections: inputSections,
  prefs,
  systems,
  generation,
  selectedId,
  onSelect,
  onOpen,
  onPreview,
  content,
  shelfExtras,
}: ShelvesViewProps) {
  const t = useT();
  const baseId = useId();
  const setPrefs = useViewStore((s) => s.setPrefs);
  const reduced = useReducedMotion();
  const stop = prefs.coverSize;
  const addons = prefs.shelfAddons;
  const contentLine = content?.line === true;
  const groupBy = prefs.groupBy === 'none' ? 'system' : prefs.groupBy;
  // Shelves are always grouped: ungrouped is shown by system (spec §B.5).
  const { entries, sections } = useMemo(() => {
    // The Vitrina brings its own shelves, empty ones too (K15).
    if (shelfExtras) return { entries: input, sections: inputSections };
    const grouped =
      prefs.groupBy === 'none'
        ? groupEntries(input, 'system', {
            systems,
            regionOrder: REGIONS,
            artMedia: LEGACY_MEDIA,
          })
        : { ordered: input, sections: inputSections };
    return {
      entries: grouped.ordered,
      sections: grouped.sections.filter((s) => s.count > 0),
    };
  }, [input, inputSections, prefs.groupBy, systems, shelfExtras]);
  const systemMark: TileSystemMark =
    groupBy === 'system' && !shelfExtras ? 'none' : 'badge';

  const [ref, size, element] = useElementSize<HTMLDivElement>();
  const shelfH = shelfHeight(stop, contentLine);
  // An empty Vitrina shelf folds to one line (its text and drop target).
  const heightOf = (i: number) =>
    shelfExtras && sections[i]?.count === 0 ? emptyShelfHeight() : shelfH;
  // The «Complementos» choice shows only when some box has DLC.
  const byEntry = content?.byEntry;
  const anyDlc = useMemo(
    () =>
      byEntry !== undefined &&
      entries.some((e) => shelfDlc(byEntry.get(e.id)) > 0),
    [entries, byEntry],
  );
  const pageShelves = Math.max(1, Math.floor(size.height / shelfH));
  // A game may sit on two shelves (group by collection, K12): the
  // keyboard's copy is the active one.
  const indexOf = useMemo(() => firstIndexOf(entries), [entries]);
  const activeIndex = useSelectionStore((st) => st.activeIndex);
  const selectedIndex = anchorIndex(entries, selectedId, indexOf, activeIndex);
  const activeShelf =
    selectedIndex < 0 ? -1 : shelfOfIndex(sections, selectedIndex);
  const activePos =
    activeShelf < 0 ? -1 : selectedIndex - sections[activeShelf]!.start;

  // A "See all" cell is not a game: it is active only until the selection
  // moves on.
  const [seeAll, setSeeAll] = useState<{
    shelf: number;
    forId: number | null;
  } | null>(null);
  const seeAllShelf =
    seeAll && seeAll.forId === selectedId && seeAll.shelf < sections.length
      ? seeAll.shelf
      : null;
  const cursorShelf = seeAllShelf ?? activeShelf;
  const seeAllId = (shelf: number) => `${baseId}-all-${shelf}`;

  const scrollLefts = useRef(new Map<string, number>());
  const onScrolled = useCallback((key: string, left: number) => {
    scrollLefts.current.set(key, left);
  }, []);

  const rangeExtractor = useActiveRange(cursorShelf, null);
  const getItemKey = useCallback(
    (i: number) =>
      `${sections[i]?.key ?? i}:${stop}:${contentLine ? 'c' : ''}:${addons}:${sections[i]?.count === 0 ? 'e' : ''}`,
    [sections, stop, contentLine, addons],
  );
  // eslint-disable-next-line react-hooks/incompatible-library -- TanStack Virtual is not memoisable by the React Compiler
  const virtualizer = useVirtualizer({
    count: sections.length,
    getScrollElement: () => element.current,
    estimateSize: heightOf,
    overscan: 1,
    getItemKey,
    rangeExtractor,
    initialRect: size,
  });

  const keys = useViewKeys({
    entries,
    sections,
    selectedIndex,
    onSelect,
    onOpen,
    onPreview,
    // Type-ahead never lands past a shelf's 60th game, where it would
    // select a game no shelf shows.
    canLand: (i) => {
      const shelf = sections[shelfOfIndex(sections, i)];
      return shelf !== undefined && i - shelf.start < SHELF_LIMIT;
    },
    scrollToIndex: (i) => {
      const shelf = shelfOfIndex(sections, i);
      if (shelf >= 0) virtualizer.scrollToIndex(shelf, { align: 'auto' });
    },
    move: (key) => {
      const first = sections[0];
      if (!first) return null;
      if (activeShelf < 0) {
        return ['ArrowRight', 'ArrowLeft', 'Home', 'End'].includes(key)
          ? first.start
          : null;
      }
      const section = sections[activeShelf]!;
      const shown = Math.min(section.count, SHELF_LIMIT);
      const pos = Math.min(activePos, shown - 1);
      switch (key) {
        case 'ArrowRight':
          return pos + 1 < shown ? section.start + pos + 1 : null;
        case 'ArrowLeft':
          return pos > 0 ? section.start + pos - 1 : null;
        case 'Home':
          return section.start;
        case 'End':
          return section.start + shown - 1;
        default:
          return null;
      }
    },
  });

  function selectEntry(index: number) {
    const entry = entries[index];
    setSeeAll(null);
    if (entry) {
      onSelect(entry.id);
      useSelectionStore.getState().setActiveIndex(index);
    }
  }

  /** ↑/↓ (and Page keys): onto shelf `to`, at the cell whose left edge is
   *  nearest the current one on screen, or the same position if the shelf
   *  is not rendered. */
  function moveToShelf(to: number, nearest: boolean) {
    const target = sections[to];
    if (!target) return;
    const current = document.getElementById(
      seeAllShelf !== null
        ? seeAllId(seeAllShelf)
        : selectedId === null
          ? ''
          : entryDomId(selectedId, selectedIndex, indexOf),
    );
    const shelfEl = element.current?.querySelector(
      `[data-shelf-index="${to}"]`,
    );
    const candidates = shelfEl
      ? [...shelfEl.querySelectorAll<HTMLElement>('[role="gridcell"]')]
      : [];
    if (nearest && current && candidates.length > 0) {
      const left = current.getBoundingClientRect().left;
      const hit =
        candidates[
          nearestByLeft(
            left,
            candidates.map((c) => c.getBoundingClientRect().left),
          )
        ];
      if (hit?.dataset.seeAll) {
        setSeeAll({ shelf: to, forId: selectedId });
        virtualizer.scrollToIndex(to, { align: 'auto' });
        return;
      }
      const id = entryIdOf(hit ?? null);
      if (id !== null) {
        setSeeAll(null);
        onSelect(id);
        const at = hit?.getAttribute('data-entry-index');
        if (at != null) useSelectionStore.getState().setActiveIndex(Number(at));
        return;
      }
    }
    const shown = Math.min(target.count, SHELF_LIMIT);
    const pos = seeAllShelf !== null ? shown - 1 : Math.max(0, activePos);
    selectEntry(target.start + Math.min(pos, shown - 1));
  }

  function onKeyDown(ev: KeyboardEvent<HTMLDivElement>) {
    if (ev.target !== ev.currentTarget || ev.key === 'Tab') return;
    const plain = !ev.altKey && !ev.ctrlKey && !ev.metaKey;
    const vertical: Readonly<Record<string, number>> = {
      ArrowDown: 1,
      ArrowUp: -1,
      PageDown: pageShelves,
      PageUp: -pageShelves,
    };
    const step = vertical[ev.key];
    if (plain && step !== undefined) {
      ev.preventDefault();
      if (cursorShelf < 0) {
        const first = sections.find((x) => x.count > 0);
        if (first) selectEntry(first.start);
        return;
      }
      let to = Math.min(sections.length - 1, Math.max(0, cursorShelf + step));
      // An empty Vitrina shelf has nothing to land on: go past it.
      const dir = step > 0 ? 1 : -1;
      while (to !== cursorShelf && sections[to]?.count === 0) to -= dir;
      if (to !== cursorShelf) moveToShelf(to, Math.abs(step) === 1);
      return;
    }
    if (
      shelfExtras?.onMove &&
      ev.altKey &&
      !ev.ctrlKey &&
      !ev.metaKey &&
      (ev.key === 'ArrowUp' || ev.key === 'ArrowDown') &&
      cursorShelf >= 0
    ) {
      ev.preventDefault();
      shelfExtras.onMove(cursorShelf, ev.key === 'ArrowUp' ? -1 : 1);
      return;
    }
    if (plain && seeAllShelf !== null) {
      const section = sections[seeAllShelf]!;
      const shown = Math.min(section.count, SHELF_LIMIT);
      switch (ev.key) {
        case 'Enter':
          ev.preventDefault();
          openSeeAll(section, systems);
          return;
        case 'ArrowLeft':
          ev.preventDefault();
          selectEntry(section.start + shown - 1);
          return;
        case 'Home':
          ev.preventDefault();
          selectEntry(section.start);
          return;
        case 'ArrowRight':
        case 'End':
        case ' ':
          // The last cell; nothing to preview.
          ev.preventDefault();
          return;
      }
    }
    if (plain && activeShelf >= 0 && seeAllShelf === null) {
      const section = sections[activeShelf]!;
      const shown = Math.min(section.count, SHELF_LIMIT);
      const last = activePos >= shown - 1;
      if (
        section.count > SHELF_LIMIT &&
        (ev.key === 'End' || (ev.key === 'ArrowRight' && last))
      ) {
        ev.preventDefault();
        setSeeAll({ shelf: activeShelf, forId: selectedId });
        return;
      }
    }
    if (seeAllShelf !== null) setSeeAll(null);
    keys(ev);
  }

  function onClick(ev: MouseEvent<HTMLDivElement>) {
    // The "See all" cell: the grid handles its click, as it does a tile's.
    const more =
      ev.target instanceof Element
        ? ev.target.closest('[data-see-all]')?.closest('[data-shelf-index]')
        : null;
    const shelf = sections[Number(more?.getAttribute('data-shelf-index'))];
    if (more && shelf) {
      openSeeAll(shelf, systems);
      return;
    }
    const id = entryIdOf(ev.target);
    if (id !== null) {
      setSeeAll(null);
      // The add-on summary opens the panel at its Versión section (§8.2).
      const onVersion = content?.onOpenVersion;
      const summary =
        ev.target instanceof Element &&
        ev.target.closest('[data-open-version]') !== null;
      if (summary && onVersion) onVersion(id);
      else onOpen(id);
    }
  }

  const maxCells = sections.reduce(
    (m, s) =>
      Math.max(
        m,
        Math.min(s.count, SHELF_LIMIT) + (s.count > SHELF_LIMIT ? 1 : 0),
      ),
    1,
  );
  const activeVisible =
    activeShelf >= 0 && activePos >= 0 && activePos < SHELF_LIMIT;
  const activeDescendant =
    seeAllShelf !== null
      ? seeAllId(seeAllShelf)
      : activeVisible && selectedId !== null
        ? entryDomId(selectedId, selectedIndex, indexOf)
        : undefined;

  const labelId = `${baseId}-addons`;
  return (
    <div className="shelves-shell">
      {anyDlc && (
        <div className="shelves-bar">
          <span id={labelId} className="shelves-bar__label">
            {t('content.shelves.label')}
          </span>
          <SegmentedControl
            size="sm"
            aria-labelledby={labelId}
            value={addons}
            onValueChange={(v) => {
              const next = SHELF_ADDONS_IDS.find((id) => id === v);
              if (next) setPrefs({ shelfAddons: next });
            }}
          >
            <SegmentedControlItem value="behind">
              {t('content.shelves.behind')}
            </SegmentedControlItem>
            <SegmentedControlItem value="beside">
              {t('content.shelves.beside')}
            </SegmentedControlItem>
          </SegmentedControl>
        </div>
      )}
      <div
        ref={ref}
        role="grid"
        aria-label={
          shelfExtras?.label ??
          t('layouts.announce', { view: t('layouts.shelves') })
        }
        data-view-root=""
        aria-rowcount={sections.length * 2}
        aria-colcount={maxCells}
        aria-activedescendant={activeDescendant}
        tabIndex={0}
        className="shelves"
        onKeyDown={onKeyDown}
        onClick={onClick}
        onFocus={(ev) => {
          // A click on a tile focuses its strip: hand focus back to the grid
          // so the keys keep working.
          if (
            ev.target !== ev.currentTarget &&
            ev.target.classList.contains('shelf__strip')
          )
            ev.currentTarget.focus({ preventScroll: true });
        }}
      >
        <div
          style={{ height: virtualizer.getTotalSize(), position: 'relative' }}
        >
          {virtualizer.getVirtualItems().map((item) => {
            const section = sections[item.index];
            if (!section) return null;
            const activeCell =
              seeAllShelf === item.index
                ? Math.min(section.count, SHELF_LIMIT)
                : item.index === activeShelf && activeVisible
                  ? activePos
                  : -1;
            return (
              <Shelf
                key={item.key}
                section={section}
                shelfIndex={item.index}
                entries={entries}
                systems={systems}
                generation={generation}
                art={prefs.art}
                size={stop}
                systemMark={systemMark}
                selectedId={seeAllShelf === null ? selectedId : null}
                activeCell={activeCell}
                width={size.width}
                seeAllId={seeAllId(item.index)}
                savedLeft={scrollLefts.current.get(section.key) ?? 0}
                onScrolled={onScrolled}
                style={{
                  transform: `translateY(${item.start}px)`,
                  height: heightOf(item.index),
                }}
                content={content}
                addons={addons}
                fan={!reduced}
                indexOf={indexOf}
                extras={shelfExtras}
              />
            );
          })}
        </div>
      </div>
    </div>
  );
}
