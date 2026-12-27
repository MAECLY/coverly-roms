import { useVirtualizer } from '@tanstack/react-virtual';
import { Plus } from 'lucide-react';
import { useEffect, useRef, useState, type KeyboardEvent } from 'react';

import { useT } from '@/i18n/useT';
import type { EntryView, LibraryView, Media } from '@/ipc/types';
import { imageKey, type GameRow, type ShownImage } from '@/lib/images';

import { ImageTile } from './ImageTile';
import { sourceOf } from './labels';
import { useFocusBack } from './useFocusBack';

const ROW = 104;
const TILE = 84;
/** The room of each type, by the shape its images have. */
const WIDTH: Record<Media, number> = {
  cover: 84,
  'cover-wide': 148,
  'cover-square': 96,
  background: 148,
  logo: 148,
  icon: 96,
  screenshot: 124,
  title: 124,
  marquee: 148,
  'box-back': 84,
  'box-spine': 84,
  'box-3d': 84,
  physical: 96,
  bezel: 148,
};
/** The shape of a gap: a wide one is not as tall as the row. */
const gapHeight = (m: Media) =>
  Math.min(TILE, Math.round((WIDTH[m] - 12) * (WIDTH[m] >= 148 ? 0.47 : 1)));

/**
 * «Por juego»: a row per game and a column per type. A dashed gap is an
 * image the game does not have; pressing it looks for one. A grid: the
 * arrows go from cell to cell, Tab leaves it.
 */
export function ImagesByGame({
  generation,
  view,
  rows,
  columns,
  all,
  entries,
  current,
  onCurrent,
  onOpen,
  onSearch,
}: {
  generation: number;
  view: LibraryView;
  rows: readonly GameRow[];
  columns: readonly Media[];
  /** Every image, filtered or not, by its key. */
  all: ReadonlyMap<string, ShownImage>;
  entries: ReadonlyMap<number, EntryView>;
  current: string | null;
  onCurrent(key: string): void;
  onOpen(image: ShownImage): void;
  onSearch(entry: number, slot: Media): void;
}) {
  const t = useT();
  const scroller = useRef<HTMLDivElement>(null);
  const place = (key: string) => {
    const [entry, slot] = key.split(':');
    const row = rows.findIndex((r) => String(r.entry) === entry);
    const col = columns.indexOf(slot as Media);
    return row >= 0 && col >= 0 ? { row, col } : null;
  };
  const at = place(current ?? '') ?? { row: 0, col: 0 };
  const [head, setHead] = useState(33);
  const headRef = useRef<HTMLDivElement>(null);
  // eslint-disable-next-line react-hooks/incompatible-library -- the virtualizer is meant to be read on every render
  const virtual = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => ROW,
    getItemKey: (i) => rows[i]!.entry,
    overscan: 4,
    // The head sticks over the rows: one scrolled to must clear it.
    scrollPaddingStart: head,
    scrollMargin: head,
  });
  useEffect(() => {
    const h = headRef.current?.offsetHeight;
    if (h) setHead(h);
  }, []);

  const wanted = useRef<string | null>(null);
  useFocusBack(
    rows.length > 0,
    (key) => place(key)?.row,
    (row) => virtual.scrollToIndex(row, { align: 'auto' }),
    wanted,
  );
  useEffect(() => {
    if (wanted.current === null) return;
    const el = scroller.current?.querySelector<HTMLElement>(
      `[data-cell="${wanted.current}"] button`,
    );
    if (!el) return;
    wanted.current = null;
    el.focus({ preventScroll: true });
    el.scrollIntoView?.({ block: 'nearest', inline: 'nearest' });
  });
  const seen = useRef(at.row);
  useEffect(() => {
    if (seen.current === at.row) return;
    seen.current = at.row;
    virtual.scrollToIndex(at.row, { align: 'auto' });
  }, [at.row, virtual]);

  function onKeyDown(e: KeyboardEvent) {
    if (e.altKey || e.metaKey || e.ctrlKey || e.shiftKey) return;
    let { row, col } = at;
    if (e.key === 'ArrowRight') col += 1;
    else if (e.key === 'ArrowLeft') col -= 1;
    else if (e.key === 'ArrowDown') row += 1;
    else if (e.key === 'ArrowUp') row -= 1;
    else if (e.key === 'Home') col = 0;
    else if (e.key === 'End') col = columns.length - 1;
    else return;
    e.preventDefault();
    const game = rows[row];
    const slot = columns[col];
    if (!game || !slot) return;
    const key = imageKey(game.entry, slot);
    wanted.current = key;
    onCurrent(key);
  }

  const template = `minmax(11rem, 1fr) ${columns
    .map((m) => `${WIDTH[m]}px`)
    .join(' ')}`;
  return (
    // eslint-disable-next-line jsx-a11y/no-static-element-interactions -- the arrows of the grid inside
    <div
      ref={scroller}
      className="images-scroll images-scroll--games"
      onKeyDown={onKeyDown}
    >
      <div
        role="grid"
        aria-label={t('images.byGame')}
        aria-rowcount={rows.length + 1}
        aria-colcount={columns.length + 1}
        className="images-games"
        style={{ height: virtual.getTotalSize() + head }}
      >
        <div
          role="row"
          aria-rowindex={1}
          ref={headRef}
          className="images-games__row images-games__head"
          style={{ gridTemplateColumns: template }}
        >
          <span role="columnheader">{t('images.game')}</span>
          {columns.map((m) => (
            <span key={m} role="columnheader">
              {t(`art.media.${m}`)}
            </span>
          ))}
        </div>
        {virtual.getVirtualItems().map((v) => {
          const game = rows[v.index]!;
          const entry = entries.get(game.entry);
          return (
            <div
              key={v.key}
              role="row"
              aria-rowindex={v.index + 2}
              className="images-games__row"
              style={{
                gridTemplateColumns: template,
                position: 'absolute',
                top: 0,
                height: ROW,
                transform: `translateY(${v.start}px)`,
              }}
            >
              <span role="rowheader" className="images-games__name">
                <b className="truncate" title={game.title}>
                  {game.title}
                </b>
                <span className="truncate">
                  {view.systems[game.system]?.name}
                </span>
              </span>
              {columns.map((m, col) => {
                const key = imageKey(game.entry, m);
                const isCurrent = at.row === v.index && at.col === col;
                const image = game.images.get(m);
                const other = image ? undefined : all.get(key);
                const missing = entry?.art[m] === 'missing';
                const type = t(`art.media.${m}`);
                return (
                  <span key={m} role="gridcell" data-cell={key}>
                    {image ? (
                      <ImageTile
                        generation={generation}
                        image={image}
                        {...fitTile(image.ratio, WIDTH[m] - 12)}
                        current={isCurrent}
                        onFocus={() => onCurrent(key)}
                        onOpen={() => onOpen(image)}
                      />
                    ) : (
                      <button
                        type="button"
                        tabIndex={isCurrent ? 0 : -1}
                        className={
                          missing ? 'images-games__gap' : 'images-games__other'
                        }
                        style={
                          missing
                            ? { width: WIDTH[m] - 12, height: gapHeight(m) }
                            : undefined
                        }
                        aria-label={
                          missing
                            ? t('images.search', { type, game: game.title })
                            : undefined
                        }
                        aria-disabled={!missing && !other ? true : undefined}
                        onFocus={() => onCurrent(key)}
                        onClick={() => {
                          if (other) onOpen(other);
                          else if (missing) onSearch(game.entry, m);
                        }}
                      >
                        {missing ? (
                          <Plus aria-hidden className="size-4" />
                        ) : other ? (
                          other.mine ? (
                            t('images.filtered')
                          ) : (
                            sourceOf(t, other)
                          )
                        ) : (
                          t('images.cannot')
                        )}
                      </button>
                    )}
                  </span>
                );
              })}
            </div>
          );
        })}
      </div>
    </div>
  );
}

/** An image of `ratio` in a cell `room` px wide. */
function fitTile(ratio: number, room: number) {
  const width = Math.min(room, TILE * ratio);
  return { width: Math.round(width), height: Math.round(width / ratio) };
}
