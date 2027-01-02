/**
 * Which games of the library each device has (devices spec §9.3), for the
 * filter of the library and for the line of a sheet. It is asked again after
 * a read, a job or an answer, and when the window comes back; only the
 * latest answer counts.
 */
import { useEffect } from 'react';
import { create } from 'zustand';

import { getBackend } from '@/ipc/backend';
import type { DeviceGames } from '@/lib/filters';

import { useDevicesStore } from './devicesStore';
import { useFilterStore } from './filterStore';
import { useLibraryStore } from './libraryStore';

/** Several changes at once ask only once, in ms. */
const PAUSE = 250;

export interface DeviceOn extends DeviceGames {
  nickname: string;
  icon: string;
  /** The links that were not followed: what is in them is not known. */
  skipped_links: readonly string[];
  /** The folders that no system claims: nor is what is in these. */
  unknown_folders: readonly string[];
}

interface OnDevicesState {
  /** In the order of the start screen; empty until the first answer. */
  devices: readonly DeviceOn[];
  load(): Promise<void>;
  reset(): void;
}

let seq = 0;

export const useOnDevicesStore = create<OnDevicesState>()((set) => ({
  devices: [],
  async load() {
    const mine = (seq += 1);
    try {
      const { devices } = await (await getBackend()).gamesOnDevices();
      if (mine !== seq) return;
      set({
        devices: devices.map((d) => ({
          ...d,
          on: new Set(d.on),
          maybe: new Set(d.maybe),
        })),
      });
      // One that was forgotten would filter by nothing that can be seen.
      useFilterStore.getState().keepDevices(
        devices.map((d) => d.id),
        devices.some((d) => d.read),
      );
    } catch {
      // What was known is kept: the library works without it.
    }
  },
  reset() {
    seq += 1;
    set({ devices: [] });
  },
}));

/** Keeps it as the open library and its devices are; `null`: no library. */
export function useOnDevicesSync(library: string | null): void {
  const view = useDevicesStore((s) => s.view);
  // A read ends, or a job starts to change the card.
  const reading = useDevicesStore((s) => Object.keys(s.reading).length);
  const generation = useLibraryStore((s) => s.view?.generation);
  useEffect(() => {
    if (library === null) {
      useOnDevicesStore.getState().reset();
      return;
    }
    const timer = setTimeout(
      () => void useOnDevicesStore.getState().load(),
      PAUSE,
    );
    return () => clearTimeout(timer);
  }, [library, view, reading, generation]);
  // The command line may have read a device meanwhile.
  useEffect(() => {
    if (library === null) return;
    const again = () => void useOnDevicesStore.getState().load();
    window.addEventListener('focus', again);
    return () => window.removeEventListener('focus', again);
  }, [library]);
}
