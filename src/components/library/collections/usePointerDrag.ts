import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type PointerEvent,
} from 'react';

import { entryIdOf } from '../views/types';

/** Where dragged games were let go. */
export type DropTargetInfo =
  /** A sidebar collection row (`data-collection-drop`). */
  | { kind: 'collection'; id: string; accepts: boolean }
  /** Another game, when the view can reorder (a manual collection). */
  | { kind: 'entry'; entryId: number; after: boolean };

export interface PointerDragOptions {
  /** The games a drag starting on `entryId` carries. */
  ids(entryId: number): number[];
  onDrop(target: DropTargetInfo, ids: number[]): void;
  /** Games can be dropped on games (manual order). */
  reorder?: boolean;
  enabled: boolean;
}

export interface DragState {
  x: number;
  y: number;
  count: number;
  /** Over a target that refuses the drop. */
  refused: boolean;
}

/** Pixels the pointer moves before a press becomes a drag. */
export const DRAG_THRESHOLD = 6;

function targetAt(
  x: number,
  y: number,
  reorder: boolean,
  ids: readonly number[],
): { el: Element; info: DropTargetInfo } | null {
  const hit =
    typeof document.elementFromPoint === 'function'
      ? document.elementFromPoint(x, y)
      : null;
  if (!hit) return null;
  const row = hit.closest('[data-collection-drop]');
  if (row) {
    return {
      el: row,
      info: {
        kind: 'collection',
        id: row.getAttribute('data-collection-drop') ?? '',
        accepts: row.getAttribute('data-accepts') === 'true',
      },
    };
  }
  if (reorder) {
    const id = entryIdOf(hit);
    const el = hit.closest('[data-entry-id]');
    if (id !== null && el && !ids.includes(id)) {
      const r = el.getBoundingClientRect();
      return {
        el,
        info: { kind: 'entry', entryId: id, after: x > r.left + r.width / 2 },
      };
    }
  }
  return null;
}

/**
 * Dragging games with the pointer (K19): a press on a game that moves
 * 6 px becomes a drag carrying the selection (when the game is in it) or
 * the game; a floating label follows the pointer; sidebar rows marked
 * `data-collection-drop` take the drop when `data-accepts="true"` and
 * show `no-drop` otherwise. Escape cancels. The click that ends a drag
 * never reaches the view.
 */
export function usePointerDrag(o: PointerDragOptions): {
  onPointerDown(ev: PointerEvent<HTMLElement>): void;
  drag: DragState | null;
} {
  const [drag, setDrag] = useState<DragState | null>(null);
  const opts = useRef(o);
  useEffect(() => {
    opts.current = o;
  });
  const cleanup = useRef<(() => void) | null>(null);
  useEffect(() => () => cleanup.current?.(), []);

  const onPointerDown = useCallback((ev: PointerEvent<HTMLElement>) => {
    if (!opts.current.enabled || ev.button !== 0) return;
    if (ev.metaKey || ev.ctrlKey || ev.shiftKey || ev.altKey) return;
    const target = ev.target as Element;
    if (target.closest('button, input, a, [data-favorite-star]')) return;
    const entryId = entryIdOf(target);
    if (entryId === null) return;
    const start = { x: ev.clientX, y: ev.clientY };
    let ids: number[] | null = null;
    let over: Element | null = null;

    const mark = (el: Element | null, value: string | null) => {
      if (over && over !== el) over.removeAttribute('data-drop-over');
      over = el;
      if (el && value) el.setAttribute('data-drop-over', value);
    };
    const end = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
      window.removeEventListener('keydown', key, true);
      mark(null, null);
      document.body.style.removeProperty('cursor');
      setDrag(null);
      cleanup.current = null;
    };
    const swallowClick = () => {
      const stop = (e: Event) => {
        e.stopPropagation();
        e.preventDefault();
      };
      window.addEventListener('click', stop, { capture: true, once: true });
      // A drag that ends off any element sends no click.
      setTimeout(() => window.removeEventListener('click', stop, true), 0);
    };
    function move(e: globalThis.PointerEvent) {
      if (ids === null) {
        if (
          Math.hypot(e.clientX - start.x, e.clientY - start.y) < DRAG_THRESHOLD
        )
          return;
        ids = opts.current.ids(entryId!);
      }
      const hit = targetAt(
        e.clientX,
        e.clientY,
        opts.current.reorder ?? false,
        ids,
      );
      const refused = hit?.info.kind === 'collection' && !hit.info.accepts;
      mark(hit?.el ?? null, hit ? (refused ? 'refused' : 'accepts') : null);
      if (refused) document.body.style.cursor = 'no-drop';
      else document.body.style.removeProperty('cursor');
      setDrag({ x: e.clientX, y: e.clientY, count: ids.length, refused });
    }
    function up(e: globalThis.PointerEvent) {
      const carried = ids;
      if (carried !== null) {
        swallowClick();
        const hit = targetAt(
          e.clientX,
          e.clientY,
          opts.current.reorder ?? false,
          carried,
        );
        if (hit && !(hit.info.kind === 'collection' && !hit.info.accepts))
          opts.current.onDrop(hit.info, carried);
      }
      end();
    }
    function key(e: KeyboardEvent) {
      if (e.key !== 'Escape' || ids === null) return;
      e.preventDefault();
      e.stopPropagation();
      end();
    }
    cleanup.current?.();
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
    window.addEventListener('keydown', key, true);
    cleanup.current = end;
  }, []);

  return { onPointerDown, drag };
}
