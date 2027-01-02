/**
 * What goes with each game, for the mock's devices (devices spec V22, V23
 * and V48): the same three answers as the core, the first that says
 * something, over the updates and DLC that a row may have.
 */
import type {
  DeviceChoice,
  DeviceDraft,
  DeviceGameAnswer,
  DeviceItem,
  DeviceResolved,
  DeviceRow,
  DeviceTake,
} from '../deviceTypes';

const MB = 1_000_000;
const NORMAL: Record<string, DeviceTake> = {
  updates: 'latest',
  dlc: 'all',
  art: 'all',
};
export const ASKED = ['updates', 'dlc', 'art'];

interface OfGame {
  parts: Map<string, DeviceTake>;
  items: Map<string, boolean>;
}

export interface MockRules {
  /** The whole library goes. */
  all: boolean;
  /** Of two versions, the one of RetroAchievements goes. */
  ra: boolean;
  device: Map<string, DeviceTake>;
  systems: Map<string, Map<string, DeviceTake>>;
  /** The systems whose games do not go. */
  off: Set<string>;
  games: Map<string, OfGame>;
  systemOf(game: string): string;
}

export const noRules = (systemOf: MockRules['systemOf']): MockRules => ({
  all: false,
  ra: false,
  device: new Map(),
  systems: new Map(),
  off: new Set(),
  games: new Map(),
  systemOf,
});

export function resolve(
  rules: MockRules,
  game: string | null,
  part: string,
): DeviceResolved {
  const own = game === null ? undefined : rules.games.get(game);
  const said = own?.parts.get(part);
  if (said !== undefined) return { take: said, from: 'game' };
  return resolveSystem(rules, game && rules.systemOf(game), part);
}

/** What a system says; without one, the device. */
export function resolveSystem(
  rules: MockRules,
  system: string | null,
  part: string,
): DeviceResolved {
  const own = system === null ? undefined : rules.systems.get(system);
  const said = own?.get(part);
  if (said !== undefined) return { take: said, from: 'system' };
  const device = rules.device.get(part);
  if (device !== undefined) return { take: device, from: 'device' };
  return { take: NORMAL[part] ?? 'no', from: 'normal' };
}

export function itemGoes(
  rules: MockRules,
  game: string,
  item: DeviceItem,
): boolean {
  const own = rules.games.get(game)?.items.get(item.rel);
  if (own !== undefined) return own;
  return goesBy(resolve(rules, game, item.part).take, item);
}

const goesBy = (take: DeviceTake, item: DeviceItem) =>
  take === 'all' || (take === 'latest' && item.newest);

/** `items`: the ones of the game. A «no» takes the place of what was said
 * of each one, and what is the same as the part is no answer. */
export function setPart(
  rules: MockRules,
  game: string | null,
  part: string,
  take: DeviceTake | null,
  items: readonly DeviceItem[] = [],
): void {
  const inherited =
    game === null
      ? (NORMAL[part] ?? 'no')
      : resolveSystem(rules, rules.systemOf(game), part).take;
  const keep = take !== null && take !== inherited;
  if (game === null) {
    if (keep) rules.device.set(part, take);
    else rules.device.delete(part);
    return;
  }
  const own = rules.games.get(game) ?? { parts: new Map(), items: new Map() };
  if (keep) own.parts.set(part, take);
  else own.parts.delete(part);
  if (take !== null)
    for (const i of items.filter((x) => x.part === part))
      if (take === 'no' || own.items.get(i.rel) === goesBy(take, i))
        own.items.delete(i.rel);
  rules.games.set(game, own);
  tidy(rules, game);
}

/** What the device says already is no answer of the system. */
export function setSystemPart(
  rules: MockRules,
  system: string,
  part: string,
  take: DeviceTake | null,
): void {
  const own = rules.systems.get(system) ?? new Map<string, DeviceTake>();
  if (take !== null && take !== resolve(rules, null, part).take)
    own.set(part, take);
  else own.delete(part);
  if (own.size > 0) rules.systems.set(system, own);
  else rules.systems.delete(system);
}

export function setItem(
  rules: MockRules,
  game: string,
  rel: string,
  take: boolean | null,
  items: readonly DeviceItem[] = [],
): void {
  const own = rules.games.get(game) ?? { parts: new Map(), items: new Map() };
  const item = items.find((i) => i.rel === rel);
  const same =
    item && goesBy(resolve(rules, game, item.part).take, item) === take;
  if (take === null || same) own.items.delete(rel);
  else own.items.set(rel, take);
  rules.games.set(game, own);
  tidy(rules, game);
}

function tidy(rules: MockRules, game: string) {
  const own = rules.games.get(game);
  if (own && own.parts.size + own.items.size === 0) rules.games.delete(game);
}

/** A game with its own answer. */
export const isOwn = (rules: MockRules, game: string) => rules.games.has(game);

/** Every update and DLC that a row may bring, whatever is wanted. */
export function itemsOf(r: DeviceRow, i: number): DeviceItem[] {
  if (r.status !== 'only-library' || r.alone) return r.missing;
  const item = (
    part: 'updates' | 'dlc',
    name: string,
    version: string | null,
    newest = true,
  ): DeviceItem => ({
    part,
    rel: `${part === 'dlc' ? 'DLC' : 'Updates'}/${name}.nsp`,
    bytes: (part === 'dlc' ? 120 : 30) * MB,
    version,
    newest,
    fit: { kind: 'goes' },
    on_device: false,
  });
  const { updates, dlc } = r.brings;
  const old = updates === 1 && i % 2 === 0;
  return [
    ...Array.from({ length: updates }, (_, n) =>
      item('updates', `v1.${n + 2}`, `1.${n + 2}`),
    ),
    ...(old ? [item('updates', 'v1.1', '1.1', false)] : []),
    ...['Extra Stages', 'Soundtrack', 'Golden Suit']
      .slice(0, dlc)
      .map((name) => item('dlc', name, null)),
  ];
}

/** `take_draft` of the core. */
export function applyDraft(
  rules: MockRules,
  draft: DeviceDraft,
  /** The updates and DLC of a game that the panel shows. */
  itemsOf: (game: string) => readonly DeviceItem[],
): number {
  const before = cloneRules(rules);
  if (draft.next)
    for (const [part, take] of draft.all) setPart(rules, null, part, take);
  const apart = new Map(draft.own);
  let kept = 0;
  for (const id of draft.games) {
    const own = apart.get(id);
    if (own) answer(rules, id, own, itemsOf(id));
    else if (isOwn(before, id)) {
      kept += 1;
      // It was shown as it is: what it took from the device is its own now.
      if (draft.next)
        for (const [part] of draft.all)
          if (!before.games.get(id)!.parts.has(part))
            setPart(rules, id, part, resolve(before, id, part).take);
    } else for (const [part, take] of draft.all) setPart(rules, id, part, take);
  }
  return kept;
}

/** Only what was shown is answered again. */
function answer(
  rules: MockRules,
  id: string,
  said: DeviceGameAnswer,
  items: readonly DeviceItem[],
) {
  for (const i of items) setItem(rules, id, i.rel, null);
  for (const [part, take] of said.parts) setPart(rules, id, part, take);
  for (const [rel, take] of said.items) setItem(rules, id, rel, take, items);
}

/** Whether what goes with a game would change with other answers of the
 * device. */
export function wouldChange(
  rules: MockRules,
  all: DeviceDraft['all'],
  game: string,
  items: readonly DeviceItem[],
  covers: boolean,
): boolean {
  const then = cloneRules(rules);
  for (const [part, take] of all) setPart(then, null, part, take);
  const art = (r: MockRules) => resolve(r, game, 'art').take;
  return (
    items.some((i) => itemGoes(rules, game, i) !== itemGoes(then, game, i)) ||
    (covers && art(rules) !== art(then))
  );
}

export const cloneRules = (r: MockRules): MockRules => ({
  all: r.all,
  ra: r.ra,
  device: new Map(r.device),
  systems: new Map([...r.systems].map(([id, own]) => [id, new Map(own)])),
  off: new Set(r.off),
  systemOf: r.systemOf,
  games: new Map(
    [...r.games].map(([id, own]) => [
      id,
      { parts: new Map(own.parts), items: new Map(own.items) },
    ]),
  ),
});

/** `choice` of the core. */
export function choiceOf(
  rules: MockRules,
  rows: readonly DeviceRow[],
  items: (r: DeviceRow) => DeviceItem[],
  art_place: DeviceChoice['art_place'],
  off: number,
): DeviceChoice {
  return {
    games: rows.map((r) => {
      const { id, title, bytes } = r.library!;
      const there = r.device !== null;
      return {
        id,
        title,
        system_id: r.system_id,
        bytes: there ? 0 : bytes,
        there,
        goes: r.goes,
        own: isOwn(rules, id),
        art: resolve(rules, id, 'art').take,
        art_bytes: there ? 0 : 300_000,
        items: items(r).map((i) => ({ ...i, take: itemGoes(rules, id, i) })),
        stays: r.stays,
        sure_newest: !(items(r).filter((i) => i.part === 'updates').length > 2),
      };
    }),
    off,
    normal: ASKED.map((p) => [p, resolve(rules, null, p)]),
    systems: [...new Set(rows.map((r) => r.system_id))].sort().flatMap((s) => {
      const says = [...(rules.systems.get(s) ?? [])];
      const asked = says.filter(([p]) => ASKED.includes(p));
      return asked.length > 0 ? [[s, asked] as [string, typeof asked]] : [];
    }),
    art_place,
  };
}
