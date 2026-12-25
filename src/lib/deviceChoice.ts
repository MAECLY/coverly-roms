// Choosing what goes on a device (devices spec §6 and §11.3): pure pieces.
import type { TFunction } from '@/i18n/useT';
import type { DeviceRow, DeviceRows, DeviceSpace } from '@/ipc/types';

import { counted } from './storage';

/** The rows that are ticked: some games of the library, or all of a filter,
 * in every page, but for some. */
export interface Ticks {
  /** Which filter it is, and how many games it has. */
  all: { stamp: string; games: number } | null;
  /** The ones that are ticked; with `all`, the ones that are not. */
  ids: ReadonlySet<string>;
}

export const NO_TICKS: Ticks = { all: null, ids: new Set() };

export const isTicked = ({ all, ids }: Ticks, id: string) =>
  (all !== null) !== ids.has(id);

export const tickCount = ({ all, ids }: Ticks) =>
  all ? all.games - ids.size : ids.size;

export function setTicks(
  ticks: Ticks,
  games: readonly string[],
  on: boolean,
): Ticks {
  const ids = new Set(ticks.ids);
  for (const g of games)
    if (on === (ticks.all === null)) ids.add(g);
    else ids.delete(g);
  const next = { all: ticks.all, ids };
  return tickCount(next) <= 0 ? NO_TICKS : next;
}

export const tickAll = (rows: DeviceRows): Ticks => ({
  all: { stamp: rows.stamp, games: rows.takeable },
  ids: new Set(),
});

/** What can be done with the ticked rows. Of the pages that were not read
 * yet nothing is known, so both can. */
export function canDo(
  ticks: Ticks,
  rows: DeviceRows,
): { take: boolean; stop: boolean } {
  const known = rows.rows.filter(
    (r) => r.library !== null && isTicked(ticks, r.library.id),
  );
  if (known.length < tickCount(ticks)) return { take: true, stop: true };
  return {
    take: known.some((r) => r.goes !== 'picked'),
    // A demo goes with its game, and what was there already stays.
    stop: known.some((r) => r.goes === 'picked' || r.goes === 'everything'),
  };
}

const list = (locale: string, parts: string[]) =>
  new Intl.ListFormat(locale).format(parts);

/** «1 actualización y 2 DLC». */
export function lacks(t: TFunction, row: DeviceRow, locale: string): string {
  const of = (part: string) =>
    row.missing.filter((m) => m.part === part).length;
  return list(
    locale,
    (['updates', 'dlc'] as const)
      .filter((p) => of(p) > 0)
      .map((p) => counted(t, `devices.choice.lacks.${p}`, of(p), locale)),
  );
}

/** «Qué pasará». */
export function willText(t: TFunction, row: DeviceRow, locale: string): string {
  const say = (key: string, vars = {}) => t(`devices.choice.will.${key}`, vars);
  if (row.will === 'copy') return say('copy');
  if (row.will === 'complete')
    return say('complete', { what: lacks(t, row, locale) });
  if (row.will === 'decide') return say('decide');
  if (row.goes === 'refused') return say('refused');
  if (row.instead !== null) return say('instead', { title: row.instead });
  if (row.goes === 'as-is' && row.missing.length > 0)
    return say('lacking', { what: lacks(t, row, locale) });
  return say('nothing');
}

/** «Con cada juego: su última actualización, sus DLC y su carátula». */
export function withEach(
  t: TFunction,
  { with_each, space }: Pick<DeviceRows, 'with_each' | 'space'>,
  locale: string,
): string {
  const parts = with_each.filter(
    ([part]) => part !== 'art' || space.art_place === 'card',
  );
  if (parts.length === 0) return t('devices.choice.with.alone');
  const words = parts.map(([part, take]) =>
    t(`devices.choice.with.${part === 'updates' ? `updates-${take}` : part}`),
  );
  return t('devices.choice.with.each', { parts: list(locale, words) });
}

/** Why the covers do not go, when the user wants them. */
export function noCovers(
  t: TFunction,
  { with_each, space }: Pick<DeviceRows, 'with_each' | 'space'>,
): string | null {
  if (space.art_place === 'card' || !with_each.some(([p]) => p === 'art'))
    return null;
  return t(
    `devices.choice.covers.${space.art_place === 'internal' ? 'internal' : 'unknown'}`,
  );
}

/** The bar of the card, in fractions; null without its sizes. */
export function spaceParts(
  s: DeviceSpace,
): { used: number; adds: number } | null {
  if (s.free === null || s.total === null || s.total <= 0) return null;
  const used = Math.min(1, Math.max(0, 1 - s.free / s.total));
  return { used, adds: Math.min(1 - used, (s.adds + s.art) / s.total) };
}
