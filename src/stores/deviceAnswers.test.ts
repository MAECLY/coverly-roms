import { afterEach, describe, expect, it } from 'vitest';

import type { ConflictKind, DeviceConflict } from '@/ipc/types';

import {
  answerOf,
  answersFor,
  resetDeviceAnswers,
  useDeviceAnswers,
} from './deviceAnswers';

afterEach(resetDeviceAnswers);

const store = () => useDeviceAnswers.getState();
const said = () => store().said['dev-1']!;
const game = (
  id: string,
  conflict: ConflictKind = 'only-device',
): DeviceConflict => ({
  id,
  library: null,
  title: id,
  system: 'gba',
  conflict,
  offers: ['leave', 'bring'],
  answer: 'leave',
  not_brought: null,
});

describe('the answer of a kind', () => {
  it('is sent with the games that were seen under that kind', () => {
    store().sayOfKind('dev-1', 'only-device', 'bring', new Set(['a']));
    store().sayOfKind('dev-1', 'other-version', 'bring', new Set(['b']));
    expect(answersFor(said())).toEqual({
      of_kind: { 'only-device': 'bring', 'other-version': 'bring' },
      of_game: {},
      seen: { 'only-device': ['a'], 'other-version': ['b'] },
    });
    expect(answerOf(said(), game('a', 'other-version'))).toBe('leave');
  });

  it('goes with a game that is gone, and does not come back with it', () => {
    store().sayOfKind('dev-1', 'only-device', 'bring', new Set(['a', 'b']));
    store().keepOnly('dev-1', [game('b')]);
    expect(answerOf(said(), game('a'))).toBe('leave');
    expect(answerOf(said(), game('b'))).toBe('bring');
    store().keepOnly('dev-1', []);
    expect(said().kinds).toEqual({});
  });
});
