import { describe, expect, it } from 'vitest';

import type { CollectionView } from '@/ipc/collectionTypes';
import type { EntryView } from '@/ipc/types';

import { moveMembers, stepMembers } from './collectionOrder';
import type { Game } from './games';

const game = (id: number): Game =>
  ({
    entry: { id, game_id: `g${id}` } as EntryView,
    revisions: [],
    children: [],
    demos: [],
  }) as unknown as Game;

const c = {
  id: 'c',
  kind: 'manual',
  members: ['g1', 'g2', 'g3', 'g4', 'gOff'],
} as CollectionView;
const list = [1, 2, 3, 4].map(game);

describe('manual collection order', () => {
  it('moves_before_and_after_keeping_offline_last', () => {
    expect(moveMembers(c, list, new Set([4]), 2, false)).toEqual([
      'g1',
      'g4',
      'g2',
      'g3',
      'gOff',
    ]);
    expect(moveMembers(c, list, new Set([1, 2]), 3, true)).toEqual([
      'g3',
      'g1',
      'g2',
      'g4',
      'gOff',
    ]);
  });

  it('steps_and_stops_at_the_edges', () => {
    expect(stepMembers(c, list, new Set([2]), -1)).toEqual([
      'g2',
      'g1',
      'g3',
      'g4',
      'gOff',
    ]);
    expect(stepMembers(c, list, new Set([1]), -1)).toBeNull();
    expect(stepMembers(c, list, new Set([4]), 1)).toBeNull();
  });
});
