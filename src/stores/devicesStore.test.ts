import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { setBackend } from '@/ipc/backend';
import { createMockBackend, type MockBackend } from '@/ipc/mock/mockBackend';
import type { DeviceReadEvent } from '@/ipc/types';

import { resetDevicesStore, useDevicesStore } from './devicesStore';

let backend: MockBackend;
const store = () => useDevicesStore.getState();

describe('devicesStore', () => {
  beforeEach(() => {
    backend = createMockBackend({ delayMs: 0, storage: null, devices: 'two' });
    setBackend(backend);
    resetDevicesStore();
  });
  afterEach(() => {
    vi.useRealTimers();
    resetDevicesStore();
    setBackend(null);
  });

  it('drops an answer that arrives after another device was opened', async () => {
    const real = backend.deviceComparison;
    let resolveA = () => {};
    backend.deviceComparison = async (id, q) => {
      if (id === 'dev-1') await new Promise<void>((r) => (resolveA = r));
      return real(id, q);
    };
    const slow = store().open('dev-1');
    await Promise.resolve();
    await store().open('dev-2');
    resolveA();
    await slow;
    expect(store().rows?.id).toBe('dev-2');
  });

  it('setQuery goes back to the first page', async () => {
    await store().open('dev-1');
    await store().more();
    expect(store().rows!.rows.length).toBe(320);
    await store().setQuery({ status: 'only-library' });
    expect(store().rows!.rows.length).toBe(store().rows!.total);
    expect(store().rows!.rows.every((r) => r.status === 'only-library')).toBe(
      true,
    );
  });

  it('more() adds without repeating', async () => {
    await store().open('dev-1');
    const first = store().rows!.rows[199]!;
    const real = backend.deviceComparison;
    // A game appeared before the page: its last row comes again.
    backend.deviceComparison = (id, q) =>
      real(id, { ...q, offset: Math.max(0, q.offset - 1) });
    await Promise.all([store().more(), store().more()]);
    const keys = store().rows!.rows.map((r) => r.library?.id ?? r.device?.id);
    expect(new Set(keys).size).toBe(keys.length);
    expect(store().rows!.rows[199]).toEqual(first);
    expect(store().rows!.rows.length).toBe(320);
  });

  it('a read event refreshes the rows once per second at most', async () => {
    let tell = (_: DeviceReadEvent) => {};
    backend.onDeviceRead = (cb) => {
      tell = cb;
      return Promise.resolve(() => {});
    };
    const off = await store().connect();
    await store().open('dev-1');
    const asked = vi.spyOn(backend, 'deviceComparison');
    vi.useFakeTimers({ now: Date.now() + 10 });
    const event = (patch: Partial<DeviceReadEvent>): DeviceReadEvent => ({
      id: 'dev-1',
      step: 'contents',
      system: null,
      done: 1,
      total: 10,
      finished: false,
      error: null,
      ...patch,
    });
    for (let i = 0; i < 20; i += 1) {
      tell(event({ done: i }));
      await vi.advanceTimersByTimeAsync(100);
    }
    expect(asked.mock.calls.length).toBeGreaterThanOrEqual(1);
    expect(asked.mock.calls.length).toBeLessThanOrEqual(3);
    expect(store().reading['dev-1']?.done).toBe(19);
    tell(
      event({
        finished: true,
        error: { code: 'device-changed', detail: null },
      }),
    );
    expect(store().reading['dev-1']).toBeUndefined();
    expect(store().failed['dev-1']?.code).toBe('device-changed');
    off();
  });

  it('a refused change says why and keeps the list', async () => {
    await store().load();
    const error = await store().update('dev-1', {
      places: [{ role: 'roms', emulator: '', rel_path: '../x' }],
    });
    expect(error).toMatchObject({ code: 'device-bad-folder', detail: '../x' });
    expect(store().view!.devices).toHaveLength(2);
  });
});
