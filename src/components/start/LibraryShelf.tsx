import {
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
} from 'react';

import { SystemIcon } from '@/components/system/SystemIcon';
import { SimpleTooltip } from '@/components/ui/tooltip';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { ShelfSystem } from '@/ipc/types';
import { cn } from '@/lib/utils';

import {
  GAP_PX,
  ICON_PX,
  MORE_PX,
  NARROW_PX,
  SHELF_NARROW,
  SHELF_WIDE,
  SPINE_MIN_PX,
  spineWidths,
} from './shelf';

/** Greyboard steps 4–6, alternating like bound volumes on a shelf. */
const TONES = [
  'bg-cr-hover',
  'bg-cr-active',
  'bg-cr-border-strong/30',
] as const;

export interface LibraryShelfProps {
  /** Largest first. */
  systems: readonly ShelfSystem[];
  /** Display names by system id (the id when missing). */
  names: Readonly<Record<string, string>>;
  /** A spine was chosen; `null` is the «+N» spine. */
  onOpen(systemId: string | null): void;
  /** Container width in px; measured when omitted (tests pass it). */
  width?: number;
}

interface Spine {
  key: string;
  systemId: string | null;
  label: string;
  games: number;
}

/**
 * The library's systems as the spines of bound volumes on one shelf
 * (library spec §8.1): each spine's width is its share of the games;
 * hover or focus names it, a click opens the library on that system.
 * Arrow keys move between spines; one Tab stop for the whole shelf.
 */
export function LibraryShelf({
  systems,
  names,
  onOpen,
  width: fixedWidth,
}: LibraryShelfProps) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const n = useMemo(() => new Intl.NumberFormat(locale), [locale]);
  const ref = useRef<HTMLUListElement>(null);
  const [measured, setMeasured] = useState(0);
  const [focus, setFocus] = useState(0);
  const width = fixedWidth ?? measured;

  useEffect(() => {
    if (fixedWidth !== undefined) return;
    const el = ref.current;
    if (!el || typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(([e]) => {
      if (e) setMeasured(e.contentRect.width);
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, [fixedWidth]);

  const limit = width > 0 && width < NARROW_PX ? SHELF_NARROW : SHELF_WIDE;
  const spines = useMemo<Spine[]>(() => {
    const label = (id: string) => names[id] ?? id;
    if (systems.length <= limit)
      return systems.map((s) => ({
        key: s.id,
        systemId: s.id,
        label: label(s.id),
        games: s.games,
      }));
    const shown = systems.slice(0, limit - 1);
    const rest = systems.slice(limit - 1);
    return [
      ...shown.map((s) => ({
        key: s.id,
        systemId: s.id,
        label: label(s.id),
        games: s.games,
      })),
      {
        key: '+more',
        systemId: null,
        label: t('start.library.shelfMore', { n: n.format(rest.length) }),
        games: rest.reduce((g, s) => g + s.games, 0),
      },
    ];
  }, [systems, names, limit, n, t]);
  // The folded spine has a fixed width: its games are many systems',
  // and at their share it would outweigh every spine it follows.
  const widths = useMemo(() => {
    const folded = spines.at(-1)?.systemId === null;
    if (!folded)
      return spineWidths(
        spines.map((s) => s.games),
        width,
      );
    const shown = spines.slice(0, -1).map((s) => s.games);
    return [...spineWidths(shown, width - MORE_PX - GAP_PX), MORE_PX];
  }, [spines, width]);
  const active = Math.min(focus, Math.max(0, spines.length - 1));

  function onKey(e: KeyboardEvent<HTMLButtonElement>) {
    const last = spines.length - 1;
    const next =
      e.key === 'ArrowRight' || e.key === 'ArrowDown'
        ? Math.min(last, active + 1)
        : e.key === 'ArrowLeft' || e.key === 'ArrowUp'
          ? Math.max(0, active - 1)
          : e.key === 'Home'
            ? 0
            : e.key === 'End'
              ? last
              : null;
    if (next === null) return;
    e.preventDefault();
    setFocus(next);
    ref.current?.querySelectorAll<HTMLButtonElement>('button')[next]?.focus();
  }

  if (spines.length === 0) return null;

  return (
    <ul
      ref={ref}
      aria-label={t('start.library.shelf')}
      className="m-0 flex h-11 w-full list-none items-end gap-[2px] border-b-2 border-cr-border-strong p-0"
    >
      {spines.map((s, i) => {
        const name =
          s.systemId === null
            ? s.label
            : t('start.library.spine', {
                system: s.label,
                n: n.format(s.games),
              });
        const w = widths[i] ?? SPINE_MIN_PX;
        return (
          <li
            key={s.key}
            className="flex h-full min-w-0"
            style={
              width > 0 || s.systemId === null
                ? { width: `${w}px`, flex: 'none' }
                : { flex: `${Math.max(1, s.games)} 1 ${SPINE_MIN_PX}px` }
            }
          >
            <SimpleTooltip content={name}>
              <button
                type="button"
                aria-label={name}
                tabIndex={i === active ? 0 : -1}
                onFocus={() => setFocus(i)}
                onKeyDown={onKey}
                onClick={() => onOpen(s.systemId)}
                className={cn(
                  'flex h-full w-full min-w-0 items-center justify-center overflow-hidden rounded-t-[3px] text-cr-text-secondary',
                  'transition-colors duration-fast ease-standard hover:bg-cr-primary-subtle hover:text-cr-primary-subtle-fg',
                  'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-1 focus-visible:ring-offset-cr-surface',
                  s.systemId === null
                    ? 'border border-b-0 border-dashed border-cr-border-strong bg-transparent px-1 text-caption font-medium tabular-nums'
                    : TONES[i % TONES.length],
                )}
              >
                {s.systemId === null ? (
                  <span aria-hidden className="truncate">
                    {s.label}
                  </span>
                ) : w >= ICON_PX ? (
                  <SystemIcon systemId={s.systemId} size={18} />
                ) : null}
              </button>
            </SimpleTooltip>
          </li>
        );
      })}
    </ul>
  );
}
