import { defaultRangeExtractor, useVirtualizer } from '@tanstack/react-virtual';
import { ChevronRight, Search } from 'lucide-react';
import {
  useContext,
  useId,
  useMemo,
  useRef,
  useState,
  type JSX,
  type KeyboardEvent,
} from 'react';

import { SystemIcon } from '@/components/system/SystemIcon';
import { Checkbox } from '@/components/ui/checkbox';
import { Input } from '@/components/ui/input';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { DeviceChoiceGame, DeviceChoiceItem } from '@/ipc/types';
import {
  gameTick,
  setGames,
  setItem,
  ticksOf,
  type Panel,
} from '@/lib/choicePanel';
import { itemName } from '@/lib/deviceChoice';
import { formatDecimalSize } from '@/lib/format';
import {
  useDeviceChoiceStore,
  type PanelFilter,
} from '@/stores/deviceChoiceStore';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

import { useScrollMargin } from '../useScrollMargin';

const ROW_H = 40;
const ITEM_H = 34;

const fold = (s: string) =>
  s
    .normalize('NFD')
    .replace(/\p{Diacritic}/gu, '')
    .toLowerCase();

/** A line of the list: a game, or something that goes with it. */
type Line = { game: DeviceChoiceGame } & (
  | { item: null }
  /** `null` inside: its cover. */
  | { item: { file: DeviceChoiceItem | null } }
);

const keyOf = (l: Line) =>
  l.item ? `${l.game.id}|${l.item.file?.rel ?? 'art'}` : l.game.id;

/**
 * The same games one by one, each with its updates and its DLC. One tab
 * stop: the arrows move, right and left open and close, Space ticks and
 * Shift extends the range.
 */
export function OneByOne({
  panel,
  scroller,
  onChange,
}: {
  panel: Panel;
  scroller: HTMLElement | null;
  onChange(how: (panel: Panel) => Panel): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const id = useId();
  const names = useMyLibraryStore((s) => s.systemNames);
  const filter = useDeviceChoiceStore((s) => s.filter);
  const text = useDeviceChoiceStore((s) => s.text);
  const { show } = useDeviceChoiceStore.getState();
  const tree = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const margin = useScrollMargin(list, scroller);
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const [cursor, setCursor] = useState(0);
  /** Where a range starts, and what it does. */
  const anchor = useRef<{ key: string; on: boolean } | null>(null);
  const say = (key: string, vars = {}) => t(`devices.panel.${key}`, vars);
  const n = (v: number) => new Intl.NumberFormat(locale).format(v);
  const { choice, own } = panel;
  const covers = choice.art_place === 'card';

  const games = useMemo(() => {
    const like = fold(text.trim());
    return choice.games.filter(
      (g) =>
        (filter === 'all' ||
          (filter === 'own' ? own.has(g.id) : g.items.length > 0)) &&
        (like === '' || fold(g.title).includes(like)),
    );
  }, [choice, filter, text, own]);
  const lines = useMemo(
    () =>
      games.flatMap((game): Line[] => [
        { game, item: null },
        ...(open.has(game.id)
          ? [
              ...game.items.map((file) => ({ game, item: { file } })),
              ...(covers && game.art_bytes > 0
                ? [{ game, item: { file: null } }]
                : []),
            ]
          : []),
      ]),
    [games, open, covers],
  );
  const active = Math.min(cursor, Math.max(0, lines.length - 1));

  // eslint-disable-next-line react-hooks/incompatible-library -- TanStack Virtual is not memoisable by the React Compiler
  const virtualizer = useVirtualizer({
    count: lines.length,
    getScrollElement: () => scroller,
    estimateSize: (i) => (lines[i]!.item ? ITEM_H : ROW_H),
    getItemKey: (i) => keyOf(lines[i]!),
    overscan: 8,
    // The active one stays drawn: the list names it.
    rangeExtractor: (range) => {
      const shown = defaultRangeExtractor(range);
      if (active < range.count && !shown.includes(active)) {
        shown.push(active);
        shown.sort((a, b) => a - b);
      }
      return shown;
    },
    scrollMargin: margin,
    scrollPaddingStart: 8,
    scrollPaddingEnd: 16,
  });

  const isOn = (l: Line) => {
    if (!l.item) return gameTick(panel, l.game);
    if (panel.left.has(l.game.id)) return false;
    const ticks = ticksOf(panel, l.game);
    return l.item.file ? ticks.on.has(l.item.file.rel) : ticks.art;
  };

  function toggle(gameId: string, on: boolean) {
    const next = new Set(open);
    if (on) next.add(gameId);
    else next.delete(gameId);
    setOpen(next);
  }

  function toLine(index: number) {
    setCursor(index);
    tree.current?.focus({ preventScroll: true });
  }

  function pick(index: number, range: boolean) {
    const line = lines[index];
    if (!line) return;
    toLine(index);
    const from = range
      ? lines.findIndex((l) => keyOf(l) === anchor.current?.key)
      : -1;
    if (from >= 0) {
      const { on } = anchor.current!;
      const [a, z] = [Math.min(from, index), Math.max(from, index)];
      const ids = lines
        .slice(a, z + 1)
        .flatMap((l) => (l.item ? [] : l.game.id));
      onChange((p) => setGames(p, ids, on));
      return;
    }
    const on = !isOn(line);
    anchor.current = line.item ? null : { key: keyOf(line), on };
    const { game, item } = line;
    onChange((p) =>
      item
        ? setItem(p, game.id, item.file?.rel ?? null, on)
        : setGames(p, [game.id], on),
    );
  }

  function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    if (e.target !== e.currentTarget || e.metaKey || e.ctrlKey || e.altKey)
      return;
    const line = lines[active];
    if (!line) return;
    const go = (index: number) => {
      const to = Math.max(0, Math.min(lines.length - 1, index));
      if (e.shiftKey) {
        // From the line that has the focus, unless a range goes on.
        if (!lines.some((l) => keyOf(l) === anchor.current?.key))
          anchor.current = {
            key: line.game.id,
            on: gameTick(panel, line.game),
          };
        pick(to, true);
      } else {
        anchor.current = null;
        setCursor(to);
      }
      virtualizer.scrollToIndex(to);
    };
    const opened = open.has(line.game.id);
    if (e.key === 'ArrowDown') go(active + 1);
    else if (e.key === 'ArrowUp') go(active - 1);
    else if (e.key === 'PageDown') go(active + 12);
    else if (e.key === 'PageUp') go(active - 12);
    else if (e.key === 'Home') go(0);
    else if (e.key === 'End') go(lines.length - 1);
    else if (e.key === ' ') pick(active, e.shiftKey);
    else if (e.key === 'ArrowRight') {
      if (!opened) toggle(line.game.id, true);
      else if (!line.item) setCursor(Math.min(active + 1, lines.length - 1));
    } else if (e.key === 'ArrowLeft') {
      if (line.item) setCursor(lines.findIndex((l) => l.game === line.game));
      else if (opened) toggle(line.game.id, false);
    } else return;
    e.preventDefault();
  }

  const having = choice.games.filter((g) => g.items.length > 0).length;
  const counts: [PanelFilter, number][] = [
    ['all', choice.games.length],
    ...(having < choice.games.length
      ? ([['with', having]] as [PanelFilter, number][])
      : []),
    ...(own.size > 0 || filter === 'own'
      ? ([['own', own.size]] as [PanelFilter, number][])
      : []),
  ];

  /** What goes of one kind: «DLC: 2 de 3». */
  const summary = (g: DeviceChoiceGame, part: 'updates' | 'dlc') => {
    const items = g.items.filter((i) => i.part === part);
    const { on } = ticksOf(panel, g);
    const chosen = items.filter((i) => on.has(i.rel));
    if (part === 'dlc')
      return items.length === 0
        ? say('row.noDlc')
        : say('row.dlc', { chosen: chosen.length, total: items.length });
    if (items.length === 0) return say('row.noUpdates');
    // One that nobody asks for because there is a newer one does not count.
    const total = items.filter((i) => i.newest || on.has(i.rel)).length;
    if (total !== 1)
      return say('row.updates', { chosen: chosen.length, total });
    const { version } = chosen[0] ?? items.find((i) => i.newest)!;
    return version === null
      ? say('row.updates', { chosen: chosen.length, total })
      : say(chosen.length > 0 ? 'row.update' : 'row.updateNo', { version });
  };
  const sizeOf = (g: DeviceChoiceGame) => {
    const ticks = ticksOf(panel, g);
    return (
      g.bytes +
      (covers && ticks.art ? g.art_bytes : 0) +
      g.items.reduce((sum, i) => sum + (ticks.on.has(i.rel) ? i.bytes : 0), 0)
    );
  };

  return (
    <section aria-label={say('oneByOne')} className="choice-games">
      <div className="choice-games__head">
        <h3>{say('oneByOne')}</h3>
        {counts.length > 1 && (
          <ToggleGroup
            type="single"
            variant="outline"
            aria-label={say('filter.label')}
            className="flex-wrap"
            value={filter}
            onValueChange={(v) => {
              if (v) show({ filter: v as PanelFilter });
            }}
          >
            {counts.map(([f, count]) => (
              <ToggleGroupItem key={f} value={f}>
                {say(`filter.${f}`)}{' '}
                <span className="font-mono text-caption">{n(count)}</span>
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
        )}
        <span className="storage-tools__search">
          <Search aria-hidden />
          <Input
            type="search"
            aria-label={say('search')}
            placeholder={say('search')}
            value={text}
            onChange={(e) => show({ text: e.target.value })}
          />
        </span>
      </div>
      {lines.length === 0 ? (
        <p className="device-note">{say('noMatch')}</p>
      ) : (
        <div
          ref={tree}
          role="treegrid"
          aria-label={say('oneByOne')}
          aria-rowcount={lines.length}
          aria-activedescendant={`${id}-${active}`}
          tabIndex={0}
          className="games-table"
          onKeyDown={onKeyDown}
        >
          <div
            ref={list}
            role="rowgroup"
            className="relative"
            style={{ height: virtualizer.getTotalSize() }}
          >
            {virtualizer.getVirtualItems().map((v) => {
              const line = lines[v.index]!;
              const { game, item } = line;
              const on = isOn(line);
              const opened = open.has(game.id);
              const file = item?.file;
              const label = !item
                ? game.title
                : file
                  ? itemName(t, file)
                  : say('item.art');
              return (
                <div
                  key={v.key}
                  id={`${id}-${v.index}`}
                  role="row"
                  aria-rowindex={v.index + 1}
                  aria-level={item ? 2 : 1}
                  aria-expanded={item ? undefined : opened}
                  data-active={v.index === active || undefined}
                  className="games-row-box"
                  style={{
                    height: item ? ITEM_H : ROW_H,
                    transform: `translateY(${v.start - margin}px)`,
                  }}
                >
                  <div
                    role="none"
                    className="games-row choice-row"
                    data-item={item ? '' : undefined}
                    data-off={!on || undefined}
                  >
                    {!item && (
                      <span role="gridcell">
                        <button
                          type="button"
                          tabIndex={-1}
                          className="choice-row__open"
                          aria-label={say('row.open', { title: game.title })}
                          onClick={() => {
                            toLine(v.index);
                            toggle(game.id, !opened);
                          }}
                        >
                          <ChevronRight
                            aria-hidden
                            data-open={opened || undefined}
                            className="games-row__chevron"
                          />
                        </button>
                      </span>
                    )}
                    <span role="gridcell" className="choice-row__tick">
                      <Checkbox
                        tabIndex={-1}
                        aria-label={
                          item
                            ? say('item.of', { item: label, title: game.title })
                            : say('row.pick', { title: game.title })
                        }
                        checked={on}
                        onClick={(e) => pick(v.index, e.shiftKey)}
                      />
                    </span>
                    <span role="gridcell" className="choice-row__name">
                      {!item && (
                        <span
                          className="flex-none"
                          title={names[game.system_id] ?? game.system_id}
                        >
                          <SystemIcon systemId={game.system_id} size={14} />
                        </span>
                      )}
                      <span className="truncate" title={file?.rel ?? label}>
                        {label}
                      </span>
                    </span>
                    {!item &&
                      (on || game.there ? (
                        <>
                          <span role="gridcell" className="choice-row__what">
                            {summary(game, 'updates')}
                          </span>
                          <span role="gridcell" className="choice-row__what">
                            {summary(game, 'dlc')}
                          </span>
                        </>
                      ) : (
                        <span role="gridcell" className="choice-row__none">
                          {say(
                            panel.kind === 'take' && game.goes === 'no'
                              ? 'row.left'
                              : 'row.same',
                          )}
                        </span>
                      ))}
                    <span role="gridcell" className="is-end is-size">
                      {item
                        ? formatDecimalSize(
                            file ? file.bytes : game.art_bytes,
                            locale,
                          )
                        : on && formatDecimalSize(sizeOf(game), locale)}
                    </span>
                  </div>
                </div>
              );
            })}
          </div>
        </div>
      )}
    </section>
  );
}
