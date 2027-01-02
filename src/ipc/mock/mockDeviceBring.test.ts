/**
 * The mock answers as Rust does: `src-tauri/tests/device_bring.rs` has the
 * same rules. Change both.
 */
import { expect, it } from 'vitest';

import { CONFLICTS, NOT_BROUGHT } from '../deviceBringTypes';
import type {
  BothAnswers,
  ConflictAnswer,
  DeviceBringGames,
  DeviceCopyView,
  DeviceRowsQuery,
} from '../types';
import { FIXTURE_NOW } from './fixture';
import { createMockBackend } from './mockBackend';
import { MOCK_BRING_JOB, type MockBringScenario } from './mockDeviceBring';

const FILTER: DeviceRowsQuery = {
  status: null,
  todo: null,
  chosen: false,
  there: true,
  system: null,
  text: '',
  by_size: false,
  offset: 0,
  limit: 20_000,
};
const ONLY: DeviceBringGames = {
  filter: { ...FILTER, status: 'only-device' },
};
const NOTHING_SAID: BothAnswers = { of_kind: {}, of_game: {}, seen: null };

async function card(scenario: MockBringScenario) {
  const b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    storage: null,
    devices: scenario,
    library: 'two-roots',
  });
  let ended: ((view: DeviceCopyView) => void) | null = null;
  const tasks: string[] = [];
  await b.onDeviceCopy((v) => {
    if (tasks.at(-1) !== v.task) tasks.push(v.task);
    if (v.state === 'ended') ended?.(v);
  });
  const wait = async <T>(start: () => Promise<T>) => {
    const end = new Promise<DeviceCopyView>((done) => (ended = done));
    const answer = await start();
    return { answer, end };
  };
  const bring = async (of = ONLY) => {
    const { plan, token } = await b.planDeviceImport('dev-1', of);
    const { end } = await wait(() => b.applyDeviceImport('dev-1', token, true));
    return { plan, end: (await end).end!.bring! };
  };
  const undo = async () => {
    const asked = await b.undoDeviceSync({ job: MOCK_BRING_JOB });
    if (asked.kind !== 'ask-back') throw new Error(`not asked: ${asked.kind}`);
    const { end } = await wait(() =>
      b.undoDeviceSync({ job: MOCK_BRING_JOB, token: asked.token }),
    );
    return { question: asked.question, end: (await end).end!.bring! };
  };
  const only = async () =>
    (await b.planDeviceImport('dev-1', ONLY)).plan.games.length;
  return { b, bring, undo, only, wait, tasks };
}

it('what is only there comes, and its undo takes it out again', async () => {
  const { b, bring, undo, only } = await card('bring');
  const { plan, end } = await bring();
  expect(plan.games.length).toBeGreaterThan(3);
  expect(end.done).toHaveLength(plan.games.length);
  expect(await only()).toBe(0);
  const job = (await b.jobHistory()).find((h) => h.job === MOCK_BRING_JOB)!;
  expect(job).toMatchObject({ kind: 'bring', undone: false });
  const back = await undo();
  expect(back.question).toMatchObject({ away: false, later: [] });
  expect(back.end.back!.gone).toHaveLength(plan.games.length);
  expect(await only()).toBe(plan.games.length);
});

it('a list can have every reason to leave a game there', async () => {
  const { b } = await card('bring-left');
  const { plan } = await b.planDeviceImport('dev-1', { filter: FILTER });
  const whys = new Set(plan.left.map((l) => l.why.kind));
  expect([...NOT_BROUGHT].filter((k) => !whys.has(k))).toEqual([]);
});

it('games that the library has are no failure at the end', async () => {
  const { bring } = await card('bring');
  const { plan, end } = await bring({ filter: FILTER });
  const had = plan.left.filter((l) =>
    ['in-library', 'other-format'].includes(l.why.kind),
  );
  expect(end.had).toBe(had.length);
  expect(end.left).toHaveLength(plan.left.length - had.length);
});

it('a list that changed is shown again and brings nothing', async () => {
  const { b, only } = await card('bring-expired');
  const before = await b.planDeviceImport('dev-1', ONLY);
  const answer = await b.applyDeviceImport('dev-1', before.token, false);
  if (answer.kind !== 'expired') throw new Error(answer.kind);
  expect(answer.plan.plan.games).toHaveLength(before.plan.games.length - 1);
  expect(await only()).toBe(before.plan.games.length - 1);
});

it.each([
  ['bring-unplugged', 'card'],
  ['bring-full', 'full'],
] as const)('%s stops and waits', async (scenario, kind) => {
  const { b, bring } = await card(scenario);
  const { plan, end } = await bring();
  expect(end.paused?.kind).toBe(kind);
  expect(end.done.length + end.waiting).toBe(plan.games.length);
  const d = (await b.listDevices()).devices.find((x) => x.id === 'dev-1')!;
  expect(d.job).toMatchObject({ task: 'bring', done: end.done.length });
});

it('one that stopped goes on without a question', async () => {
  const { b, wait } = await card('bring-paused');
  const { answer, end } = await wait(() =>
    b.resumeDeviceSync({ job: MOCK_BRING_JOB }),
  );
  expect(answer).toEqual({ kind: 'started' });
  expect((await end).end!.bring).toMatchObject({ paused: null, waiting: 0 });
});

it('an undo says what stays, and what waits for the card', async () => {
  const kept = await card('bring-undone-kept');
  await kept.bring();
  const { back } = (await kept.undo()).end;
  expect(back!.kept.map((k) => k.why)).toEqual(['only-copy', 'changed']);
  const away = await card('bring-undone-away');
  await away.bring();
  const { question, end } = await away.undo();
  expect(question.away).toBe(true);
  expect(end.back).toMatchObject({ away: true, gone: [] });
  const later = await card('bring-later');
  await later.bring();
  expect((await later.undo()).question.later).toHaveLength(1);
});

it('every conflict is there, and nothing is answered at first', async () => {
  const { b } = await card('both-many');
  const { conflicts, bring } = await b.planDeviceBoth('dev-1', NOTHING_SAID);
  const kinds = new Set(conflicts.map((c) => c.conflict));
  expect([...CONFLICTS].filter((k) => !kinds.has(k))).toEqual([]);
  expect(conflicts.length).toBeGreaterThan(200);
  expect(conflicts.every((c) => c.answer === 'leave')).toBe(true);
  expect(conflicts.every((c) => c.offers[0] === 'leave')).toBe(true);
  expect(bring.games).toEqual([]);
});

it('the answer of a game counts more than the one of its kind', async () => {
  const { b } = await card('both');
  const first = await b.planDeviceBoth('dev-1', NOTHING_SAID);
  const mine = first.conflicts.filter((c) => c.conflict === 'only-device');
  const said = (of_game: Record<string, ConflictAnswer>) =>
    b.planDeviceBoth('dev-1', {
      of_kind: { 'only-device': 'bring' },
      of_game,
      seen: null,
    });
  expect((await said({})).bring.games).toHaveLength(mine.length);
  const but = await said({ [mine[0]!.id]: 'leave', gone: 'bring' });
  expect(but.bring.games).toHaveLength(mine.length - 1);
  expect(but.dropped).toEqual(['gone']);
  const some = await b.planDeviceBoth('dev-1', {
    of_kind: { 'only-device': 'bring' },
    of_game: {},
    seen: { 'only-device': [mine[0]!.id] },
  });
  expect(some.bring.games.map((g) => g.id)).toEqual([mine[0]!.id]);
});

it('both directions run in order and end in one', async () => {
  const { b, wait, tasks } = await card('both');
  const plan = await b.planDeviceBoth('dev-1', {
    ...NOTHING_SAID,
    of_kind: { 'only-device': 'bring' },
  });
  const { end } = await wait(() =>
    b.applyDeviceBoth('dev-1', plan.token, true, true),
  );
  const view = await end;
  expect(view.both).toBe(true);
  expect(view.end!.done).toHaveLength(plan.copy.games.length);
  expect(view.end!.bring!.done).toHaveLength(plan.bring.games.length);
  expect(tasks).toEqual(['copy', 'bring']);
});

it('only answers are kept, and nothing runs', async () => {
  const { b } = await card('both-nothing');
  const plan = await b.planDeviceBoth('dev-1', NOTHING_SAID);
  expect(plan.copy.games).toEqual([]);
  expect(await b.applyDeviceBoth('dev-1', plan.token, true, true)).toEqual({
    kind: 'kept',
  });
});

it('the second part says why it did not start', async () => {
  const { b, wait } = await card('both-changed');
  const plan = await b.planDeviceBoth('dev-1', {
    ...NOTHING_SAID,
    of_kind: { 'only-device': 'bring' },
  });
  const { end } = await wait(() =>
    b.applyDeviceBoth('dev-1', plan.token, true, true),
  );
  expect((await end).end!.bring).toMatchObject({
    not_started: 'changed',
    done: [],
  });
});
