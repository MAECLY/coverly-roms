// Tanda D (§7.2): achievements and integrity in the filters, their facet
// counts and the rule built from a filter.
import { describe, expect, it } from 'vitest';

import type { GameFactsView } from '@/ipc/collectionTypes';
import type { EntryView, LibraryView } from '@/ipc/types';

import { filtersToRule } from './collectionRule';
import { achievementsCell, integrityCell } from './libraryDCells';
import {
  achievementValuesOf,
  activeFilterCount,
  applyFilters,
  computeFacets,
  EMPTY_FILTERS,
  integrityValuesOf,
  type Filters,
} from './filters';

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
  entry(4, 'Zelda'),
];
const KEYS = ENTRIES.map((e) => e.name.toLowerCase());

const FACTS: Record<string, GameFactsView> = {
  g0: {
    ra: { state: 'has-achievements', pending: true, complete: false },
    integrity: { status: 'good', stale: false, missing: 0, changed: 0 },
  },
  g1: {
    ra: { state: 'has-achievements', pending: false, complete: true },
    integrity: { status: 'bad', stale: false, missing: 1, changed: 0 },
  },
  g2: {
    ra: { state: 'unsupported-version', pending: false, complete: false },
    integrity: { status: 'good', stale: true, missing: 0, changed: 1 },
  },
  g3: { ra: { state: 'no-achievements', pending: false, complete: false } },
};
const factsOf = (e: EntryView) => (e.game_id ? FACTS[e.game_id] : undefined);
const f = (over: Partial<Filters>): Filters => ({ ...EMPTY_FILTERS, ...over });
const names = (xs: readonly EntryView[]) => xs.map((e) => e.name);

describe('filters by achievements and integrity', () => {
  it('filters_achievements_pending', () => {
    expect(
      names(
        applyFilters(ENTRIES, KEYS, f({ achievements: ['pending'] }), factsOf),
      ),
    ).toEqual(['Chrono']);
    expect(
      names(applyFilters(ENTRIES, KEYS, f({ achievements: ['has'] }), factsOf)),
    ).toEqual(['Chrono', 'Super Mario World']);
    expect(
      names(
        applyFilters(
          ENTRIES,
          KEYS,
          f({ achievements: ['unchecked', 'none'] }),
          factsOf,
        ),
      ),
    ).toEqual(['Metroid', 'Zelda']);
  });
  it('filters_integrity_missing_changed', () => {
    expect(
      names(
        applyFilters(ENTRIES, KEYS, f({ integrity: ['missing'] }), factsOf),
      ),
    ).toEqual(['Super Mario World']);
    expect(
      names(
        applyFilters(ENTRIES, KEYS, f({ integrity: ['changed'] }), factsOf),
      ),
    ).toEqual(['Final Fantasy VI']);
    // A stale check no longer speaks: «sin comprobar».
    expect(
      names(
        applyFilters(ENTRIES, KEYS, f({ integrity: ['unchecked'] }), factsOf),
      ),
    ).toEqual(['Final Fantasy VI', 'Metroid', 'Zelda']);
  });
  it('without_facts_the_new_filters_do_nothing', () => {
    expect(
      applyFilters(
        ENTRIES,
        KEYS,
        f({ achievements: ['has'], integrity: ['bad'] }),
      ),
    ).toHaveLength(5);
  });
  it('facets_count_values', () => {
    const facets = computeFacets(ENTRIES, KEYS, EMPTY_FILTERS, factsOf);
    expect(facets.achievements.get('has')).toBe(2);
    expect(facets.achievements.get('unchecked')).toBe(1);
    expect(facets.integrity.get('good')).toBe(1);
    expect(facets.integrity.get('unchecked')).toBe(3);
  });
  it('active_count_includes_new_filters', () => {
    expect(
      activeFilterCount(f({ achievements: ['has'], integrity: ['bad'] })),
    ).toBe(2);
  });
  it('filtersToRule_maps_new_facets', () => {
    const { rule } = filtersToRule(
      f({ achievements: ['pending'], integrity: ['bad', 'missing'] }),
      { systems: [], locations: [] } as unknown as LibraryView,
    );
    expect(rule.all).toEqual([
      { field: 'achievements', in: ['pending'] },
      { field: 'integrity', in: ['bad', 'missing'] },
    ]);
  });
  it('values_match_the_rule', () => {
    expect(achievementValuesOf(FACTS.g0)).toEqual(['has', 'pending']);
    expect(achievementValuesOf(undefined)).toEqual(['unchecked']);
    expect(integrityValuesOf(FACTS.g1)).toEqual(['bad', 'missing']);
    expect(integrityValuesOf(FACTS.g2)).toEqual(['unchecked', 'changed']);
  });
});

describe('Details cells', () => {
  const t = ((k: string) => k) as unknown as Parameters<
    typeof achievementsCell
  >[1];
  it('achievements_and_integrity_words', () => {
    expect(achievementsCell(FACTS.g0!.ra, t)).toBe('filters.ach.pending');
    expect(achievementsCell(FACTS.g1!.ra, t)).toBe('filters.ach.complete');
    expect(achievementsCell(FACTS.g2!.ra, t)).toBe(
      'filters.ach.unsupported-version',
    );
    expect(achievementsCell(undefined, t)).toBe('—');
    expect(integrityCell(FACTS.g0!.integrity, t)).toBe('integrity.status.good');
    expect(integrityCell(FACTS.g1!.integrity, t)).toBe('filters.int.missing');
    expect(integrityCell(FACTS.g2!.integrity, t)).toBe('integrity.stale');
    expect(integrityCell(undefined, t)).toBe('—');
  });
});
