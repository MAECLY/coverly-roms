/**
 * The mock answers as Rust does: `src-tauri/tests/device_copy.rs` has a test
 * of each of these with the same name. Change both.
 */
import { expect, it } from 'vitest';

import type { DeviceCopyEnd } from '../types';
import { FIXTURE_NOW } from './fixture';
import { createMockBackend } from './mockBackend';
import { MOCK_COPY_JOB, type MockCopyScenario } from './mockDeviceCopy';

async function card(scenario: MockCopyScenario) {
  const b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    storage: null,
    devices: scenario,
    library: 'two-roots',
  });
  let stopAt = -1;
  let ended: ((end: DeviceCopyEnd) => void) | null = null;
  await b.onDeviceCopy((v) => {
    if (v.state === 'running' && v.game === stopAt) void b.stopDeviceSync();
    if (v.state === 'ended') ended?.(v.end!);
  });
  const device = async () =>
    (await b.listDevices()).devices.find((d) => d.id === 'dev-1')!;
  const history = async () =>
    (await b.jobHistory()).find((h) => h.job === MOCK_COPY_JOB)!;
  const copy = async () => {
    const end = new Promise<DeviceCopyEnd>((done) => (ended = done));
    const plan = await b.planDeviceSync('dev-1', false);
    await b.applyDeviceSync('dev-1', plan.token, true, false);
    return end;
  };
  /** Says yes to its question, that there has to be. */
  const undo = async (stop = -1) => {
    stopAt = stop;
    const end = new Promise<DeviceCopyEnd>((done) => (ended = done));
    const asked = await b.undoDeviceSync({ job: MOCK_COPY_JOB });
    if (asked.kind !== 'ask') throw new Error(`not asked: ${asked.kind}`);
    const answer = await b.undoDeviceSync({
      job: MOCK_COPY_JOB,
      token: asked.token,
    });
    expect(answer).toEqual({ kind: 'started' });
    return { question: asked.question, end: await end };
  };
  return { b, device, history, copy, undo };
}

it('a card that proves itself is asked once', async () => {
  const { copy, undo } = await card('copy');
  await copy();
  const { question, end } = await undo();
  expect(question).toMatchObject({ undo: 12, sure: true });
  expect(end.done).toHaveLength(12);
});

it('a copy that stops at its covers says how many are left', async () => {
  const { device } = await card('copy-paused-covers');
  expect((await device()).job).toMatchObject({
    done: 12,
    of: 12,
    pictures_left: 3,
  });
});

it('an undo that stops is told as an undo', async () => {
  const { b, device, history, undo } = await card('copy-paused');
  expect((await device()).job).toMatchObject({
    undoing: false,
    done: 7,
    of: 12,
  });
  const { question, end } = await undo(3);
  expect(question).toMatchObject({ undo: 7, sure: false });
  expect(end).toMatchObject({ of: 7, paused: { kind: 'stopped' } });
  expect(end.done).toHaveLength(3);
  expect((await device()).job).toMatchObject({
    undoing: true,
    done: 3,
    of: 7,
  });
  expect(await history()).toMatchObject({
    complete: false,
    undone: false,
    device: { undoing: true, games: 3, of: 7 },
  });
  const rest = await undo();
  expect(rest.end).toMatchObject({ of: 4, paused: null });
  expect(rest.end.done).toHaveLength(4);
  expect((await device()).job).toBeNull();
  await expect(b.closeDeviceJob(MOCK_COPY_JOB)).rejects.toMatchObject({
    code: 'nothing-to-undo',
  });
});

it('an undo that keeps games does not wait', async () => {
  const { copy, device, history, undo } = await card('copy-undone-in-use');
  await copy();
  const { end } = await undo();
  expect(end.paused).toBeNull();
  expect((await device()).job).toBeNull();
  expect(await history()).toMatchObject({
    complete: true,
    undone: false,
    device: { undoing: false },
  });
});

it('an undo that finds nothing is over', async () => {
  const { b, copy, device, undo } = await card('copy-undone-gone');
  await copy();
  const { end } = await undo();
  expect(end).toMatchObject({ done: [], paused: null });
  expect(end.gone).toHaveLength(12);
  expect((await device()).job).toBeNull();
  const none = { code: 'nothing-to-undo' };
  await expect(b.closeDeviceJob(MOCK_COPY_JOB)).rejects.toMatchObject(none);
  await expect(b.undoDeviceSync({ job: MOCK_COPY_JOB })).rejects.toMatchObject(
    none,
  );
});
