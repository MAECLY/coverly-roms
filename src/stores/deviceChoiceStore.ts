/**
 * The panel of what goes with each game (devices spec V48): open for some
 * games of a device, it keeps what the user says until «Añadir». Until then
 * nothing is stored, and the bar says the space of the draft.
 */
import { create } from 'zustand';

import { getBackend } from '@/ipc/backend';
import { toBackendError, type BackendError } from '@/ipc/errors';
import type { DeviceChoiceOf, DeviceDraftSpace } from '@/ipc/types';
import {
  startPanel,
  toDraft,
  type Panel,
  type PanelKind,
} from '@/lib/choicePanel';

import { NO_TICKS, type Ticks } from '@/lib/deviceChoice';

import { useDevicesStore } from './devicesStore';

/** The bar waits for the ticks to stop, in ms. */
const PAUSE = 200;
/** With more games than these, only the ones with something to decide. */
const MANY = 20;

type PanelTodo = 'to-copy' | 'to-update' | 'lacking';
export type PanelFilter = 'all' | 'with' | 'own';

interface DeviceChoiceState {
  /** The device it is of. */
  id: string | null;
  panel: Panel | null;
  /** The games are being asked for. */
  asking: boolean;
  /** Of the last ones that were asked for: the ones that may go, and how
   * many cannot because their system is off. */
  asked: { games: string[]; off: number };
  /** The filter whose games had nothing to choose. */
  nothing: PanelTodo | null;
  filter: PanelFilter;
  text: string;
  /** Of the draft; null until it is known. */
  space: DeviceDraftSpace | null;
  counting: boolean;
  saving: boolean;
  error: BackendError | null;
  /** Opens it, unless none of the games has an update or a DLC. */
  ask(
    id: string,
    of: DeviceChoiceOf,
    kind: PanelKind,
  ): Promise<'open' | 'nothing' | 'stale' | BackendError>;
  /** With every game that has something to be done, of what is shown. */
  askTodo(id: string, todo: PanelTodo): Promise<void>;
  change(how: (panel: Panel) => Panel): void;
  show(patch: { filter?: PanelFilter; text?: string }): void;
  add(): Promise<boolean>;
  close(): void;
}

const INITIAL = {
  id: null as string | null,
  panel: null as Panel | null,
  asking: false,
  asked: { games: [] as string[], off: 0 },
  nothing: null as PanelTodo | null,
  filter: 'all' as PanelFilter,
  text: '',
  space: null as DeviceDraftSpace | null,
  counting: false,
  saving: false,
  error: null as BackendError | null,
};

const KIND = {
  'to-copy': 'change',
  'to-update': 'news',
  lacking: 'lacking',
} as const;

/** The ticks when it was asked for: a later one is of nobody here. */
let ticked: Ticks = NO_TICKS;
let askSeq = 0;
let spaceSeq = 0;
let timer: ReturnType<typeof setTimeout> | null = null;

function still() {
  spaceSeq += 1;
  if (timer) clearTimeout(timer);
  timer = null;
}

export const useDeviceChoiceStore = create<DeviceChoiceState>()((set, get) => {
  function count(wait: number) {
    still();
    const mine = spaceSeq;
    set({ counting: true });
    timer = setTimeout(() => {
      timer = null;
      void (async () => {
        const { id, panel } = get();
        if (id === null || !panel) return;
        try {
          const b = await getBackend();
          const space = await b.deviceDraftSpace(id, toDraft(panel));
          if (mine === spaceSeq) set({ space, counting: false, error: null });
        } catch (e) {
          if (mine === spaceSeq)
            set({ space: null, counting: false, error: toBackendError(e) });
        }
      })();
    }, wait);
  }

  return {
    ...INITIAL,
    async ask(id, of, kind) {
      const mine = (askSeq += 1);
      ticked = useDevicesStore.getState().ticks;
      still();
      set({ ...INITIAL, asking: true });
      try {
        const choice = await (await getBackend()).deviceChoice(id, of);
        // Something else was asked, or it was closed.
        if (mine !== askSeq) return 'stale';
        const having = choice.games.filter((g) => g.items.length > 0).length;
        const asked = {
          games: choice.games.map((g) => g.id),
          off: choice.off,
        };
        if (having === 0) {
          set({ asking: false, asked });
          return 'nothing';
        }
        set({
          id,
          panel: startPanel(choice, kind),
          asking: false,
          asked,
          filter:
            choice.games.length > MANY && having < choice.games.length
              ? 'with'
              : 'all',
        });
        count(0);
        return 'open';
      } catch (e) {
        if (mine === askSeq) set({ asking: false });
        return toBackendError(e);
      }
    },
    async askTodo(id, todo) {
      const devices = useDevicesStore.getState;
      const query = { ...devices().query, status: null, todo };
      let error: BackendError | null = null;
      try {
        // Which games they are now: the panel is of those and no other.
        const { stamp } = await (
          await getBackend()
        ).deviceComparison(id, { ...query, offset: 0, limit: 0 });
        // Meanwhile the user went somewhere else.
        if (devices().id !== id) return;
        const filter = {
          query: { ...query, offset: 0, limit: 0 },
          stamp,
          except: [],
        };
        const got = await get().ask(id, { filter }, KIND[todo]);
        if (typeof got !== 'string') error = got;
        else if (got === 'nothing') set({ nothing: todo });
      } catch (e) {
        error = toBackendError(e);
      }
      if (error && devices().id === id)
        useDevicesStore.setState({ rowsError: error });
    },
    change(how) {
      const { panel, saving } = get();
      if (!panel || saving) return;
      const then = how(panel);
      set({ panel: then });
      // The last one of them followed the rest: the list is not empty.
      if (get().filter === 'own' && then.own.size === 0) set({ filter: 'all' });
      count(PAUSE);
    },
    show: (patch) => set(patch),
    async add() {
      const { id, panel, saving } = get();
      if (id === null || !panel || saving) return false;
      still();
      set({ saving: true, counting: false, error: null });
      try {
        const done = await (
          await getBackend()
        ).takeDeviceDraft(id, toDraft(panel));
        set({ ...INITIAL });
        await useDevicesStore.getState().tookDraft(id, done, ticked);
        return true;
      } catch (e) {
        set({ saving: false, error: toBackendError(e) });
        return false;
      }
    },
    close() {
      askSeq += 1;
      still();
      set({ ...INITIAL });
    },
  };
});

export function resetDeviceChoiceStore(): void {
  askSeq += 1;
  still();
  useDeviceChoiceStore.setState({ ...INITIAL });
}
