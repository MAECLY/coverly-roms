import { afterEach, describe, expect, it } from 'vitest';

import { setBackend } from '@/ipc/backend';
import type { CollectionView } from '@/ipc/collectionTypes';
import { createMockBackend } from '@/ipc/mock/mockBackend';
import type { EntryView, LibraryView } from '@/ipc/types';
import { buildGames } from '@/lib/games';
import { twoLocationView } from '@/test/twoLocations';

import {
  buildMembership,
  isFavoriteGame,
  useCollectionsStore,
} from './collectionsStore';

const SORT = { field: 'name', dir: 'asc' } as const;

function coll(over: Partial<CollectionView> & { id: string }): CollectionView {
  return {
    kind: 'manual',
    name: over.id,
    sort: SORT,
    pinned: false,
    position: 2,
    ...over,
  };
}

/** Two revisions of one game (a version group) plus the rest. */
function viewWithRevisions(): LibraryView {
  const base = twoLocationView({ tiny: 'online' });
  const entries: EntryView[] = base.entries.map((e) => ({
    ...e,
    game_id: `g-${e.id}`,
  }));
  entries[0] = { ...entries[0]!, version_group: 'vg', revision: 'Rev 1' };
  const { revision: _drop, ...second } = entries[1]!;
  void _drop;
  entries[1] = { ...second, version_group: 'vg', system: entries[0]!.system };
  return { ...base, entries };
}

describe('collection membership', () => {
  it('folded_game_is_member_when_any_revision_is', () => {
    const view = viewWithRevisions();
    const { games } = buildGames(view.entries, {});
    const folded = games.find((g) => g.revisions.length === 2)!;
    const other = folded.revisions.find((e) => e.id !== folded.entry.id)!;
    const m = buildMembership(
      [
        coll({
          id: 'c-favorites',
          kind: 'system',
          system_key: 'favorites',
          name: '',
          members: [other.game_id!],
        }),
        coll({ id: 'c-1', members: [other.game_id!] }),
      ],
      view,
      games,
      {},
    );
    expect(m.members.get('c-1')!.has(folded.entry.id)).toBe(true);
    expect(m.games.get('c-1')).toEqual([folded]);
    expect(isFavoriteGame(m, folded)).toBe(true);
  });

  it('smart collections evaluate over the view and facts', () => {
    const view = viewWithRevisions();
    const { games } = buildGames(view.entries, {});
    const target = games[5]!;
    const m = buildMembership(
      [
        coll({
          id: 'c-smart',
          kind: 'smart',
          rule: { v: 1, all: [{ field: 'year', from: 1994, to: 1994 }] },
        }),
      ],
      view,
      games,
      { [target.entry.game_id!]: { year: 1994 } },
    );
    expect(m.games.get('c-smart')).toEqual([target]);
  });

  it('manual order is kept and unknown ids are skipped', () => {
    const view = viewWithRevisions();
    const { games } = buildGames(view.entries, {});
    const a = games[10]!;
    const b = games[3]!;
    const m = buildMembership(
      [
        coll({
          id: 'c-1',
          members: [a.entry.game_id!, 'g-gone', b.entry.game_id!],
        }),
      ],
      view,
      games,
      {},
    );
    expect(m.games.get('c-1')).toEqual([a, b]);
  });
});

describe('collections store', () => {
  afterEach(() => {
    useCollectionsStore.getState().reset();
    setBackend(null);
  });

  it('loads the library collections and takes changes', async () => {
    const backend = createMockBackend({
      delayMs: 0,
      storage: null,
      library: 'two-roots',
    });
    setBackend(backend);
    await backend.openMyLibrary();
    await useCollectionsStore.getState().load('lib');
    const s = useCollectionsStore.getState();
    expect(s.library).toBe('lib');
    expect(s.collections.some((c) => c.system_key === 'favorites')).toBe(true);
    expect(Object.keys(s.facts).length).toBeGreaterThan(0);
    const change = await backend.createCollection({
      name: 'Nueva',
      kind: 'manual',
    });
    const undo = useCollectionsStore.getState().applyChange(change);
    expect(undo).toBe(change.undo);
    expect(
      useCollectionsStore
        .getState()
        .collections.some((c) => c.name === 'Nueva'),
    ).toBe(true);
  });
});
