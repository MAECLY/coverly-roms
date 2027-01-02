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
  DeviceSystemAnswers,
  DeviceTake,
  DeviceTemplates,
} from '@/ipc/types';

import { useDevicesStore } from './devicesStore';

interface DeviceAnswersState {
  /** The device whose screen is open. */
  id: string | null;
  answers: DeviceAnswers | null;
  templates: DeviceTemplates | null;
  /** Something is being stored; what is said meanwhile waits for it. */
  saving: boolean;
  /** The space with the whole library, while it is being asked. */
  whole: DeviceSpace | null;
  error: BackendError | null;
  open(id: string): Promise<void>;
  close(): void;
  /** null: as it was before anybody said anything. */
  say(part: string, take: DeviceTake | null): Promise<boolean>;
  /** The same, of every game of a system. null: as the device says. */
  sayOf(
    system: string,
    part: string,
    take: DeviceTake | null,
  ): Promise<boolean>;
  /** Whether the games of a system go. */
  sayGoes(system: string, goes: boolean): Promise<boolean>;
  forgetSystem(system: string): Promise<boolean>;
  /** The game goes as the device says. */
  forget(game: string): Promise<boolean>;
  askWhole(): Promise<void>;
  cancelWhole(): void;
  takeWhole(on: boolean): Promise<boolean>;
  follow(collections: string[]): Promise<boolean>;
  /** Of several versions, the one that works with RetroAchievements goes. */
  preferRa(on: boolean): Promise<boolean>;
  applyTemplate(template: string, dropExceptions: boolean): Promise<boolean>;
  saveTemplate(name: string): Promise<boolean>;
  deleteTemplate(template: string): Promise<boolean>;
  sayEmulator(
    device: DeviceCard,
    system: string,
    emulator: string | null,
  ): Promise<boolean>;
}

const INITIAL = {
  id: null as string | null,
  answers: null as DeviceAnswers | null,
  templates: null as DeviceTemplates | null,
  saving: false,
  whole: null as DeviceSpace | null,
  error: null as BackendError | null,
};

let seq = 0;
/** What the device says, and what each template would do to it. */
async function read(id: string) {
  const b = await getBackend();
  const [answers, templates] = await Promise.all([
    b.deviceAnswers(id),
    b.deviceTemplates(id),
  ]);
  return { answers, templates };
}

/** What is stored, one after another: no click is lost. */
let tail: Promise<unknown> = Promise.resolve();
let waiting = 0;

export const useDeviceAnswersStore = create<DeviceAnswersState>()((
  set,
  get,
) => {
  /** Waits for what was said before, and does it. */
  async function inTurn(
    job: (b: Backend) => Promise<unknown>,
  ): Promise<boolean> {
    const mine = seq;
    waiting += 1;
    set({ saving: true, error: null });
    const turn = tail.then(async () => {
      try {
        await job(await getBackend());
        return true;
      } catch (e) {
        if (mine === seq) set({ error: toBackendError(e) });
        return false;
      }
    });
    tail = turn;
    const done = await turn;
    waiting -= 1;
    return done;
  }

  async function run(
    what: (b: Backend, id: string) => Promise<unknown>,
  ): Promise<boolean> {
    const { id } = get();
    if (id === null) return false;
    const mine = seq;
    const done = await inTurn((b) => what(b, id));
    // What is drawn meanwhile is what was said, and the last one reads it.
    if (waiting > 0) return done;
    try {
      const now = await read(id);
      if (mine === seq && waiting === 0) set(now);
    } catch (e) {
      if (mine === seq) set({ error: toBackendError(e) });
    }
    if (useDevicesStore.getState().id === id)
      await useDevicesStore.getState().refresh();
    if (mine === seq && waiting === 0) set({ saving: false });
    return done;
  }

  /** Drawn at once, so that a second click says the opposite. */
  function draw(
    system: string,
    how: (s: DeviceSystemAnswers) => DeviceSystemAnswers,
  ) {
    const { answers } = get();
    if (!answers) return;
    const systems = answers.systems.map((s) =>
      s.system_id === system ? how(s) : s,
    );
    set({ answers: { ...answers, systems } });
  }

  return {
    ...INITIAL,
    async open(id) {
      const mine = (seq += 1);
      set({ ...INITIAL, id });
      try {
        const now = await read(id);
        if (mine === seq) set(now);
      } catch (e) {
        if (mine === seq) set({ error: toBackendError(e) });
      }
    },
    close() {
      seq += 1;
      set({ ...INITIAL });
    },
    say(part, take) {
      const { answers } = get();
      // Drawn at once, so that a second click says the opposite.
      if (answers && take !== null)
        set({
          answers: {
            ...answers,
            parts: answers.parts.map(([p, says]) =>
              p === part ? [p, { ...says, take }] : [p, says],
            ),
          },
        });
      return run((b, id) => b.setDeviceRule(id, null, part, take));
    },
    sayOf(system, part, take) {
      const says = get().answers?.parts.find(([p]) => p === part)?.[1];
      if (says)
        draw(system, (s) => ({
          ...s,
          parts: s.parts.map((p) =>
            p.part !== part
              ? p
              : take === null || take === says.take
                ? { ...p, ...says }
                : { ...p, take, from: 'system' },
          ),
        }));
      return run((b, id) => b.setDeviceSystemRule(id, system, part, take));
    },
    sayGoes(system, goes) {
      draw(system, (s) => ({ ...s, goes }));
      return run((b, id) => b.setDeviceSystemGoes(id, system, goes));
    },
    forgetSystem: (system) => run((b, id) => b.forgetDeviceSystem(id, system)),
    forget: (game) => run((b, id) => b.forgetDeviceAnswers(id, game)),
    async askWhole() {
      const { id } = get();
      if (id === null) return;
      const mine = seq;
      await inTurn(async (b) => {
        const whole = await b.wholeLibrarySpace(id);
        if (mine === seq) set({ whole });
      });
      if (mine === seq && waiting === 0) set({ saving: false });
    },
    cancelWhole: () => set({ whole: null }),
    takeWhole(on) {
      set({ whole: null });
      return run((b, id) => b.takeWholeLibrary(id, on));
    },
    follow: (collections) =>
      run((b, id) => b.followDeviceCollections(id, collections)),
    preferRa(on) {
      // Drawn at once, so that a second click says the opposite.
      const { answers } = get();
      if (answers) set({ answers: { ...answers, prefer_ra: on } });
      return run((b, id) => b.preferDeviceRa(id, on));
    },
    applyTemplate: (template, dropExceptions) =>
      run((b, id) => b.applyDeviceTemplate(id, template, dropExceptions)),
    saveTemplate: (name) => run((b, id) => b.saveDeviceTemplate(id, name)),
    deleteTemplate: (template) => run((b) => b.deleteDeviceTemplate(template)),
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
  tail = Promise.resolve();
  useDeviceAnswersStore.setState({ ...INITIAL });
}
