/**
 * «Qué se lleva» (devices spec §11.5): what a device says of all that goes
 * on it. Every change is stored at once, and the table is read again.
 */
import { create } from 'zustand';

import { getBackend, type Backend } from '@/ipc/backend';
import { toBackendError, type BackendError } from '@/ipc/errors';
import type {
  DeviceAnswers,
  DeviceCard,
  DeviceSpace,
  DeviceTake,
} from '@/ipc/types';

import { useDevicesStore } from './devicesStore';

interface DeviceAnswersState {
  /** The device whose screen is open. */
  id: string | null;
  answers: DeviceAnswers | null;
  saving: boolean;
  /** The space with the whole library, while it is being asked. */
  whole: DeviceSpace | null;
  error: BackendError | null;
  open(id: string): Promise<void>;
  close(): void;
  /** null: as it was before anybody said anything. */
  say(part: string, take: DeviceTake | null): Promise<boolean>;
  /** The game goes as the device says. */
  forget(game: string): Promise<boolean>;
  askWhole(): Promise<void>;
  cancelWhole(): void;
  takeWhole(on: boolean): Promise<boolean>;
  follow(collections: string[]): Promise<boolean>;
  sayEmulator(
    device: DeviceCard,
    system: string,
    emulator: string | null,
  ): Promise<boolean>;
}

const INITIAL = {
  id: null as string | null,
  answers: null as DeviceAnswers | null,
  saving: false,
  whole: null as DeviceSpace | null,
  error: null as BackendError | null,
};

let seq = 0;

export const useDeviceAnswersStore = create<DeviceAnswersState>()((
  set,
  get,
) => {
  async function run(
    what: (b: Backend, id: string) => Promise<unknown>,
  ): Promise<boolean> {
    const { id, saving } = get();
    if (id === null || saving) return false;
    const mine = seq;
    set({ saving: true, error: null });
    let error: BackendError | null = null;
    try {
      const b = await getBackend();
      await what(b, id);
      const answers = await b.deviceAnswers(id);
      if (mine === seq) set({ answers });
    } catch (e) {
      error = toBackendError(e);
    }
    if (useDevicesStore.getState().id === id)
      await useDevicesStore.getState().refresh();
    if (mine === seq) set({ saving: false, error });
    return error === null;
  }

  return {
    ...INITIAL,
    async open(id) {
      const mine = (seq += 1);
      set({ ...INITIAL, id });
      try {
        const answers = await (await getBackend()).deviceAnswers(id);
        if (mine === seq) set({ answers });
      } catch (e) {
        if (mine === seq) set({ error: toBackendError(e) });
      }
    },
    close() {
      seq += 1;
      set({ ...INITIAL });
    },
    say: (part, take) => run((b, id) => b.setDeviceRule(id, null, part, take)),
    forget: (game) => run((b, id) => b.forgetDeviceAnswers(id, game)),
    async askWhole() {
      const { id, saving } = get();
      if (id === null || saving) return;
      const mine = seq;
      set({ saving: true, error: null });
      try {
        const whole = await (await getBackend()).wholeLibrarySpace(id);
        if (mine === seq) set({ whole, saving: false });
      } catch (e) {
        if (mine === seq) set({ error: toBackendError(e), saving: false });
      }
    },
    cancelWhole: () => set({ whole: null }),
    takeWhole(on) {
      set({ whole: null });
      return run((b, id) => b.takeWholeLibrary(id, on));
    },
    follow: (collections) =>
      run((b, id) => b.followDeviceCollections(id, collections)),
    sayEmulator: (device, system, emulator) =>
      run(async () => {
        const was = device.systems.find((s) => s.system_id === system);
        const blank = { system_id: system, accepted: null, folder: null };
        const refused = await useDevicesStore.getState().update(device.id, {
          systems: [{ ...(was ?? blank), emulator }],
        });
        useDevicesStore.getState().clearError();
        if (refused) throw refused;
      }),
  };
});

export function resetDeviceAnswersStore(): void {
  seq += 1;
  useDeviceAnswersStore.setState({ ...INITIAL });
}
