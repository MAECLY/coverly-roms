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
  device: Map<string, DeviceTake>;
  games: Map<string, OfGame>;
}

export const noRules = (): MockRules => ({
  all: false,
  device: new Map(),
  games: new Map(),
});

export function resolve(
  rules: MockRules,
  game: string | null,
  part: string,
): DeviceResolved {
  const own = game === null ? undefined : rules.games.get(game);
  const said = own?.parts.get(part);
  if (said !== undefined) return { take: said, from: 'game' };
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
  const { take } = resolve(rules, game, item.part);
  return take === 'all' || (take === 'latest' && item.newest);
}

export function setPart(
  rules: MockRules,
  game: string | null,
  part: string,
  take: DeviceTake | null,
): void {
  const inherited =
    game === null ? (NORMAL[part] ?? 'no') : resolve(rules, null, part).take;
  const keep = take !== null && take !== inherited;
  if (game === null) {
    if (keep) rules.device.set(part, take);
    else rules.device.delete(part);
    return;
  }
  const own = rules.games.get(game) ?? { parts: new Map(), items: new Map() };
  if (keep) own.parts.set(part, take);
  else own.parts.delete(part);
  rules.games.set(game, own);
  tidy(rules, game);
}

export function setItem(
  rules: MockRules,
  game: string,
  rel: string,
  take: boolean | null,
): void {
  const own = rules.games.get(game) ?? { parts: new Map(), items: new Map() };
  if (take === null) own.items.delete(rel);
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
export function applyDraft(rules: MockRules, draft: DeviceDraft): number {
  if (draft.next)
    for (const [part, take] of draft.all) setPart(rules, null, part, take);
  const apart = new Map(draft.own);
  let kept = 0;
  for (const id of draft.games) {
    const own = apart.get(id);
    if (own) {
      rules.games.delete(id);
      answer(rules, id, own);
    } else if (isOwn(rules, id)) kept += 1;
    else for (const [part, take] of draft.all) setPart(rules, id, part, take);
  }
  return kept;
}

function answer(rules: MockRules, id: string, said: DeviceGameAnswer) {
  for (const [part, take] of said.parts) setPart(rules, id, part, take);
  for (const [rel, take] of said.items) setItem(rules, id, rel, take);
}

export const cloneRules = (r: MockRules): MockRules => ({
  all: r.all,
  device: new Map(r.device),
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
    off: 0,
    normal: ASKED.map((p) => [p, resolve(rules, null, p)]),
    art_place,
  };
}
