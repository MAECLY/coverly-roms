import { describe, expect, it } from 'vitest';

import type { DeviceProof, DeviceRow, DeviceRowSide } from '@/ipc/types';

import { statusText } from './deviceStatus';

const side = (incomplete = false): DeviceRowSide => ({
  id: 'x',
  title: 'X',
  rel_path: 'gba/X.gba',
  format: 'gba',
  files: 1,
  bytes: 10,
  incomplete,
});
const same = (
  proof: DeviceProof,
  read_at: number,
  over: Partial<DeviceRow> = {},
): DeviceRow => ({
  status: 'same',
  proof,
  whole: false,
  read_at,
  from_card: false,
  system_id: 'gba',
  library: side(),
  device: side(),
  odd_sheet: false,
  by_user: false,
  library_offline: false,
  unread_library: null,
  unread_device: null,
  also_on: [],
  goes: 'no',
  will: 'nothing',
  missing: [],
  stays: [],
  brings: { updates: 0, dlc: 0, mods: 0 },
  all_updates: false,
  alone: false,
  collection: null,
  instead: null,
  for_ra: null,
  held_since: null,
  changed_both: false,
  was_in_library: false,
  both: null,
  ...over,
});

describe('statusText', () => {
  it.each([
    ['full', 200, 100, 'devices.status.identical'],
    ['full', 50, 100, 'devices.status.identicalOn'],
    ['prefix', 200, 100, 'devices.status.start'],
    ['declared', 200, 100, 'devices.status.declared'],
    ['title', 200, 100, 'devices.status.title'],
    ['prefix', 50, 100, 'devices.status.asLastRead'],
    ['prefix', 50, null, 'devices.status.asLastRead'],
  ] as const)('%s read at %i, connected at %s', (proof, readAt, since, key) => {
    expect(statusText(same(proof, readAt), since).key).toBe(key);
  });

  it('only a whole game is «comprobado», with its date once the card left', () => {
    const whole = { whole: true };
    expect(statusText(same('full', 200, whole), 100).key).toBe(
      'devices.status.checked',
    );
    expect(statusText(same('full', 50, whole), 100)).toEqual({
      key: 'devices.status.checkedOn',
      values: { date: 50 },
    });
  });

  it.each(['full', 'declared', 'title', 'prefix'] as const)(
    'one that another computer read is never «comprobado» (%s)',
    (proof) => {
      // The card dates what it tells by the day, before any connection.
      const told = same(proof, 50, { whole: true, from_card: true });
      expect(statusText(told, 100).key).toBe('devices.status.fromCard');
      expect(statusText(told, null).key).toBe('devices.status.fromCard');
    },
  );

  it.each(['full', 'declared', 'title', 'prefix'] as const)(
    'one that is cut says on which side, whatever the proof (%s)',
    (proof) => {
      const cut = (library: boolean, device: boolean) =>
        statusText(
          same(proof, 200, {
            status: 'incomplete',
            library: side(library),
            device: side(device),
          }),
          100,
        );
      expect(cut(false, true)).toEqual({
        key: 'devices.status.incomplete',
        values: { where: 'devices.where.device' },
      });
      expect(cut(true, false).values.where).toBe('devices.where.library');
      expect(cut(true, true).values.where).toBe('devices.where.both');
    },
  );

  it.each([
    ['other-format', 'otherFormat'],
    ['other-version', 'otherVersion'],
    ['changed', 'changed'],
    ['unsure', 'unsure'],
    ['only-library', 'onlyLibrary'],
    ['only-device', 'onlyDevice'],
    ['unchecked', 'unchecked'],
  ] as const)('%s', (status, key) => {
    expect(statusText(same('prefix', 200, { status }), 100).key).toBe(
      `devices.status.${key}`,
    );
  });
});
