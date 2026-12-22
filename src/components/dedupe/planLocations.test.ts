import { describe, expect, it } from 'vitest';

import type { PlanLocationView } from '@/ipc/dedupeTypes';

import { placeOf } from './planLocations';

const loc = (root: string): PlanLocationView => ({
  root_id: root,
  label: root,
  root,
  roms_dir: root,
  quarantine: `${root}/_Duplicados`,
  same_volume: true,
  removable: false,
});

describe('placeOf', () => {
  it('takes the deepest location that holds the file', () => {
    const [a, b] = [loc('/Volumes/A'), loc('/Volumes/A/Juegos')];
    expect(placeOf([a, b], '/Volumes/A/Juegos/PS3/x.iso')).toBe(b);
    expect(placeOf([a, b], '/Volumes/A/GBA/x.gba')).toBe(a);
  });

  it('compares whole folder names', () => {
    expect(placeOf([loc('/Volumes/A')], '/Volumes/AB/x.gba')).toBeNull();
    expect(placeOf([loc('D:\\')], 'D:\\PS3\\x.iso')?.root).toBe('D:\\');
  });
});
