import { act, renderHook, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, type MockBackend } from '@/ipc/mock/mockBackend';
import type { OnDevicesView } from '@/ipc/types';

import { resetDevicesStore, useDevicesStore } from './devicesStore';
import { useFilterStore } from './filterStore';
import { useOnDevicesStore, useOnDevicesSync } from './onDevicesStore';

let b: MockBackend;
const on = (id: string, games: string[], read = true) => ({
  id,
  nickname: id,
  icon: '',
  read,
  on: games,
  maybe: [],
  skipped_links: [],
  unknown_folders: [],
});
const store = useOnDevicesStore.getState;
const filters = () => useFilterStore.getState().filters;

beforeEach(() => {
  b = createMockBackend({ delayMs: 0, now: FIXTURE_NOW, devices: 'two' });
  setBackend(b);
});
afterEach(() => {
  act(() => {
    store().reset();
    useFilterStore.getState().reset();
    resetDevicesStore();
  });
  vi.restoreAllMocks();
  setBackend(null);
});

describe('which games each device has', () => {
  it('a late answer does not replace a newer one', async () => {
    const answers: ((v: OnDevicesView) => void)[] = [];
    vi.spyOn(b, 'gamesOnDevices').mockImplementation(
      () => new Promise((r) => answers.push(r)),
    );
    const first = store().load();
    const second = store().load();
    await waitFor(() => expect(answers).toHaveLength(2));
    answers[1]!({ devices: [on('b', ['g2'])] });
    await second;
    answers[0]!({ devices: [on('a', ['g1'])] });
    await first;
    expect(store().devices.map((d) => d.id)).toEqual(['b']);
  });

  it('a device that is forgotten leaves the filter', async () => {
    const say = vi.spyOn(b, 'gamesOnDevices');
    say.mockResolvedValue({ devices: [on('a', []), on('b', [])] });
    await store().load();
    useFilterStore.getState().toggleDevice('a');
    useFilterStore.getState().toggleDevice('b');
    say.mockResolvedValue({ devices: [on('b', [])] });
    await store().load();
    expect(filters().devices).toEqual(['b']);
    useFilterStore.getState().setOnNone(true);
    say.mockResolvedValue({ devices: [on('b', [], false)] });
    await store().load();
    expect(filters()).toMatchObject({ devices: [], onNone: false });
  });

  it('a device and none of them are never on at once', () => {
    const { toggleDevice, setOnNone, clear } = useFilterStore.getState();
    toggleDevice('a');
    setOnNone(true);
    expect(filters()).toMatchObject({ devices: [], onNone: true });
    toggleDevice('a');
    expect(filters()).toMatchObject({ devices: ['a'], onNone: false });
    clear();
    expect(filters()).toMatchObject({ devices: [], onNone: false });
  });

  it('it is asked again when a read ends, and not in folder mode', async () => {
    const ask = vi.spyOn(b, 'gamesOnDevices');
    const { rerender } = renderHook(
      ({ id }: { id: string | null }) => useOnDevicesSync(id),
      { initialProps: { id: null as string | null } },
    );
    expect(ask).not.toHaveBeenCalled();
    rerender({ id: 'lib' });
    await waitFor(() => expect(store().devices).toHaveLength(2));
    const before = ask.mock.calls.length;
    await act(() => useDevicesStore.getState().load());
    await waitFor(() => expect(ask.mock.calls.length).toBe(before + 1));
    rerender({ id: null });
    expect(store().devices).toEqual([]);
  });

  it('it is asked again when the window comes back', async () => {
    const ask = vi.spyOn(b, 'gamesOnDevices');
    const { rerender, unmount } = renderHook(
      ({ id }: { id: string | null }) => useOnDevicesSync(id),
      { initialProps: { id: 'lib' as string | null } },
    );
    await waitFor(() => expect(store().devices).toHaveLength(2));
    const before = ask.mock.calls.length;
    await act(async () => void window.dispatchEvent(new Event('focus')));
    await waitFor(() => expect(ask.mock.calls.length).toBe(before + 1));
    rerender({ id: null });
    await act(async () => void window.dispatchEvent(new Event('focus')));
    unmount();
    expect(ask.mock.calls.length).toBe(before + 1);
  });
});
