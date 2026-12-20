import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import { setBackend } from '@/ipc/backend';
import { createMockBackend, MOCK_LIBRARY_HOME } from '@/ipc/mock/mockBackend';

import { useCollectionsStore } from './collectionsStore';
import { resetLibraryStore, useLibraryStore } from './libraryStore';
import { resetMyLibraryStore, useMyLibraryStore } from './myLibraryStore';
import { useTagsStore } from './tagsStore';

async function openLibrary() {
  await useMyLibraryStore.getState().load();
  const root = useMyLibraryStore
    .getState()
    .home!.roots.find((r) => r.path === MOCK_LIBRARY_HOME)!;
  await useMyLibraryStore.getState().openRoot(root.id);
  const view = useLibraryStore.getState().view!;
  await useCollectionsStore.getState().load(view.library!.id);
  return view;
}

describe('useTagsStore (tanda C §7.2)', () => {
  beforeEach(() => {
    setBackend(createMockBackend({ delayMs: 0 }));
    resetLibraryStore();
    resetMyLibraryStore();
  });
  afterEach(() => {
    useTagsStore.getState().reset();
    useCollectionsStore.getState().reset();
    setBackend(null);
  });

  it('loads_the_seeded_tags_by_name', async () => {
    await openLibrary();
    await useTagsStore.getState().load();
    const { tags, byId } = useTagsStore.getState();
    expect(tags.length).toBeGreaterThan(0);
    expect(byId.get(tags[0]!.id)).toEqual(tags[0]);
  });

  it('tag_games_refreshes_facts_and_undo_restores', async () => {
    const view = await openLibrary();
    await useTagsStore.getState().load();
    const game = view.entries.find((e) => e.game_id)!.game_id!;
    const change = await useTagsStore
      .getState()
      .tagGames([game], ['Para el finde'], []);
    expect(change.undo).toBeGreaterThan(0);
    const made = useTagsStore
      .getState()
      .tags.find((t) => t.name === 'Para el finde')!;
    expect(useCollectionsStore.getState().facts[game]?.tags).toContain(made.id);
    await useTagsStore.getState().undo(change.undo);
    expect(
      useTagsStore.getState().tags.some((t) => t.name === 'Para el finde'),
    ).toBe(false);
    expect(
      useCollectionsStore.getState().facts[game]?.tags ?? [],
    ).not.toContain(made.id);
  });

  it('rename_and_remove', async () => {
    await openLibrary();
    await useTagsStore.getState().load();
    const first = useTagsStore.getState().tags[0]!;
    await useTagsStore.getState().rename(first.id, 'Zeta');
    expect(useTagsStore.getState().byId.get(first.id)!.name).toBe('Zeta');
    const removed = await useTagsStore.getState().remove(first.id);
    expect(useTagsStore.getState().byId.has(first.id)).toBe(false);
    await useTagsStore.getState().undo(removed.undo);
    expect(useTagsStore.getState().byId.get(first.id)!.name).toBe('Zeta');
  });
});
