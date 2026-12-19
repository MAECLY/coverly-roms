// The first-run guide (library A.2 D50/D51): whether the user said «Ahora
// no», which machine to name, and the systems the per-game tree shows.
import type { SystemInfo } from '@/ipc/types';

/** `"skipped"` once «Ahora no» was chosen; kept in the webview only. */
export const ONBOARDING_KEY = 'coverly.onboarding.v1';

function storage(): Storage | undefined {
  try {
    return globalThis.localStorage;
  } catch {
    return undefined;
  }
}

export function onboardingSkipped(): boolean {
  try {
    return storage()?.getItem(ONBOARDING_KEY) === 'skipped';
  } catch {
    return false;
  }
}

export function setOnboardingSkipped(skipped: boolean): void {
  try {
    if (skipped) storage()?.setItem(ONBOARDING_KEY, 'skipped');
    else storage()?.removeItem(ONBOARDING_KEY);
  } catch {
    // Remembering «Ahora no» is a convenience only.
  }
}

export type Machine = 'mac' | 'pc' | 'other';

/** The machine the explanation names («del Mac», «del PC»…). */
export function machine(
  ua: string = typeof navigator === 'undefined' ? '' : navigator.userAgent,
): Machine {
  if (/Mac/i.test(ua)) return 'mac';
  if (/Win/i.test(ua)) return 'pc';
  return 'other';
}

/** Systems whose games keep their own folder (base, updates, DLC…) in
 * Coverly's library layout. */
export const GAME_FOLDER_SYSTEMS: ReadonlySet<string> = new Set([
  'ps3',
  'ps4',
  'ps5',
  'psvita',
  'switch',
  'wiiu',
]);

/** The two systems the tree explains: the first picked game-folder one
 * and the first picked retro one, PS4 and SNES when none (D51). */
export function treeSystems(
  picked: readonly string[],
  all: readonly SystemInfo[],
): { modern: string; modernExt: string; retro: string; retroExt: string } {
  const name = (id: string) => all.find((s) => s.id === id)?.name ?? id;
  const modern = picked.find((id) => GAME_FOLDER_SYSTEMS.has(id)) ?? 'ps4';
  const retro = picked.find((id) => !GAME_FOLDER_SYSTEMS.has(id)) ?? 'snes';
  return {
    modern: name(modern),
    modernExt: MODERN_EXT[modern] ?? 'pkg',
    retro: name(retro),
    retroExt: RETRO_EXT[retro] ?? 'zip',
  };
}

/** A typical file extension of a game-folder system's base game. */
const MODERN_EXT: Readonly<Record<string, string>> = {
  ps3: 'pkg',
  ps4: 'pkg',
  ps5: 'pkg',
  psvita: 'vpk',
  switch: 'nsp',
  wiiu: 'wua',
};

/** A typical file extension of a retro system's game, for the tree. */
const RETRO_EXT: Readonly<Record<string, string>> = {
  snes: 'sfc',
  nes: 'nes',
  gb: 'gb',
  gbc: 'gbc',
  gba: 'gba',
  n64: 'z64',
  nds: 'nds',
  megadrive: 'md',
  mastersystem: 'sms',
  gamegear: 'gg',
  psx: 'chd',
  ps2: 'chd',
  psp: 'iso',
  dreamcast: 'chd',
  pcengine: 'pce',
};
