import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import { setBackend } from '@/ipc/backend';
import { MOCK_ADDONS } from '@/ipc/mock/addonViewsFixture';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, MOCK_LIBRARIES } from '@/ipc/mock/mockBackend';
import type { JobView, Media } from '@/ipc/types';
import { applyFilters } from '@/lib/filters';

import { useCollectionsStore } from './collectionsStore';
import { useFilterStore } from './filterStore';
import { useJobStore } from './jobStore';
import { resetLibraryStore, useLibraryStore } from './libraryStore';
import { useOnDevicesStore } from './onDevicesStore';
import { useVisibleEntries } from './useVisibleEntries';
import { DEFAULT_SORT } from '@/lib/sort';
import { useViewStore } from './viewStore';
import { useSettingsStore } from './settingsStore';

describe('useVisibleEntries', () => {
  beforeEach(async () => {
    setBackend(createMockBackend({ delayMs: 0, now: FIXTURE_NOW }));
    resetLibraryStore();
    await useLibraryStore.getState().open(MOCK_LIBRARIES[1].path);
  });
  afterEach(() => {
    act(() => {
      useViewStore.getState().setPrefs({ groupBy: 'none' });
      useJobStore.setState({ job: null });
    });
    setBackend(null);
  });

  it('applies scope, filters and sort together', () => {
    const { result } = renderHook(() => useVisibleEntries());
    expect(result.current.visible).toHaveLength(240);
    act(() => {
      useViewStore.getState().setScope({ kind: 'system', system: 3 });
      useFilterStore.getState().setArt('missing-cover');
    });
    const { view, keys } = useLibraryStore.getState();
    const scoped = view!.entries.filter((e) => e.system === 3);
    const expected = applyFilters(
      scoped,
      keys,
      useFilterStore.getState().filters,
    );
    expect(result.current.scoped).toHaveLength(scoped.length);
    expect(result.current.visible.map((e) => e.id)).toEqual(
      expected.map((e) => e.id),
    );
    expect(result.current.facets.systems.get(3)).toBe(expected.length);
  });

  it('ungrouped: one section and the sorted order', () => {
    const { result } = renderHook(() => useVisibleEntries());
    expect(result.current.sections).toEqual([
      { key: 'all', label: '', start: 0, count: 240 },
    ]);
  });

  it('grouped by system: visible follows the sections', () => {
    const { result } = renderHook(() => useVisibleEntries());
    act(() => useViewStore.getState().setPrefs({ groupBy: 'system' }));
    const { visible, sections } = result.current;
    const systems = useLibraryStore.getState().view!.systems;
    expect(sections.length).toBeGreaterThan(1);
    expect(sections.reduce((n, s) => n + s.count, 0)).toBe(visible.length);
    for (const s of sections) {
      const ids = new Set(
        visible.slice(s.start, s.start + s.count).map((e) => e.system),
      );
      expect(ids.size).toBe(1);
      const index = [...ids][0]!;
      expect(s.label).toBe(systems.find((x) => x.index === index)!.name);
    }
  });

  it('art groups count only the types that are on in Ajustes', async () => {
    await useSettingsStore.getState().load();
    const { result } = renderHook(() => useVisibleEntries());
    const view = useLibraryStore.getState().view!;
    act(() => {
      useViewStore.getState().setPrefs({ groupBy: 'art' });
      useLibraryStore.setState({
        view: {
          ...view,
          profile: {
            ...view.profile,
            media: ['cover', 'screenshot', 'title', 'background'],
          },
          entries: view.entries.map((e) => ({
            ...e,
            art: {
              cover: 'present',
              screenshot: 'present',
              title: 'present',
              background: 'missing',
            },
          })),
        },
      });
    });
    const keys = () => result.current.sections.map((s) => s.key);
    expect(keys()).toEqual(['art:complete']);
    const on = (media: Media[]) =>
      act(() =>
        useSettingsStore.setState((s) => ({
          settings: { ...s.settings!, art: { ...s.settings!.art, media } },
        })),
      );
    on(['cover', 'background']);
    expect(keys()).toEqual(['art:missingOther']);
    on(['cover']);
    expect(keys()).toEqual(['art:complete']);
  });

  it('keeps art groups frozen while a fill runs', () => {
    const { result } = renderHook(() => useVisibleEntries());
    act(() => useViewStore.getState().setPrefs({ groupBy: 'art' }));
    const before = result.current.sections.map((s) => [s.key, s.count]);
    expect(before.length).toBeGreaterThan(1);
    act(() => useJobStore.setState({ job: { state: 'applying' } as JobView }));
    const coverAll = () => {
      const view = useLibraryStore.getState().view!;
      useLibraryStore.setState({
        view: {
          ...view,
          entries: view.entries.map((e) => ({
            ...e,
            art: { cover: 'present', screenshot: 'present', title: 'present' },
          })),
        },
      });
    };
    act(coverAll);
    expect(result.current.sections.map((s) => [s.key, s.count])).toEqual(
      before,
    );
    act(() => useJobStore.setState({ job: null }));
    expect(result.current.sections.map((s) => [s.key, s.count])).toEqual([
      ['art:complete', 240],
    ]);
  });
});

describe('useVisibleEntries on games (D1, D4, D13)', () => {
  beforeEach(async () => {
    setBackend(
      createMockBackend({ delayMs: 0, now: FIXTURE_NOW, storage: null }),
    );
    resetLibraryStore();
    await useLibraryStore.getState().open(MOCK_ADDONS);
  });
  afterEach(() => {
    act(() => useViewStore.getState().setPrefs({ groupBy: 'none' }));
    setBackend(null);
  });

  const entryNamed = (name: string) =>
    useLibraryStore.getState().view!.entries.find((e) => e.name === name)!;

  it('shows games: revisions folded, orphans apart, counts', () => {
    const { result } = renderHook(() => useVisibleEntries());
    const { visible, visibleGames, games, orphans, counts } = result.current;
    const names = visible.map((e) => e.name);
    expect(names).toContain('Star Courier (USA) (Rev 1)');
    expect(names).not.toContain('Star Courier (USA)');
    expect(names).not.toContain('Tidewalker (v1.3.0)');
    expect(visibleGames.map((g) => g.id)).toEqual(visible.map((e) => e.id));
    expect(games).toHaveLength(visible.length);
    expect(orphans).toHaveLength(2);
    expect(counts).toMatchObject({ games: 9, demos: 2, orphans: 2 });
    expect(result.current.shownCounts).toEqual(counts);
  });

  it('a game matches the search by the name of its DLC', () => {
    const { result } = renderHook(() => useVisibleEntries());
    act(() => useFilterStore.getState().setQuery('lighthouse keeper'));
    expect(result.current.visible.map((e) => e.name)).toEqual([
      'Lantern Harbor (USA)',
    ]);
    expect(result.current.shownCounts.games).toBe(1);
    expect(result.current.shownCounts.updates).toBe(2);
  });

  it('sorting reorders games, never their updates and DLC', () => {
    const { result } = renderHook(() => useVisibleEntries());
    const before = result.current.visibleGames.map((g) =>
      g.children.map((c) => c.index),
    );
    act(() => useViewStore.getState().setSort({ key: 'name', dir: 'desc' }));
    const sorted = result.current.visible.map((e) => e.name);
    expect(sorted).toEqual(
      [...sorted].sort((a, b) =>
        b.localeCompare(a, undefined, { sensitivity: 'base', numeric: true }),
      ),
    );
    const after = result.current.visibleGames.map((g) =>
      g.children.map((c) => c.index),
    );
    expect([...after].sort()).toEqual([...before].sort());
  });

  it('sorting by Contenido counts revisions and demos, as the cell does', () => {
    const { result } = renderHook(() => useVisibleEntries());
    act(() => useViewStore.getState().setSort({ key: 'content', dir: 'desc' }));
    const order = result.current.visibleGames.map(
      (g) => g.children.length + g.revisions.length - 1 + g.demos.length,
    );
    expect(order).toEqual([...order].sort((a, b) => b - a));
    // Star Courier holds two revisions and nothing else: it is no empty game.
    const names = result.current.visible.map((e) => e.name);
    expect(names.indexOf('Star Courier (USA) (Rev 1)')).toBeLessThan(
      names.indexOf('Pebble League'),
    );
    act(() => useViewStore.getState().setSort(DEFAULT_SORT));
  });

  it('the orphans scope lists only them and falls back to all', () => {
    const { result } = renderHook(() => useVisibleEntries());
    act(() => useViewStore.getState().setScope({ kind: 'orphans' }));
    expect(result.current.visible.map((e) => e.orphan)).toEqual([
      'update',
      'dlc',
    ]);
    // Organizar placed them: the library comes back without orphans.
    act(() => {
      const view = useLibraryStore.getState().view!;
      useLibraryStore.setState({
        view: {
          ...view,
          entries: view.entries.filter((e) => e.orphan === undefined),
        },
      });
    });
    expect(useViewStore.getState().scope).toEqual({ kind: 'all' });
    expect(result.current.visible).toHaveLength(result.current.games.length);
  });

  it('content chips keep the games that have it, ANDed with the rest (D14)', () => {
    const { result } = renderHook(() => useVisibleEntries());
    const { games, contentCounts } = result.current;
    const withDlc = games.filter((g) => g.dlc.length > 0);
    expect(contentCounts.dlc).toBe(withDlc.length);
    expect(contentCounts.demos).toBe(2);
    act(() => useFilterStore.getState().toggleContent('dlc'));
    expect(result.current.visibleGames.map((g) => g.id).sort()).toEqual(
      withDlc.map((g) => g.id).sort(),
    );
    // Counts stay those of the scope, whatever is pressed.
    expect(result.current.contentCounts).toEqual(contentCounts);
    act(() => useFilterStore.getState().toggleContent('demos'));
    expect(result.current.visible).toHaveLength(0);
    act(() => useFilterStore.getState().clear());
    expect(useFilterStore.getState().filters.content.dlc).toBe(false);
    expect(result.current.visible).toHaveLength(games.length);
  });

  it('content chips never hide the orphans list, which has no chips (D13, D14)', () => {
    const { result } = renderHook(() => useVisibleEntries());
    act(() => {
      useFilterStore.getState().toggleContent('dlc');
      useViewStore.getState().setScope({ kind: 'orphans' });
    });
    expect(result.current.visible.map((e) => e.orphan)).toEqual([
      'update',
      'dlc',
    ]);
    // Back on the games, the chip still holds.
    act(() => useViewStore.getState().setScope({ kind: 'all' }));
    expect(result.current.visibleGames.every((g) => g.dlc.length > 0)).toBe(
      true,
    );
    act(() => useFilterStore.getState().reset());
  });

  it('«Le falta la última actualización» finds the game with a newer orphan', () => {
    const { result } = renderHook(() => useVisibleEntries());
    act(() => useFilterStore.getState().toggleContent('missing'));
    expect(result.current.visible.map((e) => e.name)).toEqual([
      entryNamed('Tidewalker').name,
    ]);
    act(() => useFilterStore.getState().reset());
  });

  it('follows the revision default the user chose', async () => {
    const { result } = renderHook(() => useVisibleEntries());
    const untagged = entryNamed('Star Courier (USA)');
    await act(() => useLibraryStore.getState().setDefaultRevision(untagged.id));
    const names = result.current.visible.map((e) => e.name);
    expect(names).toContain('Star Courier (USA)');
    expect(names).not.toContain('Star Courier (USA) (Rev 1)');
  });
});

describe('useVisibleEntries with collections (tanda 3.3)', () => {
  const NOW = Math.floor(Date.now() / 1000);
  beforeEach(async () => {
    setBackend(
      createMockBackend({ delayMs: 0, now: FIXTURE_NOW, storage: null }),
    );
    resetLibraryStore();
    await useLibraryStore.getState().open(MOCK_LIBRARIES[1].path);
    const view = useLibraryStore.getState().view!;
    useLibraryStore.setState({
      view: {
        ...view,
        entries: view.entries.map((e, i) => ({
          ...e,
          game_id: `g-${e.id}`,
          added: i < 5 ? NOW - 10 * 86_400 : NOW - 40 * 86_400,
        })),
      },
    });
  });
  afterEach(() => {
    act(() => {
      useCollectionsStore.getState().reset();
      useViewStore.getState().setScope({ kind: 'all' });
      useFilterStore.getState().reset();
    });
    setBackend(null);
  });

  function withHidden(ids: string[]) {
    useCollectionsStore.setState({
      collections: [
        {
          id: 'c-hidden',
          kind: 'system',
          system_key: 'hidden',
          name: '',
          sort: { field: 'name', dir: 'asc' },
          pinned: false,
          position: 1,
          members: ids,
        },
      ],
    });
  }

  it('hidden_games_leave_search_counts_and_facets', () => {
    const view = useLibraryStore.getState().view!;
    const target = view.entries[0]!;
    const { result } = renderHook(() => useVisibleEntries());
    const before = result.current;
    const sysBefore = before.facets.systems.get(target.system) ?? 0;
    act(() => {
      withHidden([target.game_id!]);
      useFilterStore.getState().setQuery(target.name);
    });
    expect(result.current.visible.some((e) => e.id === target.id)).toBe(false);
    act(() => useFilterStore.getState().reset());
    expect(result.current.games).toHaveLength(before.games.length - 1);
    expect(result.current.counts.games).toBe(before.counts.games - 1);
    expect(result.current.facets.systems.get(target.system) ?? 0).toBe(
      sysBefore - 1,
    );
    // Ocultos lists them; «Mostrar ocultos» brings them back.
    act(() =>
      useViewStore.getState().setScope({ kind: 'collection', id: 'c-hidden' }),
    );
    expect(result.current.visible.map((e) => e.id)).toEqual([target.id]);
    act(() => {
      useViewStore.getState().setScope({ kind: 'all' });
      useCollectionsStore.getState().setShowHidden(true);
    });
    expect(result.current.games).toHaveLength(before.games.length);
    expect(result.current.membership.hiddenEntries.has(target.id)).toBe(true);
  });

  it('group_by_collection_counts_a_shared_game_once', () => {
    const view = useLibraryStore.getState().view!;
    const shared = view.entries[0]!;
    const { result } = renderHook(() => useVisibleEntries());
    const total = result.current.counts.games;
    const manual = (id: string, position: number) => ({
      id,
      kind: 'manual' as const,
      name: id,
      sort: { field: 'name' as const, dir: 'asc' as const },
      pinned: false,
      position,
      members: [shared.game_id!],
    });
    act(() => {
      const v = useLibraryStore.getState().view!;
      useLibraryStore.setState({
        view: {
          ...v,
          library: { id: 'lib', name: 'Mi biblioteca' },
        },
      });
      useCollectionsStore.setState({
        collections: [manual('A', 2), manual('B', 3)],
      });
      useViewStore
        .getState()
        .setPrefs({ view: 'covers', groupBy: 'collection' });
    });
    // Laid out once per collection…
    expect(
      result.current.visible.filter((e) => e.id === shared.id),
    ).toHaveLength(2);
    // …but counted once: nothing is filtered.
    expect(result.current.visibleGames).toHaveLength(
      result.current.games.length,
    );
    expect(result.current.shownCounts.games).toBe(total);
    act(() => useViewStore.getState().setPrefs({ groupBy: 'none' }));
  });

  it('recent_scope_is_thirty_days', () => {
    const { result } = renderHook(() => useVisibleEntries());
    act(() => useViewStore.getState().setScope({ kind: 'recent' }));
    expect(result.current.visible).toHaveLength(5);
  });
});

describe('the devices of a game', () => {
  beforeEach(async () => {
    setBackend(createMockBackend({ delayMs: 0, now: FIXTURE_NOW }));
    resetLibraryStore();
    await useLibraryStore.getState().open(MOCK_ADDONS);
    const view = useLibraryStore.getState().view!;
    useLibraryStore.setState({
      view: {
        ...view,
        entries: view.entries.map((e) => ({ ...e, game_id: `g-${e.id}` })),
      },
    });
  });
  afterEach(() => {
    act(() => {
      useOnDevicesStore.getState().reset();
      useCollectionsStore.getState().reset();
      useFilterStore.getState().reset();
    });
    setBackend(null);
  });

  it('a revision that is not the shown one is the game all the same', () => {
    const { result } = renderHook(() => useVisibleEntries());
    const all = result.current.visibleGames;
    const game = all.find((g) => g.revisions.length > 1)!;
    const old = game.revisions.find((r) => r.id !== game.entry.id)!;
    act(() => {
      useOnDevicesStore.setState({
        devices: [
          {
            id: 'd',
            nickname: 'Uno',
            icon: '',
            read: true,
            on: new Set([old.game_id!]),
            maybe: new Set<string>(),
            skipped_links: [],
            unknown_folders: [],
          },
        ],
      });
      useFilterStore.getState().toggleDevice('d');
    });
    // In folder mode there are no devices to ask.
    expect(result.current.visible).toHaveLength(all.length);
    expect(result.current.deviceCounts).toBeNull();
    act(() => useCollectionsStore.setState({ library: 'lib' }));
    expect(result.current.visibleGames.map((g) => g.entry.id)).toEqual([
      game.entry.id,
    ]);
    act(() => useFilterStore.getState().setOnNone(true));
    expect(result.current.visible).toHaveLength(all.length - 1);
    // Each number is of the other filters, and not of this one.
    expect(result.current.deviceCounts).toEqual({
      on: new Map([['d', 1]]),
      none: all.length - 1,
      maybe: 0,
    });
  });

  it('the orphans are not asked by device: no device is compared by them', () => {
    const { result } = renderHook(() => useVisibleEntries());
    act(() => {
      useOnDevicesStore.setState({
        devices: [
          {
            id: 'd',
            nickname: 'Uno',
            icon: '',
            read: true,
            on: new Set<string>(),
            maybe: new Set<string>(),
            skipped_links: [],
            unknown_folders: [],
          },
        ],
      });
      useCollectionsStore.setState({ library: 'lib' });
      useFilterStore.getState().toggleDevice('d');
      useViewStore.getState().setScope({ kind: 'orphans' });
    });
    expect(result.current.visible).toHaveLength(2);
    expect(result.current.deviceCounts).toBeNull();
    act(() => useViewStore.getState().setScope({ kind: 'all' }));
    expect(result.current.visible).toHaveLength(0);
    expect(result.current.deviceCounts).not.toBeNull();
  });
});
