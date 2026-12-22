import { defaultRangeExtractor, useVirtualizer } from '@tanstack/react-virtual';
import { ChevronRight, Unplug } from 'lucide-react';
import {
  useContext,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type JSX,
  type KeyboardEvent,
} from 'react';

import { SystemLabel } from '@/components/system/SystemLabel';
import { Checkbox } from '@/components/ui/checkbox';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { GameStorage, LocationStorage } from '@/ipc/types';
import { formatDecimalSize } from '@/lib/format';
import {
  breakdownHeight,
  type StorageSort,
  type StorageSortKey,
} from '@/lib/storage';

import { PartsBreakdown, PartsStrip } from './PartsBreakdown';
import { SortHead } from './SortHead';

const ROW_H = 40;
const HEAD_H = 36;

/**
 * Every game with its size, virtual, inside the page's own scroll. One tab
 * stop: the arrows move, the space bar picks (with Shift, a range) and
 * Enter opens the breakdown in place.
 */
export function GamesTable({
  games,
  locations,
  systemName,
  sort,
  onSort,
  selected,
  onPick,
  onShow,
  scroller,
}: {
  /** Filtered and in order. */
  games: readonly GameStorage[];
  locations: readonly LocationStorage[];
  systemName(id: string): string;
  sort: StorageSort;
  onSort(key: StorageSortKey): void;
  selected: ReadonlySet<string>;
  onPick(ids: string[], on: boolean): void;
  onShow(game: GameStorage): void;
  scroller: HTMLElement | null;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const id = useId();
  const grid = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const [margin, setMargin] = useState(0);
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const [cursor, setCursor] = useState(0);
  const anchor = useRef<number | null>(null);
  const active = Math.min(cursor, Math.max(0, games.length - 1));
  const places = new Map(locations.map((l) => [l.root.id, l]));

  // Where the list starts inside the scroll: what is above it changes (a
  // notice goes, a location comes), so it is read again when it does.
  useLayoutEffect(() => {
    const box = scroller;
    if (!box) return;
    const read = () => {
      const el = list.current;
      if (!el) return;
      setMargin(
        Math.round(
          el.getBoundingClientRect().top -
            box.getBoundingClientRect().top +
            box.scrollTop,
        ),
      );
    };
    read();
    const observer = new ResizeObserver(read);
    observer.observe(box);
    if (box.firstElementChild) observer.observe(box.firstElementChild);
    return () => observer.disconnect();
  }, [scroller]);

  const height = (i: number) => {
    const g = games[i];
    return ROW_H + (g && open.has(g.id) ? breakdownHeight(g) : 0);
  };
  // eslint-disable-next-line react-hooks/incompatible-library -- TanStack Virtual is not memoisable by the React Compiler
  const virtualizer = useVirtualizer({
    count: games.length,
    getScrollElement: () => scroller,
    estimateSize: height,
    getItemKey: (i) => games[i]!.id,
    overscan: 8,
    // The active row stays rendered wherever the page is scrolled to: the
    // grid names it.
    rangeExtractor: (range) => {
      const rows = defaultRangeExtractor(range);
      if (active < range.count && !rows.includes(active)) {
        rows.push(active);
        rows.sort((a, b) => a - b);
      }
      return rows;
    },
    scrollMargin: margin,
    // Rows behind the stuck head, or behind the selection bar and the
    // strip of a job, are not on screen.
    scrollPaddingStart: HEAD_H,
    scrollPaddingEnd: 120,
  });
  // The sizes are worked out, not measured: a new list or an opened row
  // asks for them again.
  useLayoutEffect(() => {
    virtualizer.measure();
  }, [virtualizer, games, open]);

  function toggleOpen(game: GameStorage) {
    setOpen((now) => {
      const next = new Set(now);
      if (!next.delete(game.id)) next.add(game.id);
      return next;
    });
  }

  /** A click on a row leaves the keys working from it: its controls are
   * not tab stops. */
  function toRow(index: number) {
    setCursor(index);
    grid.current?.focus({ preventScroll: true });
  }

  function pick(index: number, range: boolean) {
    const game = games[index];
    if (!game) return;
    toRow(index);
    if (range && anchor.current !== null) {
      const [a, b] = [anchor.current, index].sort((x, y) => x - y);
      onPick(
        games.slice(a, b! + 1).map((g) => g.id),
        true,
      );
    } else {
      anchor.current = index;
      onPick([game.id], !selected.has(game.id));
    }
  }

  function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    // A button inside keeps its own keys.
    if (e.target !== e.currentTarget || e.metaKey || e.ctrlKey || e.altKey)
      return;
    const game = games[active];
    const go = (index: number) => {
      const to = Math.max(0, Math.min(games.length - 1, index));
      if (e.shiftKey) {
        anchor.current ??= active;
        pick(to, true);
      } else setCursor(to);
      virtualizer.scrollToIndex(to);
    };
    if (e.key === 'ArrowDown') go(active + 1);
    else if (e.key === 'ArrowUp') go(active - 1);
    else if (e.key === 'PageDown') go(active + 12);
    else if (e.key === 'PageUp') go(active - 12);
    else if (e.key === 'Home') go(0);
    else if (e.key === 'End') go(games.length - 1);
    else if (e.key === ' ') pick(active, e.shiftKey);
    else if (e.key === 'Enter' && game) toggleOpen(game);
    else return;
    e.preventDefault();
  }

  const picked = games.reduce((n, g) => n + Number(selected.has(g.id)), 0);
  const all = picked > 0 && picked === games.length;
  const head = (key: StorageSortKey, label: string, end = false) => (
    <SortHead
      as="div"
      end={end}
      label={label}
      dir={sort.key === key ? sort.dir : null}
      onSort={() => {
        anchor.current = null;
        setCursor(0);
        onSort(key);
      }}
    />
  );

  return (
    <div
      ref={grid}
      role="grid"
      aria-label={t('storage.games.title')}
      aria-rowcount={games.length + 1}
      aria-multiselectable
      aria-activedescendant={games.length > 0 ? `${id}-${active}` : undefined}
      tabIndex={0}
      className="games-table"
      onKeyDown={onKeyDown}
    >
      <div role="row" aria-rowindex={1} className="games-row games-row--head">
        <div role="columnheader">
          <Checkbox
            aria-label={t('storage.games.pickAll')}
            checked={all ? true : picked > 0 ? 'indeterminate' : false}
            onCheckedChange={() =>
              onPick(
                games.map((g) => g.id),
                !all,
              )
            }
          />
        </div>
        {head('title', t('storage.games.name'))}
        {head('system', t('storage.games.system'))}
        {head('location', t('storage.games.location'))}
        {head('size', t('storage.games.size'), true)}
        <div role="columnheader" className="storage-wide">
          {t('storage.games.parts')}
        </div>
      </div>
      <div
        ref={list}
        role="rowgroup"
        className="relative"
        style={{ height: virtualizer.getTotalSize() }}
      >
        {virtualizer.getVirtualItems().map((item) => {
          const g = games[item.index]!;
          const place = places.get(g.root_id);
          const opened = open.has(g.id);
          return (
            <div
              key={g.id}
              id={`${id}-${item.index}`}
              role="row"
              aria-rowindex={item.index + 2}
              aria-selected={selected.has(g.id)}
              data-active={item.index === active || undefined}
              className="games-row-box"
              style={{
                height: item.size,
                transform: `translateY(${item.start - margin}px)`,
              }}
            >
              <div role="none" className="games-row">
                <div role="gridcell">
                  <Checkbox
                    tabIndex={-1}
                    aria-label={t('storage.games.pick', { name: g.title })}
                    checked={selected.has(g.id)}
                    onClick={(e) => pick(item.index, e.shiftKey)}
                  />
                </div>
                <div role="gridcell" className="games-row__name">
                  <button
                    type="button"
                    tabIndex={-1}
                    aria-expanded={opened}
                    aria-label={t('storage.games.partsOf', { name: g.title })}
                    onClick={() => {
                      toRow(item.index);
                      toggleOpen(g);
                    }}
                  >
                    <ChevronRight
                      aria-hidden
                      data-open={opened || undefined}
                      className="games-row__chevron"
                    />
                    <span data-title title={g.title} className="truncate">
                      {g.title}
                    </span>
                  </button>
                </div>
                <div role="gridcell" className="min-w-0">
                  <SystemLabel
                    systemId={g.system_id}
                    name={systemName(g.system_id)}
                  />
                </div>
                <div role="gridcell" className="games-row__place">
                  <span className="truncate" title={place?.label}>
                    {place?.label}
                  </span>
                  {place && place.root.state !== 'online' && (
                    <Unplug
                      role="img"
                      aria-label={t('storage.offline')}
                      className="size-3.5 shrink-0 text-cr-manila-text"
                    />
                  )}
                </div>
                <div role="gridcell" className="is-end is-size">
                  {formatDecimalSize(g.bytes, locale)}
                </div>
                <div role="gridcell" className="storage-wide">
                  <PartsStrip parts={g.parts} />
                </div>
              </div>
              {opened && (
                <div role="gridcell">
                  <PartsBreakdown game={g} onShow={() => onShow(g)} />
                </div>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}
