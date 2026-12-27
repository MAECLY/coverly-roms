/**
 * Counts the changes to the stored credentials in this session: their
 * values never reach the webview, so this is how a screen knows that what
 * it shows was worked out with other keys.
 */
import { create } from 'zustand';

import type { Settings } from '@/ipc/types';

import { useSettingsStore } from './settingsStore';

interface CredentialsStore {
  changes: number;
  bump(): void;
}

export const useCredentialsStore = create<CredentialsStore>()((set) => ({
  changes: 0,
  bump: () => set((s) => ({ changes: s.changes + 1 })),
}));

/** What an art search depends on: which sources are on, how SteamGridDB is
 * asked, and the credentials. */
export function stampOf(settings: Settings | null, changes: number): string {
  const { order, steamgriddb } = settings?.sources ?? {};
  return JSON.stringify([changes, order, steamgriddb]);
}

/** {@link stampOf} now. */
export function sourcesStamp(): string {
  return stampOf(
    useSettingsStore.getState().settings,
    useCredentialsStore.getState().changes,
  );
}
