import { describe, expect, it } from 'vitest';

import type { DeviceDraft, DeviceItem } from '../deviceTypes';
import {
  applyDraft,
  isOwn,
  itemGoes,
  noRules,
  setItem,
  setPart,
  type MockRules,
} from './mockDeviceRules';

const item = (part: 'updates' | 'dlc', rel: string): DeviceItem => ({
  part,
  rel,
  bytes: 1,
  version: null,
  newest: true,
  fit: { kind: 'goes' },
  on_device: false,
});
const ITEMS = [item('updates', 'U/1'), item('dlc', 'D/1'), item('dlc', 'D/2')];
const itemsOf = () => ITEMS;
const goes = (rules: MockRules, game: string) =>
  ITEMS.filter((i) => itemGoes(rules, game, i)).map((i) => i.rel);
const draft = (patch: Partial<DeviceDraft>): DeviceDraft => ({
  games: ['a', 'b'],
  all: [],
  own: [],
  next: false,
  keep: false,
  ...patch,
});

/** The same as the tests of the core (`devices_draft.rs`). */
describe('what the mock stores of a draft', () => {
  it('a game with its own answer keeps what the panel showed', () => {
    for (const next of [false, true]) {
      const rules = noRules(() => 'gba');
      setItem(rules, 'a', 'D/1', false, ITEMS);
      const kept = applyDraft(
        rules,
        draft({
          all: [
            ['updates', 'no'],
            ['dlc', 'no'],
          ],
          next,
        }),
        itemsOf,
      );
      expect(kept).toBe(1);
      expect(goes(rules, 'a')).toEqual(['U/1', 'D/2']);
      expect(goes(rules, 'b')).toEqual([]);
    }
  });

  it('a «no» for a part wins, and the same as the part is no answer', () => {
    const rules = noRules(() => 'gba');
    setItem(rules, 'a', 'D/1', false, ITEMS);
    setItem(rules, 'a', 'D/1', true, ITEMS);
    expect(isOwn(rules, 'a')).toBe(false);
    setPart(rules, 'a', 'dlc', 'no', ITEMS);
    setItem(rules, 'a', 'D/1', true, ITEMS);
    expect(goes(rules, 'a')).toEqual(['U/1', 'D/1']);
    setPart(rules, 'a', 'dlc', 'no', ITEMS);
    expect(goes(rules, 'a')).toEqual(['U/1']);
  });

  it('what the panel did not show keeps its answer', () => {
    const rules = noRules(() => 'gba');
    setPart(rules, 'a', 'art', 'no', ITEMS);
    setItem(rules, 'a', 'D/lost', false, ITEMS);
    setItem(rules, 'a', 'D/1', false, ITEMS);
    const own: DeviceDraft['own'] = [
      ['a', { parts: [['dlc', 'all']], items: [], over_own: true }],
    ];
    applyDraft(rules, draft({ games: ['a'], own }), itemsOf);
    expect([...rules.games.get('a')!.parts]).toEqual([['art', 'no']]);
    expect([...rules.games.get('a')!.items]).toEqual([['D/lost', false]]);
  });
});
