import { expect, it } from 'vitest';

import sample from '@/ipc/contract.sample.json';
import type { DeviceCopyEnd, DeviceCopyView } from '@/ipc/types';

import { copyText } from './copyText';

/** An undo that found nothing of the job but its lists of games. */
const view = (lists_kept: DeviceCopyEnd['lists_kept']): DeviceCopyView => {
  const ended = (sample.device_copy.views as unknown as DeviceCopyView[]).find(
    (v) => v.end !== null,
  )!;
  const none = { done: [], pictures: 0, of: 0, paused: null, not_kept: false };
  return {
    ...ended,
    kind: 'undo',
    state: 'ended',
    error: null,
    end: { ...ended.end!, ...none, lists_kept },
  };
};
const say = (v: DeviceCopyView) => copyText((key) => key, v, 'es');

it('an undo of the lists alone does not count games', () => {
  expect(say(view([]))).toBe('devices.copy.undoneList');
  expect(say(view([{ title: 'gba', why: 'unsaved-list' }]))).toBe(
    'devices.copy.undoneNoList',
  );
});
