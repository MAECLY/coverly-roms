import { defaultRangeExtractor, useVirtualizer } from '@tanstack/react-virtual';
import { ChevronRight } from 'lucide-react';
import {
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type JSX,
  type KeyboardEvent,
} from 'react';

import { SortHead } from '@/components/storage/SortHead';
import { SystemIcon } from '@/components/system/SystemIcon';
import { Checkbox } from '@/components/ui/checkbox';
import { SlotMark, type SlotState } from '@/components/ui/slot-mark';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { DeviceCard, DeviceRow, DeviceRowSide } from '@/ipc/types';
import { isRowTicked, tickCount, willText } from '@/lib/deviceChoice';
import { formatOf } from '@/lib/devices';
import { statusWords } from '@/lib/deviceStatus';
import { formatDecimalSize } from '@/lib/format';
import { useDevicesStore, type OpenRows } from '@/stores/devicesStore';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

import { CompareDetail } from './CompareDetail';

const ROW_H = 40;
const HEAD_H = 36;
/** What an opened row takes until it is measured. */
const OPEN_H = 200;
/** The next page is asked for when this many rows are left. */
const AHEAD = 40;

const keyOf = (r: DeviceRow) => `${r.library?.id ?? ''}|${r.device?.id ?? ''}`;

/** The library's slot and the device's: full, empty, or crossed when what
 * is in it seems cut. The words beside it say the rest. */
function SlotPair({ row }: { row: DeviceRow }): JSX.Element {
  const state = (side: DeviceRowSide | null): SlotState =>
    side === null ? 'missing' : side.incomplete ? 'unsupported' : 'filled';
  return (
    <span aria-hidden className="device-slots">
      <SlotMark state={state(row.library)} size={14} />
      <SlotMark state={state(row.device)} size={14} />
    </span>
  );
}

/**
 * Every game of the two sides, one line each. One tab stop: the arrows
 * move, Space ticks and Shift extends the range, Enter opens the row in
 * place and Escape closes it. Only what is in the library can be ticked.
 */
export function CompareTable({
  rows,
  device,
  scroller,
  onPair,
}: {
  rows: OpenRows;
  device: DeviceCard;
  scroller: HTMLElement | null;
  onPair(row: DeviceRow): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const id = useId();
  const names = useMyLibraryStore((s) => s.systemNames);
  const query = useDevicesStore((s) => s.query);
  const bySize = query.by_size;
  const ticks = useDevicesStore((s) => s.ticks);
  const { more, setQuery, pair, tick, tickAll } = useDevicesStore.getState();
  const grid = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const [margin, setMargin] = useState(0);
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const [cursor, setCursor] = useState(0);
  /** Where a range starts: a game, as the rows may move. */
  const anchor = useRef<string | null>(null);
  const games = rows.rows;
  const active = Math.min(cursor, Math.max(0, games.length - 1));
  const name = device.nickname;

  // Other rows: the range does not begin where it did.
  useEffect(() => {
    anchor.current = null;
  }, [query]);

  // Where the list starts inside the scroll; a notice above it may go.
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

  // eslint-disable-next-line react-hooks/incompatible-library -- TanStack Virtual is not memoisable by the React Compiler
  const virtualizer = useVirtualizer({
    count: games.length,
    getScrollElement: () => scroller,
    estimateSize: (i) => (open.has(keyOf(games[i]!)) ? OPEN_H : ROW_H),
    getItemKey: (i) => keyOf(games[i]!),
    overscan: 8,
    // The active row stays rendered wherever the page is scrolled to: the
    // grid names it.
    rangeExtractor: (range) => {
      const shown = defaultRangeExtractor(range);
      if (active < range.count && !shown.includes(active)) {
        shown.push(active);
        shown.sort((a, b) => a - b);
      }
      return shown;
    },
    scrollMargin: margin,
    scrollPaddingStart: HEAD_H,
    scrollPaddingEnd: 16,
  });
  const items = virtualizer.getVirtualItems();
  const last = items.at(-1)?.index ?? 0;
  const pending = games.length < rows.total && last >= games.length - AHEAD;
  useEffect(() => {
    if (pending) void more();
  }, [pending, games.length, more]);

  function toggle(index: number) {
    const key = keyOf(games[index]!);
    const next = new Set(open);
    // An opened row is measured; a closed one goes back to its height.
    if (next.delete(key)) virtualizer.resizeItem(index, ROW_H);
    else next.add(key);
    setOpen(next);
  }

  function toRow(index: number) {
    setCursor(index);
    grid.current?.focus({ preventScroll: true });
  }

  function pick(index: number, range: boolean) {
    const at = games[index];
    if (!at) return;
    toRow(index);
    const from = range
      ? games.findIndex((r) => keyOf(r) === anchor.current)
      : -1;
    if (from >= 0) {
      const [a, b] = [Math.min(from, index), Math.max(from, index)];
      const ids = games
        .slice(a, b + 1)
        .flatMap((r) =>
          r.library && !(ticks.all && r.alone) ? r.library.id : [],
        );
      if (ids.length > 0) tick(ids, true);
      return;
    }
    anchor.current = keyOf(at);
    if (at.library && !(ticks.all && at.alone))
      tick([at.library.id], !isRowTicked(ticks, at));
  }

  function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    if (e.key === 'Escape') {
      // From a button of the opened row too.
      const at = games[active];
      if (!at || !open.has(keyOf(at))) return;
      toggle(active);
      grid.current?.focus({ preventScroll: true });
      e.preventDefault();
      return;
    }
    // A button inside keeps its own keys.
    if (e.target !== e.currentTarget || e.metaKey || e.ctrlKey || e.altKey)
      return;
    const go = (index: number) => {
      const to = Math.max(0, Math.min(games.length - 1, index));
      if (e.shiftKey && games[active]) {
        // From the row that has the focus, unless a range goes on.
        if (!games.some((r) => keyOf(r) === anchor.current))
          anchor.current = keyOf(games[active]);
        pick(to, true);
      } else {
        anchor.current = null;
        setCursor(to);
      }
      virtualizer.scrollToIndex(to);
    };
    if (e.key === 'ArrowDown') go(active + 1);
    else if (e.key === 'ArrowUp') go(active - 1);
    else if (e.key === 'PageDown') go(active + 12);
    else if (e.key === 'PageUp') go(active - 12);
    else if (e.key === 'Home') go(0);
    else if (e.key === 'End') go(games.length - 1);
    else if (e.key === ' ') pick(active, e.shiftKey);
    else if (e.key === 'Enter' && games[active]) toggle(active);
    else return;
    e.preventDefault();
  }

  const ticked = tickCount(ticks);
  const everyOne = ticks.all !== null && ticks.ids.size === 0;
  const sort = (by_size: boolean) => {
    setCursor(0);
    void setQuery({ by_size });
  };
  const cell = (side: DeviceRowSide | null) => (
    <div role="gridcell" className="device-wide truncate">
      {side ? formatOf(t, side, locale) : t('devices.table.absent')}
    </div>
  );

  return (
    <div
      ref={grid}
      role="grid"
      aria-label={t('devices.table.label', { name })}
      aria-rowcount={rows.total + 1}
      aria-activedescendant={games.length > 0 ? `${id}-${active}` : undefined}
      aria-multiselectable
      tabIndex={0}
      className="games-table"
      onKeyDown={onKeyDown}
    >
      <div
        role="row"
        aria-rowindex={1}
        className="games-row games-row--head device-row"
      >
        <div role="columnheader">
          <Checkbox
            aria-label={t('devices.choice.pickAll')}
            disabled={rows.takeable === 0}
            checked={everyOne ? true : ticked > 0 ? 'indeterminate' : false}
            onCheckedChange={() => tickAll(!everyOne)}
          />
        </div>
        <SortHead
          as="div"
          label={t('devices.table.game')}
          dir={bySize ? null : 'asc'}
          onSort={() => sort(false)}
        />
        <div role="columnheader" className="device-wide">
          {t('devices.table.library')}
        </div>
        <div role="columnheader" className="device-wide truncate">
          {t('devices.table.device', { name })}
        </div>
        <div role="columnheader">{t('devices.table.state')}</div>
        <div role="columnheader">{t('devices.choice.will.title')}</div>
        <SortHead
          as="div"
          end
          label={t('devices.table.size')}
          dir={bySize ? 'desc' : null}
          onSort={() => sort(true)}
        />
      </div>
      <div
        ref={list}
        role="rowgroup"
        className="relative"
        style={{ height: virtualizer.getTotalSize() }}
      >
        {items.map((item) => {
          const r = games[item.index]!;
          const key = keyOf(r);
          const side = (r.library ?? r.device)!;
          const opened = open.has(key);
          const state = statusWords(t, r, device.connected_since, name, locale);
          const system = names[r.system_id] ?? r.system_id;
          const will = willText(t, r, locale);
          const doing = r.will !== 'nothing';
          const on = isRowTicked(ticks, r);
          return (
            <div
              key={key}
              id={`${id}-${item.index}`}
              ref={opened ? virtualizer.measureElement : undefined}
              data-index={item.index}
              role="row"
              aria-rowindex={item.index + 2}
              aria-label={t('devices.table.rowName', {
                title: side.title,
                state: doing ? `${state}, ${will}` : state,
              })}
              aria-selected={r.library ? on : undefined}
              data-active={item.index === active || undefined}
              className="games-row-box"
              style={{
                height: opened ? undefined : ROW_H,
                transform: `translateY(${item.start - margin}px)`,
              }}
            >
              <div role="none" className="games-row device-row">
                <div role="gridcell">
                  {r.library && (
                    <Checkbox
                      tabIndex={-1}
                      aria-label={t('devices.choice.pick', {
                        title: side.title,
                      })}
                      checked={on}
                      disabled={r.alone && ticks.all !== null}
                      onClick={(e) => pick(item.index, e.shiftKey)}
                    />
                  )}
                </div>
                <div role="gridcell" className="games-row__name">
                  <button
                    type="button"
                    tabIndex={-1}
                    aria-expanded={opened}
                    aria-label={t('devices.table.details', {
                      title: side.title,
                    })}
                    onClick={() => {
                      anchor.current = null;
                      toRow(item.index);
                      toggle(item.index);
                    }}
                  >
                    <ChevronRight
                      aria-hidden
                      data-open={opened || undefined}
                      className="games-row__chevron"
                    />
                    <span className="flex-none" title={system}>
                      <SystemIcon systemId={r.system_id} size={14} />
                    </span>
                    <span className="truncate" title={side.title}>
                      {side.title}
                    </span>
                  </button>
                </div>
                {cell(r.library)}
                {cell(r.device)}
                <div role="gridcell" className="device-row__state">
                  <SlotPair row={r} />
                  <span className="truncate" title={state}>
                    {state}
                  </span>
                </div>
                <div
                  role="gridcell"
                  className="device-row__will"
                  data-doing={doing || undefined}
                >
                  <span title={will}>{will}</span>
                </div>
                <div role="gridcell" className="is-end is-size">
                  {formatDecimalSize((r.device ?? r.library)!.bytes, locale)}
                </div>
              </div>
              {opened && (
                <div role="gridcell">
                  <CompareDetail
                    row={r}
                    device={device}
                    onPair={() => onPair(r)}
                    onSplit={() => {
                      grid.current?.focus({ preventScroll: true });
                      void pair(r.device!.id, null);
                    }}
                  />
                </div>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}
