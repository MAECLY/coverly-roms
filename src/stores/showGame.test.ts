import { beforeEach, expect, it } from 'vitest';

import { setBackend } from '@/ipc/backend';
import { createMockBackend } from '@/ipc/mock/mockBackend';

import { resetLibraryStore, useLibraryStore } from './libraryStore';
import { resetNavStore, useNavStore } from './navStore';
import { useSelectionStore } from './selectionStore';
import { showGame } from './showGame';
import { useFilterStore } from './filterStore';

beforeEach(() => {
  resetLibraryStore();
  resetNavStore();
  setBackend(
    createMockBackend({ delayMs: 0, storage: null, library: 'two-locations' }),
  );
});

it('opens the library on that game, over any filter', async () => {
  useNavStore.getState().openStorage();
  await useLibraryStore.getState().openRoot('', '');
  const { entries, locations } = useLibraryStore.getState().view!;
  const entry = entries.at(-1)!;
  useFilterStore.getState().toggleIntegrity('bad');
  await showGame({
    id: 'unknown',
    root_id: locations[entry.location ?? 0]!.id!,
    rel_path: entry.rel_path,
  });
  expect(useNavStore.getState().screen).toBe('main');
  expect(useSelectionStore.getState().selectedId).toBe(entry.id);
  expect(useFilterStore.getState().filters.integrity ?? []).toEqual([]);
});

it('opens a library that was not open', async () => {
  useNavStore.getState().openStorage();
  await showGame({ id: 'gone', root_id: 'x', rel_path: 'y' });
  expect(useLibraryStore.getState().status).toBe('ready');
  expect(useSelectionStore.getState().selectedId).toBeNull();
});
