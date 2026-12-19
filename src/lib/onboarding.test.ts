import { afterEach, describe, expect, it } from 'vitest';

import type { SystemInfo } from '@/ipc/types';

import {
  machine,
  ONBOARDING_KEY,
  onboardingSkipped,
  setOnboardingSkipped,
  treeSystems,
} from './onboarding';

const sys = (id: string, name: string): SystemInfo => ({
  id,
  name,
  family: 'console',
  no_emulator: false,
});
const ALL = [
  sys('ps4', 'PlayStation 4'),
  sys('switch', 'Nintendo Switch'),
  sys('snes', 'Super Nintendo'),
  sys('megadrive', 'Mega Drive'),
];

describe('onboarding helpers', () => {
  afterEach(() => localStorage.removeItem(ONBOARDING_KEY));

  it('tree_defaults_to_ps4_and_snes', () => {
    expect(treeSystems([], ALL)).toEqual({
      modern: 'PlayStation 4',
      modernExt: 'pkg',
      retro: 'Super Nintendo',
      retroExt: 'sfc',
    });
  });

  it('tree_uses_the_first_picked_of_each_kind', () => {
    expect(treeSystems(['megadrive', 'switch', 'snes'], ALL)).toEqual({
      modern: 'Nintendo Switch',
      modernExt: 'nsp',
      retro: 'Mega Drive',
      retroExt: 'md',
    });
  });

  it('skipped_is_remembered_and_cleared', () => {
    expect(onboardingSkipped()).toBe(false);
    setOnboardingSkipped(true);
    expect(localStorage.getItem(ONBOARDING_KEY)).toBe('skipped');
    expect(onboardingSkipped()).toBe(true);
    setOnboardingSkipped(false);
    expect(onboardingSkipped()).toBe(false);
  });

  it('names_the_machine', () => {
    expect(machine('Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)')).toBe(
      'mac',
    );
    expect(machine('Mozilla/5.0 (Windows NT 10.0; Win64; x64)')).toBe('pc');
    expect(machine('Mozilla/5.0 (X11; Linux x86_64)')).toBe('other');
  });
});
