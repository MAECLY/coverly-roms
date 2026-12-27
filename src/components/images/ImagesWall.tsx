import { useVirtualizer } from '@tanstack/react-virtual';
import {
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type RefObject,
} from 'react';

import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import {
  GAP,
  wallRows,
  type ImageGroup,
  type ImageGroupOf,
  type ShownImage,
} from '@/lib/images';

import { dayLabel } from './labels';
import { ImageTile } from './ImageTile';
import { useFocusBack } from './useFocusBack';

/** The width of the room inside `ref`, kept current. */
function useWidth(ref: RefObject<HTMLElement | null>): number {
  const [width, setWidth] = useState(0);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const read = () => setWidth(el.clientWidth);
    read();
    if (typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(read);
    ro.observe(el);
    return () => ro.disconnect();
  }, [ref]);
  return width;
}

/** The room at each side of the rows (`.images-wall__row`). */
const SIDE = 20;

/**
 * «Mural»: every image with its real shape, in rows that fill the width,
 * and only the rows in sight in the page. One tab stop: the arrows go from
 * one image to the next, or to the one above or below; Enter opens it.
 */
export function ImagesWall({
  generation,
  groups,
  by,
  size,
  current,
  onCurrent,
  onOpen,
}: {
  generation: number;
  groups: readonly ImageGroupOf[];
  by: ImageGroup;
  size: number;
  current: string | null;
  onCurrent(key: string): void;
  onOpen(image: ShownImage): void;
}) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const n = new Intl.NumberFormat(locale);
  const scroller = useRef<HTMLDivElement>(null);
  const width = useWidth(scroller) - 2 * SIDE;
  const rows = useMemo(
    () => wallRows(groups, width, size, by !== 'none'),
    [groups, width, size, by],
  );
  const order = useMemo(() => {
    const at = new Map<string, { row: number; col: number }>();
    rows.forEach((r, row) => {
      if (r.kind === 'tiles')
        r.tiles.forEach((x, col) => at.set(x.image.key, { row, col }));
    });
    return at;
  }, [rows]);
  // eslint-disable-next-line react-hooks/incompatible-library -- the virtualizer is meant to be read on every render
  const virtual = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroller.current,
    estimateSize: (i) => rows[i]!.height + (rows[i]!.kind === 'head' ? 0 : GAP),
    getItemKey: (i) => rows[i]!.key,
    overscan: 4,
  });
  useEffect(() => virtual.measure(), [virtual, rows]);

  const first = rows.find((r) => r.kind === 'tiles');
  const at =
    current !== null && order.has(current)
      ? current
      : first?.kind === 'tiles'
        ? first.tiles[0]!.image.key
        : null;

  // The focus follows the current image, also one that was not drawn yet
  // and the one the viewer was closed on.
  const wanted = useRef<string | null>(null);
  useFocusBack(
    rows.length > 0,
    (key) => order.get(key)?.row,
    (row) => virtual.scrollToIndex(row, { align: 'auto' }),
    wanted,
  );
  useEffect(() => {
    if (wanted.current === null) return;
    const el = scroller.current?.querySelector<HTMLElement>(
      `[data-image="${wanted.current}"]`,
    );
    if (!el) return;
    wanted.current = null;
    el.focus({ preventScroll: true });
  });
  const seen = useRef(at);
  useEffect(() => {
    if (at === null || at === seen.current) return;
    seen.current = at;
    const place = order.get(at);
    if (place) virtual.scrollToIndex(place.row, { align: 'auto' });
  }, [at, order, virtual]);

  function onKeyDown(e: KeyboardEvent) {
    if (at === null || e.altKey || e.metaKey || e.ctrlKey || e.shiftKey) return;
    const here = order.get(at);
    if (!here) return;
    const keys = [...order.keys()];
    const i = keys.indexOf(at);
    let to: string | undefined;
    if (e.key === 'ArrowRight') to = keys[i + 1];
    else if (e.key === 'ArrowLeft') to = keys[i - 1];
    else if (e.key === 'Home') to = keys[0];
    else if (e.key === 'End') to = keys[keys.length - 1];
    else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      const dir = e.key === 'ArrowDown' ? 1 : -1;
      const tiles = (row: number) => {
        const r = rows[row];
        return r?.kind === 'tiles' ? r.tiles : null;
      };
      let row = here.row + dir;
      while (row >= 0 && row < rows.length && !tiles(row)) row += dir;
      const there = tiles(row);
      if (there) {
        // The one under (over) the middle of this one.
        const own = tiles(here.row)!;
        let x = own[here.col]!.width / 2;
        for (const tile of own.slice(0, here.col)) x += tile.width + GAP;
        let k = 0;
        for (let edge = there[0]!.width; edge < x && k < there.length - 1;) {
          k += 1;
          edge += GAP + there[k]!.width;
        }
        to = there[k]!.image.key;
      }
    } else return;
    e.preventDefault();
    if (to === undefined || to === at) return;
    wanted.current = to;
    onCurrent(to);
  }

  return (
    // eslint-disable-next-line jsx-a11y/no-static-element-interactions -- the arrows of the images inside
    <div ref={scroller} className="images-scroll" onKeyDown={onKeyDown}>
      <div
        role="group"
        aria-label={t('images.wall')}
        className="relative w-full"
        style={{ height: virtual.getTotalSize() }}
      >
        {virtual.getVirtualItems().map((v) => {
          const row = rows[v.index]!;
          const style = {
            height: row.height,
            transform: `translateY(${v.start}px)`,
          };
          if (row.kind === 'head')
            return (
              <h2 key={v.key} className="images-wall__head" style={style}>
                {row.group.slot
                  ? t(`images.types.${row.group.slot}`)
                  : (row.group.title ??
                    dayLabel(t, row.group.day ?? null, locale))}
                <span>
                  {row.group.images.length === 1
                    ? t('images.nOne')
                    : t('images.n', { n: n.format(row.group.images.length) })}
                </span>
              </h2>
            );
          return (
            <div key={v.key} className="images-wall__row" style={style}>
              {row.tiles.map(({ image, width: w }) => (
                <ImageTile
                  key={image.key}
                  generation={generation}
                  image={image}
                  width={w}
                  height={row.height}
                  current={image.key === at}
                  onFocus={() => onCurrent(image.key)}
                  onOpen={() => onOpen(image)}
                >
                  <span aria-hidden className="image-tile__caption">
                    <b>{image.title}</b>
                    <span>{t(`art.media.${image.slot}`)}</span>
                  </span>
                </ImageTile>
              ))}
            </div>
          );
        })}
      </div>
    </div>
  );
}
