import { describe, expect, it } from 'vitest';

import type {
  DeviceChoice,
  DeviceChoiceGame,
  DeviceChoiceItem,
  DeviceTake,
} from '@/ipc/types';

import {
  applyOver,
  applyToAll,
  gameTick,
  lineState,
  nextChanges,
  ownGames,
  pressLine,
  setGames,
  setItem,
  startPanel,
  takenGames,
  ticksOf,
  toDraft,
  updatesSaid,
  type Panel,
} from './choicePanel';

const item = (
  rel: string,
  patch: Partial<DeviceChoiceItem> = {},
): DeviceChoiceItem => ({
  part: rel.startsWith('DLC') ? 'dlc' : 'updates',
  rel,
  bytes: 10,
  version: null,
  newest: true,
  fit: { kind: 'goes' },
  on_device: false,
  take: patch.newest !== false,
  ...patch,
});

const game = (
  id: string,
  items: DeviceChoiceItem[] = [],
  patch: Partial<DeviceChoiceGame> = {},
): DeviceChoiceGame => ({
  id,
  title: id.toUpperCase(),
  system_id: 'gba',
  bytes: 100,
  there: false,
  goes: 'no',
  own: false,
  art: 'all',
  art_bytes: 1,
  items,
  stays: [],
  sure_newest: true,
  ...patch,
});

const choice = (
  games: DeviceChoiceGame[],
  systems: DeviceChoice['systems'] = [],
): DeviceChoice => ({
  games,
  systems,
  off: 0,
  normal: [
    ['updates', { take: 'latest', from: 'normal' }],
    ['dlc', { take: 'all', from: 'normal' }],
    ['art', { take: 'all', from: 'normal' }],
  ],
  art_place: 'card',
});

const there = { there: true, goes: 'as-is', bytes: 0, art_bytes: 0 } as const;
const A = game('a', [
  item('Updates/2'),
  item('Updates/1', { newest: false }),
  item('DLC/x'),
  item('DLC/y'),
]);
const B = game('b', [item('DLC/z')]);
const C = game('c');
const on = (p: Panel, id: string) => [
  ...ticksOf(
    p,
    p.choice.games.find((g) => g.id === id)!,
  ).on,
];

describe('a system with its own answer', () => {
  const P = game('p', [item('DLC/p', { take: false }), item('Updates/p')], {
    system_id: 'ps2',
  });
  const start = () =>
    startPanel(choice([A, B, P], [['ps2', [['dlc', 'no']]]]), 'take');

  it('starts_as_the_system_says_and_sends_nothing', () => {
    const p = start();
    expect(on(p, 'p')).toEqual(['Updates/p']);
    expect(on(p, 'b')).toEqual(['DLC/z']);
    expect(lineState(p, 'dlc')).toMatchObject({ state: 'some', chosen: 3 });
    expect(ownGames(p)).toEqual([]);
    expect(toDraft(p)).toMatchObject({ all: [], own: [] });
  });

  it('for_all_is_for_its_games_too', () => {
    const p = pressLine(start(), 'dlc');
    expect(on(p, 'p')).toEqual(['Updates/p', 'DLC/p'].reverse());
    expect(lineState(p, 'dlc').state).toBe('all');
    // It is the normal of the device, and has to be said for that system.
    expect(nextChanges(p)).toEqual([]);
    expect(toDraft(p)).toMatchObject({ all: [['dlc', 'all']], own: [] });
    expect(on(pressLine(p, 'dlc'), 'p')).toEqual(['Updates/p']);
  });

  it('the_updates_say_what_the_ticks_say', () => {
    const two = [item('Updates/2'), item('Updates/1', { newest: false })];
    const G = game('g', two);
    const Q = game('q', two, { system_id: 'ps2' });
    const of = (
      games: DeviceChoiceGame[],
      device: DeviceTake,
      system: DeviceTake,
    ) => {
      const c = choice(games, [['ps2', [['updates', system]]]]);
      const normal = c.normal.map(([p, says]) =>
        p === 'updates'
          ? ([p, { ...says, take: device }] as (typeof c.normal)[number])
          : ([p, says] as (typeof c.normal)[number]),
      );
      return startPanel({ ...c, normal }, 'take');
    };
    const line = (p: Panel) => {
      const { chosen, total } = lineState(p, 'updates');
      return [updatesSaid(p), chosen, total];
    };
    expect(line(of([Q], 'latest', 'all'))).toEqual(['all', 2, 2]);
    expect(line(of([Q], 'all', 'latest'))).toEqual(['latest', 1, 1]);
    expect(line(of([Q], 'latest', 'no'))).toEqual(['no', 0, 1]);
    // Of systems with different answers, none of them is said for all.
    const both = of([G, Q], 'latest', 'all');
    expect(line(both)).toEqual(['mixed', 3, 3]);
    expect(line(applyToAll(both, 'updates', 'latest'))).toEqual([
      'latest',
      2,
      2,
    ]);
    expect(line(setGames(both, ['g'], false))).toEqual(['all', 2, 2]);
  });

  it('one_of_its_games_says_only_what_changed', () => {
    const none = game('p', [item('Updates/p')], { system_id: 'ps2' });
    let p = startPanel(choice([none], [['ps2', [['dlc', 'no']]]]), 'take');
    p = setItem(p, 'p', 'Updates/p', false);
    expect(toDraft(p).own[0]![1].parts).toContainEqual(['dlc', 'no']);
  });
});

describe('what goes with each game', () => {
  it('what_is_new_starts_as_the_normal', () => {
    const p = startPanel(choice([A, B, C]), 'take');
    expect(on(p, 'a')).toEqual(['Updates/2', 'DLC/x', 'DLC/y']);
    expect(lineState(p, 'dlc')).toEqual({
      state: 'all',
      chosen: 3,
      total: 3,
      games: 2,
      bytes: 30,
    });
    // An old update that nobody asked for does not make it half.
    expect(lineState(p, 'updates')).toMatchObject({ state: 'all', total: 1 });
    expect(lineState(p, 'art')).toMatchObject({ state: 'all', games: 3 });
    expect(takenGames(p)).toHaveLength(3);
  });

  it('an_answer_equal_to_the_normal_sends_nothing', () => {
    let p = startPanel(choice([A, B, C]), 'take');
    const nothing = {
      games: ['a', 'b', 'c'],
      all: [],
      own: [],
      next: false,
      keep: false,
    };
    expect(toDraft(p)).toEqual(nothing);
    p = applyToAll(applyToAll(p, 'dlc', 'no'), 'dlc', 'all');
    p = setItem(setItem(p, 'a', 'DLC/x', false), 'a', 'DLC/x', true);
    expect(toDraft(p)).toEqual(nothing);
    expect(ownGames(p)).toEqual([]);
  });

  it('for_all_leaves_an_own_answer', () => {
    let p = startPanel(choice([A, B, C]), 'take');
    p = setItem(p, 'a', 'DLC/y', false);
    expect(lineState(p, 'dlc')).toMatchObject({
      state: 'some',
      chosen: 2,
      total: 3,
    });
    p = applyToAll(p, 'dlc', 'no');
    expect(on(p, 'a')).toEqual(['Updates/2', 'DLC/x']);
    expect(on(p, 'b')).toEqual([]);
    expect(ownGames(p).map((g) => g.id)).toEqual(['a']);
    expect(toDraft(p)).toMatchObject({
      all: [['dlc', 'no']],
      own: [
        [
          'a',
          {
            parts: [
              ['updates', 'latest'],
              ['dlc', 'no'],
              ['art', 'all'],
            ],
            items: [['DLC/x', true]],
          },
        ],
      ],
    });
  });

  it('apply_to_those_too_changes_them', () => {
    let p = startPanel(choice([A, B]), 'take');
    p = applyToAll(setItem(p, 'a', 'DLC/y', false), 'dlc', 'no');
    p = applyOver(p);
    expect(on(p, 'a')).toEqual(['Updates/2']);
    expect(ownGames(p)).toEqual([]);
    expect(toDraft(p)).toMatchObject({ all: [['dlc', 'no']], own: [] });
  });

  it('an answer from before is kept, and is said again only when changed', () => {
    const own = game('o', [item('DLC/q', { take: false })], { own: true });
    let p = startPanel(choice([own, B]), 'take');
    expect(on(p, 'o')).toEqual([]);
    expect(ownGames(p).map((g) => g.id)).toEqual(['o']);
    expect(toDraft(p)).toMatchObject({ games: ['o', 'b'], own: [] });
    p = applyOver(p);
    expect(on(p, 'o')).toEqual(['DLC/q']);
    // Its answer is taken away, which has to be sent.
    expect(toDraft(p).own.map(([id]) => id)).toEqual(['o']);
  });

  it('a_game_can_be_left_out', () => {
    let p = startPanel(choice([A, B, C]), 'take');
    p = setGames(p, ['a'], false);
    expect(gameTick(p, A)).toBe(false);
    expect(toDraft(p).games).toEqual(['b', 'c']);
    expect(lineState(p, 'dlc')).toMatchObject({ total: 1, games: 1 });
    // To tick one of its DLC takes it again.
    p = setItem(p, 'a', 'DLC/x', true);
    expect(toDraft(p).games).toEqual(['a', 'b', 'c']);
  });

  it('one_of_a_game_that_was_left_out_takes_only_that_one', () => {
    let p = startPanel(choice([A, B]), 'take');
    p = setItem(setGames(p, ['a'], false), 'a', 'DLC/x', true);
    expect(on(p, 'a')).toEqual(['DLC/x']);
    // Its cover was not ticked either.
    expect(ticksOf(p, A).art).toBe(false);
    p = setItem(setGames(p, ['b'], false), 'b', null, true);
    expect(ticksOf(p, B)).toMatchObject({ art: true });
    expect(on(p, 'b')).toEqual([]);
  });

  it('the_tick_of_a_line_always_changes_what_it_draws', () => {
    const chosen = (p: Panel) => lineState(p, 'dlc').chosen;
    // One game with two, and one of them unticked.
    let p = setItem(startPanel(choice([A]), 'take'), 'a', 'DLC/y', false);
    expect(lineState(p, 'dlc')).toMatchObject({ state: 'some', chosen: 1 });
    p = pressLine(p, 'dlc');
    expect(lineState(p, 'dlc')).toMatchObject({ state: 'all', chosen: 2 });
    expect(chosen(pressLine(p, 'dlc'))).toBe(0);
    // With another that follows it, and with one answered before.
    const own = game('o', [item('DLC/q', { take: false })], { own: true });
    for (const games of [[A, B], [own], [own, B]]) {
      p = startPanel(choice(games), 'take');
      if (games.includes(A)) p = setItem(p, 'a', 'DLC/y', false);
      for (let i = 0; i < 4; i += 1) {
        const then = pressLine(p, 'dlc');
        expect(chosen(then)).not.toBe(chosen(p));
        p = then;
      }
    }
    // The other parts of the game that was answered stay.
    p = setItem(startPanel(choice([A]), 'take'), 'a', 'Updates/2', false);
    p = pressLine(setItem(p, 'a', 'DLC/y', false), 'dlc');
    expect(on(p, 'a')).toEqual(['DLC/x', 'DLC/y']);
  });

  it('what_a_game_does_not_show_is_not_answered_again', () => {
    // It has an answer of before on its updates, and none is shown.
    const own = game('o', [item('DLC/q'), item('DLC/r')], {
      own: true,
      there: true,
      goes: 'picked',
      art_bytes: 0,
    });
    const p = setItem(startPanel(choice([own]), 'change'), 'o', 'DLC/q', false);
    expect(toDraft(p).own).toEqual([
      [
        'o',
        { parts: [['dlc', 'all']], items: [['DLC/q', false]], over_own: true },
      ],
    ]);
  });

  it('what_was_there_starts_unticked', () => {
    const d = game('d', [item('Updates/2'), item('DLC/w')], there);
    const e = game('e', [item('DLC/v')], there);
    let p = startPanel(choice([d, e]), 'lacking');
    expect(p.choice.games.some((g) => gameTick(p, g))).toBe(false);
    expect(lineState(p, 'dlc')).toMatchObject({ state: 'none', total: 2 });
    expect(toDraft(p).games).toEqual([]);
    // One game takes what is normal; a line, its part of them all.
    const one = setGames(p, ['d'], true);
    expect(on(one, 'd')).toEqual(['Updates/2', 'DLC/w']);
    expect(toDraft(one).games).toEqual(['d']);
    p = applyToAll(p, 'dlc', 'all');
    expect(toDraft(p).games).toEqual(['d', 'e']);
    // Of a part that a game does not have nothing is answered.
    expect(toDraft(p).own).toEqual([
      [
        'd',
        {
          parts: [
            ['updates', 'no'],
            ['dlc', 'all'],
          ],
          items: [],
          over_own: true,
        },
      ],
      ['e', { parts: [['dlc', 'all']], items: [], over_own: true }],
    ]);
  });

  it('a game that goes already is answered when all of it is unticked', () => {
    const f = game('f', [item('DLC/u')], { ...there, goes: 'collection' });
    let p = startPanel(choice([f]), 'news');
    p = setGames(p, ['f'], false);
    expect(gameTick(p, f)).toBe(false);
    expect(toDraft(p)).toMatchObject({
      games: ['f'],
      own: [['f', { parts: expect.arrayContaining([['dlc', 'no']]) }]],
      keep: true,
    });
  });

  it('for_the_next_ones_changes_the_device_and_starts_off', () => {
    let p = startPanel(choice([A, B]), 'take');
    expect(p.next).toBe(false);
    expect(nextChanges(p)).toEqual([]);
    p = { ...applyToAll(p, 'dlc', 'no'), next: true };
    expect(nextChanges(p)).toEqual([['dlc', 'no']]);
    expect(toDraft(p)).toMatchObject({ all: [['dlc', 'no']], next: true });
    // Nothing is left to say of the next ones.
    p = applyToAll(p, 'dlc', 'all');
    expect(toDraft(p).next).toBe(false);
  });
});
