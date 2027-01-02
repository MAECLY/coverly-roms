// Choosing what goes on a device (devices spec §6 and §11.3): pure pieces.
import type { TFunction } from '@/i18n/useT';
import type {
  DecidedGames,
  DeviceDecision,
  DeviceChoiceGame,
  DeviceItem,
  DeviceOwnAnswer,
  DeviceRow,
  DeviceRows,
  DeviceSpace,
  DeviceStays,
  DeviceTally,
  FollowedCollection,
  PickedGames,
} from '@/ipc/types';

import { counted } from './storage';

/** The rows that are ticked: some games of the library, or all of a filter,
 * in every page, but for some. */
export interface Ticks {
  /** Which filter it is, how many games it has, and whether it is the one of
   * the games that were removed there. */
  all: { stamp: string; games: number; held: boolean } | null;
  /** The ones that are ticked; with `all`, the ones that are not. */
  ids: ReadonlySet<string>;
}

export const NO_TICKS: Ticks = { all: null, ids: new Set() };

export const isTicked = ({ all, ids }: Ticks, id: string) =>
  (all !== null) !== ids.has(id);

/** What a tick names: a game of the library; or one of the device, while the
 * ones to remove are chosen (`there`). */
export const tickId = (row: DeviceRow, there = false): string | undefined =>
  (there ? row.device : row.library)?.id;

/** A whole filter does not take an update without its game, nor what was
 * removed there unless that is what it shows. */
export const canTick = ({ all }: Ticks, row: DeviceRow, there = false) =>
  there
    ? row.device !== null
    : row.library !== null &&
      (all === null || (!row.alone && (row.will !== 'held' || all.held)));

export const isRowTicked = (ticks: Ticks, row: DeviceRow, there = false) =>
  canTick(ticks, row, there) && isTicked(ticks, tickId(row, there)!);

/** The ticked games that are on the device, by their ids there. Null: some
 * ticked ones were not read yet, so nobody knows which they are. */
export function tickedThere(ticks: Ticks, rows: DeviceRows): string[] | null {
  const known = rows.rows.filter((r) => isRowTicked(ticks, r));
  return known.length < tickCount(ticks)
    ? null
    : known.flatMap((r) => r.device?.id ?? []);
}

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

/** The ticks of `now` that were not there `then`, when those were taken. */
export function ticksSince(now: Ticks, then: Ticks): Ticks {
  // A whole filter was taken: only what it left out is still to be taken.
  if (then.all !== null && now.all === then.all) {
    const later = [...then.ids].filter((id) => !now.ids.has(id));
    return { all: null, ids: new Set(later) };
  }
  if (now.all === null)
    return {
      all: null,
      ids: new Set([...now.ids].filter((id) => !isTicked(then, id))),
    };
  return setTicks(now, [...then.ids], false);
}

export const tickAll = (
  rows: DeviceRows,
  held = false,
  there = false,
): Ticks => ({
  all: {
    stamp: rows.stamp,
    games: there ? rows.total : rows.takeable,
    held,
  },
  ids: new Set(),
});

/** The ticks of a whole filter once one game of it was said something of, and
 * only that changed it. `now` are its rows after it, and `before` the ones that
 * were on screen. */
export function ticksAfter(
  ticks: Ticks,
  before: DeviceRows,
  now: DeviceRows,
): Ticks {
  if (ticks.all === null) return ticks;
  const { held } = ticks.all;
  const all = { stamp: now.stamp, games: now.takeable, held };
  const could = new Set(
    before.rows.filter((r) => canTick(ticks, r)).map((r) => r.library!.id),
  );
  const seen = new Set(before.rows.map((r) => r.library?.id));
  // The ones that were not ticked: the user's, and the ones that could not be.
  const ids = now.rows
    .filter((r) => canTick(ticks, r))
    .map((r) => r.library!.id)
    .filter((id) => ticks.ids.has(id) || (seen.has(id) && !could.has(id)));
  const next = { all, ids: new Set(ids) };
  return tickCount(next) <= 0 ? NO_TICKS : next;
}

/** What can be done with the ticked rows. Of the pages that were not read
 * yet nothing is known, so both can. */
export function canDo(
  ticks: Ticks,
  rows: DeviceRows,
): { take: boolean; stop: boolean } {
  const known = rows.rows.filter((r) => isRowTicked(ticks, r));
  if (known.length < tickCount(ticks)) return { take: true, stop: true };
  return {
    take: known.some((r) => r.goes !== 'picked' || r.will === 'held'),
    // A demo goes with its game, and what was there already stays.
    stop: known.some((r) =>
      ['picked', 'collection', 'everything'].includes(r.goes),
    ),
  };
}

const list = (locale: string, parts: string[]) =>
  new Intl.ListFormat(locale).format(parts);

/** «1 actualización, 2 DLC y 1 mod». */
export const tallyText = (
  t: TFunction,
  of: DeviceTally,
  locale: string,
): string =>
  list(
    locale,
    (['updates', 'dlc', 'mods'] as const)
      .filter((p) => of[p] > 0)
      .map((p) => counted(t, `devices.choice.lacks.${p}`, of[p], locale)),
  );

const lacks = (t: TFunction, row: DeviceRow, locale: string): string => {
  const of = noTally();
  // One that stays as it was gets only the mods that were ticked.
  const only = row.goes === 'as-is' && row.will === 'complete';
  for (const { part } of row.missing)
    if (!only || part === 'mods') of[tallied(part)] += 1;
  return tallyText(t, of, locale);
};

const noTally = (): DeviceTally => ({ updates: 0, dlc: 0, mods: 0 });

const tallied = (part: string): keyof DeviceTally =>
  part === 'updates' || part === 'mods' ? part : 'dlc';

/** What goes with some games, and what stays in the library. */
export type Bringing = Pick<DeviceRows, 'brings' | 'stays' | 'all_updates'>;

function add(to: Bringing, r: DeviceRow, times: 1 | -1): void {
  to.brings.updates += times * r.brings.updates;
  to.brings.dlc += times * r.brings.dlc;
  to.brings.mods += times * r.brings.mods;
  if (r.all_updates) to.all_updates += times;
  for (const { part, fit } of r.stays) {
    if (fit.kind === 'goes') continue;
    const of = (to.stays[fit.kind] ??= noTally());
    of[tallied(part)] += times;
  }
}

export function bringOf(rows: readonly DeviceRow[]): Bringing {
  const out: Bringing = {
    brings: noTally(),
    stays: {},
    all_updates: 0,
  };
  for (const r of rows) add(out, r, 1);
  return out;
}

/** Of the ticked ones. Of a whole filter, what the core says of it but for
 * the ones that were taken off, which were read to be taken off. */
export function tickedBring(ticks: Ticks, rows: DeviceRows): Bringing {
  const named = rows.rows.filter(
    (r) => r.library !== null && ticks.ids.has(r.library.id),
  );
  if (!ticks.all) return bringOf(named);
  const { brings, stays, all_updates } = rows;
  const out = structuredClone({ brings, stays, all_updates });
  for (const r of named) add(out, r, -1);
  return out;
}

/** What stays in the library, one line for each reason (spec V24), and
 * when every update goes. */
export function bringNotes(
  t: TFunction,
  { stays, all_updates }: { stays: DeviceStays; all_updates: number },
  locale: string,
): string[] {
  const notes = Object.entries(stays)
    .filter(([, n]) => n.updates + n.dlc + n.mods > 0)
    .map(([why, n]) =>
      t('devices.choice.stays.line', {
        what: tallyText(t, n, locale),
        why: t(`devices.choice.stays.${why}`),
      }),
    );
  if (all_updates > 0)
    notes.push(counted(t, 'devices.choice.allUpdates', all_updates, locale));
  return notes;
}

/** The same of the games of the panel. */
export function staysOf(games: readonly DeviceChoiceGame[]): {
  stays: DeviceStays;
  all_updates: number;
} {
  const stays: DeviceStays = {};
  for (const { part, fit } of games.flatMap((g) => g.stays)) {
    if (fit.kind === 'goes') continue;
    const of = (stays[fit.kind] ??= noTally());
    of[tallied(part)] += 1;
  }
  const several = (g: DeviceChoiceGame) =>
    g.items.filter((i) => i.part === 'updates').length > 1;
  return {
    stays,
    all_updates: games.filter((g) => !g.sure_newest && several(g)).length,
  };
}

/** «Actualización 1.3», «DLC: Extra Stages» or «Mod: Spanish.ips», of a
 * file. */
export function itemName(
  t: TFunction,
  { part, rel, version, newest }: Omit<DeviceItem, 'fit' | 'on_device'>,
): string {
  const say = (key: string, vars: Record<string, string>) =>
    t(`devices.panel.item.${key}`, vars);
  const file = rel.split('/').at(-1)!;
  // Two patches may differ only in their extension.
  if (part === 'mods') return say('mod', { name: file });
  // Without its extension, and without what only identifies the file.
  const bare = file
    .replace(/\.[a-z0-9]{2,4}$/i, '')
    .replace(/\s*\[[^\]]*\]/g, '')
    .trim();
  const name = bare || file;
  if (part !== 'updates') return say('dlc', { name });
  if (version === null) return say('updateFile', { name });
  return say(newest ? 'update' : 'updateOld', { version });
}

/** The name of a part; an extra's is its folder, or the user's own. */
export function partText(t: TFunction, part: string): string {
  if (part === 'updates' || part === 'dlc')
    return t(`devices.panel.part.${part}`);
  if (part === 'extras:root') return t('devices.goes.part.root');
  if (part.startsWith('extras:user:')) return part.slice(12);
  if (part.startsWith('extras:')) return t(`extras.cat.${part.slice(7)}`);
  return t(`devices.goes.part.${part}`);
}

/** The parts that a copy brings, in the order of the matrix. */
export const MATRIX_PARTS = ['updates', 'dlc', 'art', 'demo'] as const;

/** What a game says apart from its device: «No se lleva. DLC: no». */
export function ownText(
  t: TFunction,
  own: Pick<DeviceOwnAnswer, 'refused' | 'parts' | 'items'>,
  locale: string,
): string {
  const say = (key: string, vars = {}) => t(`devices.goes.${key}`, vars);
  return [
    ...(own.refused ? [say('refused')] : []),
    ...own.parts.map(([part, take]) =>
      say('partIs', {
        part: partText(t, part),
        value: say(
          `take.${part === 'updates' && take === 'all' ? 'every' : take}`,
        ),
      }),
    ),
    ...(own.items > 0
      ? [counted(t, 'devices.goes.items', own.items, locale)]
      : []),
  ].join('. ');
}

/** «1 sistema y 2 juegos»: who answers by itself. */
export function whoText(
  t: TFunction,
  systems: number,
  games: number,
  locale: string,
): string {
  const some = (key: string, n: number) =>
    n > 0 ? [counted(t, `devices.goes.${key}`, n, locale)] : [];
  return new Intl.ListFormat(locale).format([
    ...some('ownSystems', systems),
    ...some('ownGames', games),
  ]);
}

/** What will happen to the games that were just taken: only the ones that
 * will be copied are said to be. */
export function takenText(
  t: TFunction,
  taken: PickedGames & { take: boolean },
  name: string,
  locale: string,
): string {
  const say = (key: string, n: number) =>
    n > 0 ? counted(t, `devices.choice.${key}`, n, locale, { name }) : '';
  const { games, to_copy, to_update, waiting } = taken;
  const said = taken.take
    ? [
        say('taken', to_copy),
        say('takenUpdate', to_update),
        say('takenWaiting', waiting),
        say('takenNothing', games - to_copy - to_update - waiting),
        t('devices.choice.notYet'),
      ]
    : games + taken.freed + taken.refused > 0
      ? [
          say('stopped', games),
          say('freed', taken.freed),
          say('refusedToo', taken.refused),
        ]
      : [t('devices.choice.stoppedNone')];
  return [...said, say('keptOwn', taken.kept_own)].filter(Boolean).join(' ');
}

/** What was just decided, and the ones that could not be. */
export function decidedText(
  t: TFunction,
  { decision, done, left }: DecidedGames & { decision: DeviceDecision },
  name: string,
  locale: string,
): string {
  const say = (key: string, n: number) =>
    n > 0 ? counted(t, `devices.choice.${key}`, n, locale, { name }) : '';
  return [
    say(decision === 'both' ? 'keptBoth' : 'keptTheirs', done),
    say('notDecided', left),
    decision === 'both' && done > 0 ? t('devices.choice.notYet') : '',
  ]
    .filter(Boolean)
    .join(' ');
}

/** «Qué pasará». */
export function willText(t: TFunction, row: DeviceRow, locale: string): string {
  const say = (key: string, vars = {}) => t(`devices.choice.will.${key}`, vars);
  if (row.will === 'copy') return say('copy');
  if (row.will === 'complete')
    return say('complete', { what: lacks(t, row, locale) });
  if (row.will === 'decide') return say('decide');
  if (row.will === 'held') return say('held');
  if (row.goes === 'refused') return say('refused');
  if (row.goes === 'system-no') return say('systemNo');
  if (row.instead !== null)
    return say(row.held_since === null ? 'instead' : 'heldOther', {
      title: row.instead,
    });
  if (row.alone && row.goes !== 'no' && row.stays.length > 0)
    return say('stays');
  if (row.goes === 'as-is' && row.missing.length > 0)
    return say('lacking', { what: lacks(t, row, locale) });
  return say('nothing');
}

/** «Con cada juego: su última actualización, sus DLC y su carátula», of what
 * those games have and goes. */
export function withEach(
  t: TFunction,
  { with_each, space }: Pick<DeviceRows, 'with_each' | 'space'>,
  brings: DeviceTally,
  locale: string,
): string {
  const parts = with_each.filter(([part]) =>
    part === 'art'
      ? space.art_place === 'card'
      : part === 'updates' || part === 'dlc'
        ? brings[part] > 0
        : true,
  );
  if (parts.length === 0) return t('devices.choice.with.alone');
  const words = parts.map(([part, take]) =>
    t(`devices.choice.with.${part === 'updates' ? `updates-${take}` : part}`),
  );
  return t('devices.choice.with.each', { parts: list(locale, words) });
}

/** Favorites has no name of its own. */
export const collectionName = (
  t: TFunction,
  c: Pick<FollowedCollection, 'name' | 'system_key'>,
): string =>
  c.system_key === null ? c.name : t(`collections.${c.system_key}`);

/** What is not known yet of the followed collections, a line for each. */
export function followedNotes(
  t: TFunction,
  followed: readonly FollowedCollection[],
  locale: string,
): string[] {
  return followed.flatMap((c) => {
    const name = collectionName(t, c);
    if (c.pending) return [t('devices.choice.followed.pending', { name })];
    if (c.unknown === 0) return [];
    return [
      counted(t, 'devices.choice.followed.unknown', c.unknown, locale, {
        name,
      }),
    ];
  });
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
