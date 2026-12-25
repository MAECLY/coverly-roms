import { describe, expect, it } from 'vitest';

import type { BackendError } from '../errors';
import { createMockBackend } from './mockBackend';

const NOW = 1_766_052_000;

function backend() {
  return createMockBackend({
    delayMs: 0,
    now: NOW,
    storage: null,
    library: 'two-roots',
  });
}

async function rejection(p: Promise<unknown>): Promise<BackendError> {
  try {
    await p;
  } catch (e) {
    return e as BackendError;
  }
  throw new Error('expected a rejection');
}

describe('mock collections', () => {
  it('needs a library, open or not', async () => {
    const some = await backend().libraryCollections();
    expect(some.collections.length).toBeGreaterThan(0);
    const b = createMockBackend({
      delayMs: 0,
      now: NOW,
      storage: null,
      library: 'none',
    });
    expect((await rejection(b.libraryCollections())).code).toBe('no-library');
  });

  it('entries carry game ids and when they were added', async () => {
    const b = backend();
    const view = await b.openMyLibrary();
    expect(view.entries.every((e) => e.game_id?.startsWith('g-'))).toBe(true);
    expect(view.entries.every((e) => (e.added ?? 0) <= NOW)).toBe(true);
    const again = await b.openMyLibrary();
    expect(again.entries[0]!.game_id).toBe(view.entries[0]!.game_id);
  });

  it('creates, adds and undoes', async () => {
    const b = backend();
    const view = await b.openMyLibrary();
    const start = await b.libraryCollections();
    expect(start.collections.map((c) => c.kind).slice(0, 2)).toEqual([
      'system',
      'system',
    ]);
    const online = view.entries.filter((e) => e.location === 0);
    const made = await b.createCollection({
      name: 'Para el viaje',
      kind: 'manual',
      games: [online[0]!.game_id!],
    });
    const c = made.view.collections.find((x) => x.name === 'Para el viaje')!;
    expect(c.members).toEqual([online[0]!.game_id]);
    const added = await b.setCollectionMembers(c.id, [online[1]!.game_id!], []);
    expect(
      added.view.collections.find((x) => x.id === c.id)!.members,
    ).toHaveLength(2);
    const back = await b.undoCollectionChange(added.undo);
    expect(back.collections.find((x) => x.id === c.id)!.members).toHaveLength(
      1,
    );
    expect((await rejection(b.undoCollectionChange(added.undo))).code).toBe(
      'undo-expired',
    );
    expect(
      (
        await rejection(
          b.createCollection({ name: 'para EL viaje', kind: 'manual' }),
        )
      ).code,
    ).toBe('collection-exists');
  });

  it('refuses a game whose drive is away, like Rust', async () => {
    const b = backend();
    const view = await b.openMyLibrary();
    const away = view.entries.find(
      (e) => view.locations[e.location ?? 0]?.state !== 'online',
    )!;
    const err = await rejection(
      b.setCollectionMembers('c-favorites', [away.game_id!], []),
    );
    expect(err.code).toBe('location-offline');
    expect(err.detail).toBe('TinyExt');
  });

  it('import is a preview, then an apply, then expired', async () => {
    const b = backend();
    await b.openMyLibrary();
    const preview = await b.previewCollectionImport(
      '/Users/demo/Desktop/content_favorites.lpl',
      'retroarch-favorites',
    );
    const items = preview.collections[0]!.items;
    const exclude = items
      .filter((i) => !i.ticked && i.game_id)
      .map((i) => i.game_id!);
    const applied = await b.applyCollectionImport(preview.token, [
      { index: 0, exclude },
    ]);
    const fav = applied.view.collections.find((c) => c.id === 'c-favorites')!;
    for (const i of items.filter((x) => x.ticked && x.game_id))
      expect(fav.members).toContain(i.game_id);
    expect(
      (await rejection(b.applyCollectionImport(preview.token, []))).code,
    ).toBe('import-expired');
  });
});
