import { defaultRangeExtractor, useVirtualizer } from '@tanstack/react-virtual';
import {
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  type CSSProperties,
  type JSX,
  type KeyboardEvent,
} from 'react';

import { SystemIcon } from '@/components/system/SystemIcon';
import { SlotMark, type SlotState } from '@/components/ui/slot-mark';
import { LocaleContext } from '@/i18n/core';
import { useT, type TFunction } from '@/i18n/useT';
import type { OverviewCell, OverviewPage } from '@/ipc/types';
import { useAllDevicesStore, type CellAt } from '@/stores/allDevicesStore';
import { useMyLibraryStore } from '@/stores/myLibraryStore';
import { useNavStore } from '@/stores/navStore';

import { DeviceIcon } from './DeviceIcon';

const ROW_H = 40;
const HEAD_H = 52;
/** The next page is asked for when this many rows are left. */
const AHEAD = 60;

/** Full: it is there. Empty: it is not. Without one, nobody knows. */
const SLOT: Partial<Record<OverviewCell, SlotState>> = {
  same: 'filled',
  changed: 'filled',
  'other-format': 'filled',
  'other-version': 'filled',
  'by-user': 'filled',
  'only-device': 'filled',
  incomplete: 'unsupported',
  'not-there': 'missing',
  'system-off': 'missing',
};
const isThere = (c: OverviewCell) =>
  SLOT[c] !== undefined && SLOT[c] !== 'missing';

/** «Leído hoy», «Leído el 14 dic» or «Sin leer». */
function readText(
  t: TFunction,
  at: number | null,
  locale: string,
  now = new Date(),
): string {
  if (at === null) return t('devices.all.neverRead');
  const day = new Date(at * 1000);
  if (day.toDateString() === now.toDateString())
    return t('devices.all.readToday');
  const date = new Intl.DateTimeFormat(locale, {
    day: 'numeric',
    month: 'short',
    // Without it, the same day of another year would look recent.
    ...(now.getTime() - at * 1000 > 300 * 86_400_000 && { year: 'numeric' }),
  }).format(day);
  return t('devices.readOn', { date });
}

/**
 * A line for each game and a column for each device. One tab stop: the
 * arrows move by cell, and Enter opens the device of the cell, searched for
 * its game if its table has it. Nothing is chosen, copied or removed here.
 */
export function AllDevicesTable({
  page,
  scroller,
}: {
  page: OverviewPage;
  scroller: HTMLElement | null;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const id = useId();
  const names = useMyLibraryStore((s) => s.systemNames);
  const at = useAllDevicesStore((s) => s.at);
  const { more, setAt } = useAllDevicesStore.getState();
  const grid = useRef<HTMLDivElement>(null);
  /** The keys moved it: it has to be seen. */
  const moved = useRef(false);
  const { rows, devices } = page;
  const active: CellAt = {
    row: Math.min(at.row, rows.length - 1),
    column: Math.min(at.column, devices.length - 1),
  };

  // eslint-disable-next-line react-hooks/incompatible-library -- TanStack Virtual is not memoisable by the React Compiler
  const virtualizer = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroller,
    estimateSize: () => ROW_H,
    overscan: 10,
    // The active row stays rendered: the grid names one of its cells.
    rangeExtractor: (range) => {
      const shown = defaultRangeExtractor(range);
      if (
        active.row >= 0 &&
        active.row < range.count &&
        !shown.includes(active.row)
      ) {
        shown.push(active.row);
        shown.sort((a, b) => a - b);
      }
      return shown;
    },
    scrollMargin: HEAD_H,
    scrollPaddingStart: HEAD_H,
    scrollPaddingEnd: 16,
  });
  const items = virtualizer.getVirtualItems();
  const last = items.at(-1)?.index ?? 0;
  const pending = rows.length < page.total && last >= rows.length - AHEAD;
  // Again with each answer: while one is on its way, nothing is asked for.
  useEffect(() => {
    if (pending) void more();
  }, [pending, page, more]);

  // Back from a device that was opened here, the keys go on.
  useEffect(() => {
    if (!useAllDevicesStore.getState().left) return;
    useAllDevicesStore.setState({ left: false });
    grid.current?.focus({ preventScroll: true });
  }, []);

  // Back from a device, where it was.
  useLayoutEffect(() => {
    if (!scroller) return;
    const { scroll } = useAllDevicesStore.getState();
    scroller.scrollTop = scroll.top;
    scroller.scrollLeft = scroll.left;
    const keep = () =>
      useAllDevicesStore.setState({
        scroll: { top: scroller.scrollTop, left: scroller.scrollLeft },
      });
    scroller.addEventListener('scroll', keep, { passive: true });
    return () => scroller.removeEventListener('scroll', keep);
  }, [scroller]);

  // Other rows start from the first one.
  const query = useAllDevicesStore((s) => s.query);
  const shownQuery = useRef(query);
  useLayoutEffect(() => {
    if (shownQuery.current === query) return;
    shownQuery.current = query;
    if (scroller) scroller.scrollTop = 0;
  }, [query, scroller]);

  const cellId = (c: CellAt) => `${id}-${c.row}-${c.column}`;
  const shownId = cellId(active);
  useEffect(() => {
    if (!moved.current) return;
    moved.current = false;
    document
      .getElementById(shownId)
      ?.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
  }, [shownId]);

  function open(c: CellAt) {
    const device = devices[c.column];
    if (!device) return;
    setAt(c);
    useAllDevicesStore.setState({ left: true });
    const line = rows[c.row];
    // Its table would be empty: that game is not in it.
    const hidden =
      !line ||
      line.cells[c.column] === 'blank' ||
      device.off.includes(line.system_id);
    useNavStore.getState().openDevice(device.id, hidden ? '' : line.title);
  }

  function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    if (e.metaKey || e.altKey) return;
    const go = (row: number, column: number) => {
      const to = {
        row: Math.max(-1, Math.min(rows.length - 1, row)),
        column: Math.max(-1, Math.min(devices.length - 1, column)),
      };
      moved.current = true;
      setAt(to);
      if (to.row >= 0) virtualizer.scrollToIndex(to.row);
    };
    const { row, column } = active;
    const wide = e.key === 'Home' || e.key === 'End';
    if (e.ctrlKey && !wide) return;
    if (e.key === 'ArrowDown') go(row + 1, column);
    else if (e.key === 'ArrowUp') go(row - 1, column);
    else if (e.key === 'ArrowRight') go(row, column + 1);
    else if (e.key === 'ArrowLeft') go(row, column - 1);
    else if (e.key === 'PageDown') go(row + 12, column);
    else if (e.key === 'PageUp') go(Math.max(0, row - 12), column);
    // As in any grid: of the row, and with Ctrl of the whole table.
    else if (e.key === 'Home') go(e.ctrlKey ? 0 : row, -1);
    else if (e.key === 'End')
      go(e.ctrlKey ? rows.length - 1 : row, devices.length - 1);
    else if (e.key === 'Enter' || e.key === ' ') open(active);
    else return;
    e.preventDefault();
  }

  return (
    <div
      ref={grid}
      role="grid"
      aria-label={t('devices.all.title')}
      aria-rowcount={page.total + 1}
      aria-colcount={devices.length + 1}
      aria-activedescendant={shownId}
      tabIndex={0}
      className="all-table"
      style={{ '--all-columns': devices.length } as CSSProperties}
      onKeyDown={onKeyDown}
    >
      <div role="row" aria-rowindex={1} className="all-row all-row--head">
        <div
          role="columnheader"
          id={cellId({ row: -1, column: -1 })}
          className="all-row__name"
          data-active={(active.row < 0 && active.column < 0) || undefined}
        >
          {t('devices.table.game')}
        </div>
        {devices.map((d, column) => {
          const read = readText(t, d.last_read_at, locale);
          const here = { row: -1, column };
          return (
            <div
              key={d.id}
              role="columnheader"
              id={cellId(here)}
              aria-label={`${d.nickname}, ${read}`}
              title={d.nickname}
              className="all-head"
              data-active={
                (active.row < 0 && active.column === column) || undefined
              }
            >
              <button type="button" tabIndex={-1} onClick={() => open(here)}>
                <span className="all-head__name">
                  <DeviceIcon icon={d.icon} size={16} />
                  <span className="truncate">{d.nickname}</span>
                </span>
                <span className="all-head__read">{read}</span>
              </button>
            </div>
          );
        })}
      </div>
      <div
        role="rowgroup"
        className="relative"
        style={{ height: virtualizer.getTotalSize() }}
      >
        {items.map((item) => {
          const r = rows[item.index]!;
          const row = item.index;
          const system = names[r.system_id] ?? r.system_id;
          return (
            <div
              key={row}
              role="row"
              aria-rowindex={row + 2}
              className="all-row"
              style={{ transform: `translateY(${item.start - HEAD_H}px)` }}
            >
              <div
                role="rowheader"
                id={cellId({ row, column: -1 })}
                aria-label={`${r.title}, ${system}`}
                className="all-row__name"
                data-active={
                  (row === active.row && active.column < 0) || undefined
                }
              >
                <span className="flex-none" title={system}>
                  <SystemIcon systemId={r.system_id} size={14} />
                </span>
                <span className="truncate" title={r.title}>
                  {r.title}
                </span>
              </div>
              {devices.map((d, column) => {
                const cell = r.cells[column] ?? 'blank';
                const state = t(`devices.all.cell.${cell}`);
                const slot = SLOT[cell];
                return (
                  <div
                    key={d.id}
                    role="gridcell"
                    id={cellId({ row, column })}
                    aria-label={t('devices.all.cellName', {
                      title: r.title,
                      name: d.nickname,
                      state,
                    })}
                    className="all-cell"
                    data-there={isThere(cell) || undefined}
                    data-active={
                      (row === active.row && column === active.column) ||
                      undefined
                    }
                  >
                    <button
                      type="button"
                      tabIndex={-1}
                      onClick={() => open({ row, column })}
                    >
                      {slot && <SlotMark state={slot} size={14} />}
                      {cell !== 'blank' && (
                        <span className="truncate" title={state}>
                          {state}
                        </span>
                      )}
                    </button>
                  </div>
                );
              })}
            </div>
          );
        })}
      </div>
    </div>
  );
}
