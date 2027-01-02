import { readFileSync } from 'node:fs';
import path from 'node:path';

import { describe, expect, it } from 'vitest';

import {
  RULE_ART_VALUES,
  type CollectionRule,
  type RuleSubject,
} from '@/ipc/collectionTypes';
import { twoLocationView } from '@/test/twoLocations';

import {
  filtersToRule,
  ruleMatches,
  ruleProblem,
  subjectOf,
} from './collectionRule';
import { ART_FILTERS, EMPTY_FILTERS } from './filters';

interface Fixture {
  subjects: Record<string, RuleSubject>;
  cases: {
    name: string;
    rule: CollectionRule;
    match: string[];
    unknown: string[];
  }[];
  invalid: { name: string; rule: unknown; error: string }[];
}

const fixture = JSON.parse(
  readFileSync(
    path.resolve(
      __dirname,
      '../../crates/coverly-core/tests/fixtures/collections/rule-cases.json',
    ),
    'utf8',
  ),
) as Fixture;

describe('collection rules (shared with Rust)', () => {
  it('shared_fixture_cases_match_rust', () => {
    expect(fixture.cases.length).toBeGreaterThanOrEqual(20);
    const ids = Object.keys(fixture.subjects).sort();
    for (const c of fixture.cases) {
      expect(ruleProblem(c.rule), c.name).toBeNull();
      const match: string[] = [];
      const unknown: string[] = [];
      for (const id of ids) {
        const r = ruleMatches(c.rule, fixture.subjects[id]!);
        if (r === 'match') match.push(id);
        else if (r === 'unknown') unknown.push(id);
      }
      expect(match, `${c.name}: match`).toEqual([...c.match].sort());
      expect(unknown, `${c.name}: unknown`).toEqual([...c.unknown].sort());
    }
  });

  it('takes a «Sin …» value for every type, as the filter does', () => {
    expect(RULE_ART_VALUES).toEqual(ART_FILTERS.filter((a) => a !== 'all'));
  });

  it('refuses every invalid rule Rust refuses', () => {
    for (const c of fixture.invalid) {
      expect(ruleProblem(c.rule), c.name).not.toBeNull();
    }
  });
});

describe('filtersToRule', () => {
  it('a_rule_does_not_keep_the_devices_and_says_so', () => {
    const view = twoLocationView();
    for (const f of [{ devices: ['dev-1'] }, { onNone: true }])
      expect(filtersToRule({ ...EMPTY_FILTERS, ...f }, view)).toEqual({
        rule: { v: 1, all: [] },
        dropped: ['devices'],
      });
  });

  it('filters_to_rule_converts_indexes_to_ids_and_lists_dropped', () => {
    const view = twoLocationView();
    const sys = view.systems[0]!;
    const { rule, dropped } = filtersToRule(
      {
        ...EMPTY_FILTERS,
        query: 'mario',
        systems: [0],
        regions: ['japan'],
        locations: [1],
        art: 'missing-cover',
        exts: ['.SFC'],
        sizeMin: 10,
        content: { ...EMPTY_FILTERS.content, dlc: true },
      },
      view,
    );
    expect(rule).toEqual({
      v: 1,
      all: [
        { field: 'system', in: [sys.system_id ?? sys.folder] },
        { field: 'region', in: ['japan'] },
        { field: 'location', in: ['loc-tiny'] },
        { field: 'art', in: ['missing-cover'] },
        { field: 'ext', in: ['sfc'] },
      ],
    });
    expect(ruleProblem(rule)).toBeNull();
    expect(dropped).toEqual(['query', 'size', 'content']);
  });

  it('an empty filter is an empty rule', () => {
    const { rule, dropped } = filtersToRule(EMPTY_FILTERS, twoLocationView());
    expect(rule).toEqual({ v: 1, all: [] });
    expect(dropped).toEqual([]);
  });
});

describe('subjectOf', () => {
  it('has no art for an offline location and reads facts and favorites', () => {
    const view = twoLocationView();
    const away = {
      ...view.entries.find((e) => e.location === 1)!,
      game_id: 'g-a',
    };
    const here = {
      ...view.entries.find((e) => e.location === 0)!,
      game_id: 'g-h',
    };
    const favs = new Set(['g-h']);
    expect(subjectOf(away, undefined, view, favs).art).toBeNull();
    const s = subjectOf(here, { year: 1994, genres: ['RPG'] }, view, favs);
    expect(s.art).not.toBeNull();
    expect(s.favorite).toBe(true);
    expect(s.year).toBe(1994);
    expect(s.location_id).toBe('loc-main');
    expect(
      ruleMatches({ v: 1, all: [{ field: 'genre', in: ['rpg'] }] }, s),
    ).toBe('match');
  });
});
