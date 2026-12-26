// The panel of what goes with each game, for all or one by one (devices
// spec V48 and §11.5.1): what the user says there, until it is stored.
import type {
  DeviceChoice,
  DeviceChoiceGame,
  DeviceDraft,
  DeviceGameAnswer,
  DeviceTake,
} from '@/ipc/types';

export const ASKED_PARTS = ['updates', 'dlc', 'art'] as const;
export type AskedPart = (typeof ASKED_PARTS)[number];
/** Games to take, what they had there lacks, or, of the ones that go
 * already, what is new of them or what goes with them. */
export type PanelKind = 'take' | 'lacking' | 'news' | 'change';

/** What goes with one game: its updates and DLC by `rel`, and its cover. */
export interface GameTicks {
  on: ReadonlySet<string>;
  art: boolean;
}

interface Own extends GameTicks {
  /** It is the answer it had, and nobody changed it here. */
  stored: boolean;
}

export interface Panel {
  kind: PanelKind;
  choice: DeviceChoice;
  /** «Para todos». */
  all: Readonly<Record<AskedPart, DeviceTake>>;
  /** The lines of it that the user answered here: they are for every game.
   * The others are as each system says. */
  said: ReadonlySet<AskedPart>;
  /** The games that are not taken. */
  left: ReadonlySet<string>;
  /** The ones that do not follow «Para todos». */
  own: ReadonlyMap<string, Own>;
  /** It is for the next ones too. */
  next: boolean;
}

const normalOf = (choice: DeviceChoice, part: AskedPart): DeviceTake =>
  choice.normal.find(([p]) => p === part)?.[1].take ?? 'no';

/** What a part takes when it is ticked. */
export function takeWhenOn(choice: DeviceChoice, part: AskedPart): DeviceTake {
  const normal = normalOf(choice, part);
  if (normal !== 'no') return normal;
  return part === 'updates' ? 'latest' : 'all';
}

export function startPanel(choice: DeviceChoice, kind: PanelKind): Panel {
  const nothing = kind === 'lacking';
  const normal = (part: AskedPart) => (nothing ? 'no' : normalOf(choice, part));
  const own = new Map<string, Own>();
  for (const g of choice.games)
    if (g.own)
      own.set(g.id, {
        on: new Set(
          nothing ? [] : g.items.filter((i) => i.take).map((i) => i.rel),
        ),
        art: !nothing && g.art !== 'no',
        stored: true,
      });
  return {
    kind,
    choice,
    all: {
      updates: normal('updates'),
      dlc: normal('dlc'),
      art: normal('art'),
    },
    said: new Set(nothing ? ASKED_PARTS : []),
    left: new Set(),
    own,
    next: false,
  };
}

const goesBy = (take: DeviceTake, newest: boolean) =>
  take === 'all' || (take === 'latest' && newest);

/** What «Para todos» is for one game. */
function allOf(panel: Panel, g: DeviceChoiceGame): Panel['all'] {
  const system = panel.choice.systems.find(([id]) => id === g.system_id);
  const out = { ...panel.all };
  for (const [part, take] of system?.[1] ?? []) {
    const asked = part as AskedPart;
    if (!panel.said.has(asked)) out[asked] = take;
  }
  return out;
}

function ticksBy(all: Panel['all'], g: DeviceChoiceGame): GameTicks {
  const on = g.items
    .filter((i) => goesBy(all[i.part as AskedPart], i.newest))
    .map((i) => i.rel);
  return { on: new Set(on), art: all.art !== 'no' };
}

const followAll = (panel: Panel, g: DeviceChoiceGame): GameTicks =>
  ticksBy(allOf(panel, g), g);

export const ticksOf = (panel: Panel, g: DeviceChoiceGame): GameTicks =>
  panel.own.get(g.id) ?? followAll(panel, g);

/** It goes whatever is said here: only what goes with it is answered. */
const goesAlready = (g: DeviceChoiceGame) =>
  g.there && ['picked', 'collection', 'everything'].includes(g.goes);

/** Of one that is there, whether something of it is added. */
export function gameTick(panel: Panel, g: DeviceChoiceGame): boolean {
  if (panel.left.has(g.id)) return false;
  return !g.there || g.items.length === 0 || ticksOf(panel, g).on.size > 0;
}

/** The ones that are stored. */
export const takenGames = (panel: Panel): DeviceChoiceGame[] =>
  panel.choice.games.filter((g) => gameTick(panel, g) || goesAlready(g));

export const ownGames = (panel: Panel): DeviceChoiceGame[] =>
  panel.choice.games.filter(
    (g) => panel.own.has(g.id) && !panel.left.has(g.id),
  );

export const applyToAll = (
  panel: Panel,
  part: AskedPart,
  take: DeviceTake,
): Panel => ({
  ...panel,
  all: { ...panel.all, [part]: take },
  said: new Set([...panel.said, part]),
});

/** «Aplicar lo de todos también a esos». */
export const applyOver = (panel: Panel): Panel => ({
  ...panel,
  own: new Map(),
});

const sameTicks = (a: GameTicks, b: GameTicks) =>
  a.art === b.art &&
  a.on.size === b.on.size &&
  [...a.on].every((r) => b.on.has(r));

/** Notes what goes with one; the same as the rest is no answer of its own. */
function note(
  panel: Panel,
  own: Map<string, Own>,
  g: DeviceChoiceGame,
  ticks: GameTicks,
) {
  if (sameTicks(ticks, followAll(panel, g))) own.delete(g.id);
  else own.set(g.id, { on: ticks.on, art: ticks.art, stored: false });
}

export function setGames(
  panel: Panel,
  ids: readonly string[],
  on: boolean,
): Panel {
  const left = new Set(panel.left);
  const own = new Map(panel.own);
  const wanted = new Set(ids);
  const normal = {
    updates: takeWhenOn(panel.choice, 'updates'),
    dlc: takeWhenOn(panel.choice, 'dlc'),
    art: panel.all.art,
  };
  for (const g of panel.choice.games) {
    if (!wanted.has(g.id)) continue;
    const before = gameTick(panel, g);
    if (on) {
      left.delete(g.id);
      if (before || !g.there || ticksOf(panel, g).on.size > 0) continue;
      const all = followAll(panel, g);
      note(panel, own, g, all.on.size > 0 ? all : ticksBy(normal, g));
    } else if (!goesAlready(g)) left.add(g.id);
    else note(panel, own, g, { ...ticksOf(panel, g), on: new Set() });
  }
  return { ...panel, left, own };
}

/** One update or DLC of a game, or its cover (`null`). */
export function setItem(
  panel: Panel,
  id: string,
  rel: string | null,
  on: boolean,
): Panel {
  const g = panel.choice.games.find((x) => x.id === id);
  if (!g) return panel;
  // Of a game that was left out nothing was ticked, and only this is now.
  const none: GameTicks = { on: new Set(), art: false };
  const ticks = on && panel.left.has(id) ? none : ticksOf(panel, g);
  const next = new Set(ticks.on);
  if (rel !== null && on) next.add(rel);
  else if (rel !== null) next.delete(rel);
  const own = new Map(panel.own);
  note(panel, own, g, { on: next, art: rel === null ? on : ticks.art });
  const left = new Set(panel.left);
  if (on) left.delete(id);
  return { ...panel, own, left };
}

/** A line of «Para todos». */
export interface LineState {
  state: 'all' | 'some' | 'none';
  chosen: number;
  total: number;
  /** How many games have something of it. */
  games: number;
  bytes: number;
}

export function lineState(panel: Panel, part: AskedPart): LineState {
  let [chosen, total, games, bytes] = [0, 0, 0, 0];
  for (const g of panel.choice.games) {
    if (panel.left.has(g.id)) continue;
    const says = allOf(panel, g)[part];
    const wanted = says === 'no' ? takeWhenOn(panel.choice, part) : says;
    const ticks = ticksOf(panel, g);
    const before = total;
    const count = (ticked: boolean, size: number) => {
      total += 1;
      if (ticked) [chosen, bytes] = [chosen + 1, bytes + size];
    };
    if (part === 'art') {
      if (g.art_bytes > 0) count(ticks.art, g.art_bytes);
    } else
      for (const i of g.items) {
        const ticked = ticks.on.has(i.rel);
        // An old update that nobody asks for is not one that is left out.
        if (i.part === part && (ticked || goesBy(wanted, i.newest)))
          count(ticked, i.bytes);
      }
    if (total > before) games += 1;
  }
  const state = chosen === 0 ? 'none' : chosen < total ? 'some' : 'all';
  return { state, chosen, total, games, bytes };
}

/** Which updates the games of the panel take, by the answer for all or by the
 * one of their system. Only the ones with an old update can tell. */
export function updatesSaid(panel: Panel): DeviceTake | 'mixed' {
  const can = panel.choice.games.filter(
    (g) =>
      !panel.left.has(g.id) &&
      g.items.some((i) => i.part === 'updates' && !i.newest),
  );
  // The ones with their own answer are said apart.
  const follow = can.filter((g) => !panel.own.has(g.id));
  const says = new Set(
    (follow.length > 0 ? follow : can).map((g) => allOf(panel, g).updates),
  );
  if (says.size > 1) return 'mixed';
  return [...says][0] ?? panel.all.updates;
}

/** The answer for all on one part, over the ones that had their own. */
function applyPartOver(panel: Panel, part: AskedPart): Panel {
  const own = new Map(panel.own);
  for (const g of ownGames(panel)) {
    const { on, art } = ticksOf(panel, g);
    const all = followAll(panel, g);
    const its = new Set(
      g.items.filter((i) => i.part === part).map((i) => i.rel),
    );
    note(panel, own, g, {
      on: new Set([
        ...[...on].filter((r) => !its.has(r)),
        ...[...all.on].filter((r) => its.has(r)),
      ]),
      art: part === 'art' ? all.art : art,
    });
  }
  return { ...panel, own };
}

/** The tick of a line. The games with their own answer do not follow it, so
 * what it says may change nothing of what it draws: the other answer then,
 * and when none does, theirs. */
export function pressLine(panel: Panel, part: AskedPart): Panel {
  const { state, chosen } = lineState(panel, part);
  const on = takeWhenOn(panel.choice, part);
  const wanted = state === 'all' ? 'no' : on;
  for (const take of [wanted, wanted === 'no' ? on : 'no'] as const) {
    const then = applyToAll(panel, part, take);
    if (lineState(then, part).chosen !== chosen) return then;
  }
  return applyPartOver(applyToAll(panel, part, wanted), part);
}

/** What the device would say from now on, that it does not say yet. */
export const nextChanges = (panel: Panel): [AskedPart, DeviceTake][] =>
  ASKED_PARTS.filter((p) => panel.all[p] !== normalOf(panel.choice, p)).map(
    (p) => [p, panel.all[p]],
  );

/** What is said for all that something does not say yet: the device, or the
 * system of one of the games. */
function saidForAll(panel: Panel): [AskedPart, DeviceTake][] {
  const next = new Map(nextChanges(panel));
  const bySystem = (p: AskedPart) =>
    panel.choice.systems.some(([, says]) => says.some(([q]) => q === p));
  return ASKED_PARTS.filter(
    (p) => next.has(p) || (panel.said.has(p) && bySystem(p)),
  ).map((p) => [p, panel.all[p]]);
}

/** The answer of one game: what its parts say, and the items that are not
 * as their part. One that it had before stays on what is not shown. */
function answerOf(
  panel: Panel,
  g: DeviceChoiceGame,
  { on, art }: GameTicks,
): DeviceGameAnswer {
  const out: DeviceGameAnswer = { parts: [], items: [], over_own: true };
  const kept = g.own && panel.own.has(g.id);
  const only = panel.kind === 'lacking' || kept;
  const all = allOf(panel, g);
  for (const part of ['updates', 'dlc'] as const) {
    const items = g.items.filter((i) => i.part === part);
    if (items.length === 0) {
      if (!only) out.parts.push([part, all[part]]);
      continue;
    }
    const but = (take: DeviceTake) =>
      items.filter((i) => goesBy(take, i.newest) !== on.has(i.rel));
    const takes: DeviceTake[] = [
      all[part],
      takeWhenOn(panel.choice, part),
      'no',
      'all',
    ];
    // The one that leaves the fewest to say apart.
    const take = takes.reduce((a, b) =>
      but(b).length < but(a).length ? b : a,
    );
    out.parts.push([part, take]);
    for (const i of but(take)) out.items.push([i.rel, on.has(i.rel)]);
  }
  const cover = panel.choice.art_place === 'card' && g.art_bytes > 0;
  if (panel.kind !== 'lacking' && (cover || !kept))
    out.parts.push(['art', art ? 'all' : 'no']);
  return out;
}

export function toDraft(panel: Panel): DeviceDraft {
  const taken = takenGames(panel);
  const all = panel.kind === 'lacking' ? [] : saidForAll(panel);
  const own: DeviceDraft['own'] = [];
  for (const g of taken) {
    const said = panel.own.get(g.id);
    if (said?.stored) continue;
    // What it said before is taken away too.
    if (said || g.own || panel.kind === 'lacking')
      own.push([g.id, answerOf(panel, g, ticksOf(panel, g))]);
  }
  return {
    games: taken.map((g) => g.id),
    all,
    own,
    next: panel.next && nextChanges(panel).length > 0,
    keep: panel.kind === 'news' || panel.kind === 'change',
  };
}
