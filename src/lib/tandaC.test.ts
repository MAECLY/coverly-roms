// Tanda C (§7.3): tags, variants and player state in filters, the
// rule built from a filter, group by status and by tag, the «Seguir
// jugando» scope and sort by last played.
import { describe, expect, it } from 'vitest';

import type { GameFactsView } from '@/ipc/collectionTypes';
import type { PlayFactsView } from '@/ipc/playerTypes';
import type { EntryView, LibraryView } from '@/ipc/types';

import { filtersToRule } from './collectionRule';
import {
  activeFilterCount,
  applyFilters,
  computeFacets,
  EMPTY_FILTERS,
  type Filters,
} from './filters';
import { groupEntries, type GroupContext } from './grouping';
import { continuePlaying, inScope } from './scope';
import { sortEntries } from './sort';

const entry = (id: number, name: string): EntryView =>
  ({
    id,
    name,
    system: 0,
    size: 1,
    mtime: 1,
    ext: '.sfc',
    regions: [],
    art: {},
    game_id: `g${id}`,
  }) as unknown as EntryView;

const ENTRIES = [
  entry(0, 'Chrono'),
  entry(1, 'Super Mario World'),
  entry(2, 'Final Fantasy VI'),
  entry(3, 'Metroid'),
];
const KEYS = ENTRIES.map((e) => e.name.toLowerCase());
const NOW = 1_797_000_000;
const DAY = 86_400;

const FACTS: Record<string, GameFactsView> = {
  g0: {
    tags: ['t1'],
    play: { status: 'completed', rating: 5, last_played: NOW - 2 * DAY },
  },
  g1: {
    tags: ['t1', 't2'],
    variants: ['hack'],
    play: { status: 'played', rating: 3, last_played: NOW - 40 * DAY },
  },
  g2: {
    variants: ['translation'],
    play: { status: 'played', last_played: NOW - 1 * DAY },
  },
};
const factsOf = (e: EntryView) => (e.game_id ? FACTS[e.game_id] : undefined);
const playOf = (e: EntryView): PlayFactsView | undefined => factsOf(e)?.play;
const f = (over: Partial<Filters>): Filters => ({ ...EMPTY_FILTERS, ...over });
const names = (xs: readonly EntryView[]) => xs.map((e) => e.name);

describe('filters by tag, variant and status', () => {
  it('tag_filter_keeps_games_with_any_tag', () => {
    expect(
      names(applyFilters(ENTRIES, KEYS, f({ tags: ['t2'] }), factsOf)),
    ).toEqual(['Super Mario World']);
    expect(
      names(applyFilters(ENTRIES, KEYS, f({ tags: ['t1'] }), factsOf)),
    ).toEqual(['Chrono', 'Super Mario World']);
  });
  it('variant_filter_and_hide_variants', () => {
    expect(
      names(applyFilters(ENTRIES, KEYS, f({ variants: ['hack'] }), factsOf)),
    ).toEqual(['Super Mario World']);
    expect(
      names(applyFilters(ENTRIES, KEYS, f({ hideVariants: true }), factsOf)),
    ).toEqual(['Chrono', 'Metroid']);
  });
  it('status_filter_counts_unknown_as_not_played', () => {
    expect(
      names(
        applyFilters(ENTRIES, KEYS, f({ statuses: ['not-played'] }), factsOf),
      ),
    ).toEqual(['Metroid']);
  });
  it('without_facts_the_new_filters_do_nothing', () => {
    expect(
      applyFilters(ENTRIES, KEYS, f({ tags: ['t2'], statuses: ['completed'] })),
    ).toHaveLength(4);
  });
  it('facets_count_tags_variants_statuses', () => {
    const facets = computeFacets(ENTRIES, KEYS, EMPTY_FILTERS, factsOf);
    expect(facets.tags.get('t1')).toBe(2);
    expect(facets.tags.get('t2')).toBe(1);
    expect(facets.variants.get('translation')).toBe(1);
    expect(facets.statuses.get('played')).toBe(2);
    expect(facets.statuses.get('not-played')).toBe(1);
  });
  it('active_count_includes_new_filters', () => {
    expect(
      activeFilterCount(
        f({ tags: ['t1'], hideVariants: true, statuses: ['played'] }),
      ),
    ).toBe(3);
  });
  it('filter_to_rule_maps_new_filters', () => {
    const { rule } = filtersToRule(
      f({ tags: ['t1'], hideVariants: true, statuses: ['played'] }),
      { systems: [], locations: [] } as unknown as LibraryView,
    );
    expect(rule.all).toEqual(
      expect.arrayContaining([
        { field: 'tag', in: ['t1'] },
        expect.objectContaining({ field: 'variant', not: true }),
        { field: 'status', in: ['played'] },
      ]),
    );
  });
});

describe('group by status and tag', () => {
  const ctx = {
    statusOf: (e: EntryView) => playOf(e)?.status,
    tags: [
      { id: 't1', label: 'difícil' },
      { id: 't2', label: 'con Ana' },
    ],
    tagsOf: (e: EntryView) => factsOf(e)?.tags,
  } as unknown as GroupContext;
  it('status_sections_in_order', () => {
    const { ordered, sections } = groupEntries(ENTRIES, 'status', ctx);
    expect(sections.map((s) => s.key)).toEqual([
      'status:not-played',
      'status:played',
      'status:completed',
    ]);
    expect(names(ordered)).toEqual([
      'Metroid',
      'Super Mario World',
      'Final Fantasy VI',
      'Chrono',
    ]);
  });
  it('tag_sections_put_a_game_under_each_tag_then_none', () => {
    const { ordered, sections } = groupEntries(ENTRIES, 'tag', ctx);
    expect(sections.map((s) => [s.key, s.count])).toEqual([
      ['tag:t1', 2],
      ['tag:t2', 1],
      ['tag:none', 2],
    ]);
    expect(ordered).toHaveLength(5);
  });
});

describe('«Seguir jugando» and last played', () => {
  it('continue_scope_is_played_not_completed', () => {
    expect(continuePlaying(undefined)).toBe(false);
    const kept = ENTRIES.filter((e) =>
      inScope(e, { kind: 'continue' }, NOW, undefined, undefined, playOf),
    );
    expect(names(kept)).toEqual(['Super Mario World', 'Final Fantasy VI']);
  });
  it('last_played_sort_keeps_never_played_last', () => {
    const sortNames = ['SNES'];
    for (const dir of ['asc', 'desc'] as const) {
      const sorted = sortEntries(
        ENTRIES,
        { key: 'lastPlayed', dir },
        sortNames,
        undefined,
        { playOf },
      );
      expect(sorted.at(-1)!.name).toBe('Metroid');
    }
    expect(
      names(
        sortEntries(
          ENTRIES,
          { key: 'lastPlayed', dir: 'desc' },
          sortNames,
          undefined,
          { playOf },
        ),
      ),
    ).toEqual(['Final Fantasy VI', 'Chrono', 'Super Mario World', 'Metroid']);
  });
  it('status_sort_ranks_not_played_first', () => {
    expect(
      names(
        sortEntries(
          ENTRIES,
          { key: 'status', dir: 'asc' },
          ['SNES'],
          undefined,
          {
            playOf,
          },
        ),
      )[0],
    ).toBe('Metroid');
  });
});
