/**
 * «Dispositivos» (devices spec §11): the user's consoles and cards, what is
 * being read of them, and the table of the one that is open. The backend
 * tells what changes; only the latest answer to each question counts.
 */
import { create } from 'zustand';

import { getBackend, type Backend } from '@/ipc/backend';
import { toBackendError, type BackendError } from '@/ipc/errors';
import type {
  AddDevice,
  CardFileAction,
  DeviceAnswer,
  DeviceChange,
  DeviceReadEvent,
  DeviceRow,
  DeviceRows,
  DeviceRowsQuery,
  DevicesView,
} from '@/ipc/types';

export const DEVICE_PAGE = 200;
/** The most rows the backend gives at once. */
const MOST = 500;
/** A read refreshes the table this often, in ms. */
const REFRESH = 1000;

export type DevicesStatus = 'idle' | 'loading' | 'ready' | 'error';
export type DeviceFilter = Omit<DeviceRowsQuery, 'offset' | 'limit'>;
export type ReadProgress = Omit<DeviceReadEvent, 'finished' | 'error'>;

export interface OpenRows extends DeviceRows {
  /** The device they are of. */
  id: string;
}

const NO_FILTER: DeviceFilter = {
  status: null,
  system: null,
  text: '',
  by_size: false,
};

interface DevicesState {
  view: DevicesView | null;
  status: DevicesStatus;
  /** Why it could not be listed, or the last refused change. */
  error: BackendError | null;
  /** What each device that is being read is at. */
  reading: Record<string, ReadProgress>;
  /** How the last read of each ended, when it was not well. */
  failed: Record<string, BackendError>;
  /** The device whose table is open. */
  id: string | null;
  rows: OpenRows | null;
  rowsError: BackendError | null;
  query: DeviceFilter;
  /** Listens to the backend until what it answers is called. */
  connect(): Promise<() => void>;
  load(): Promise<void>;
  open(id: string): Promise<void>;
  close(): void;
  setQuery(patch: Partial<DeviceFilter>): Promise<void>;
  /** The next page of the table. */
  more(): Promise<void>;
  /** The same rows again, as they are now. */
  refresh(): Promise<void>;
  add(request: AddDevice): Promise<boolean>;
  update(id: string, patch: DeviceChange): Promise<BackendError | null>;
  /** With `cardFile`, Coverly's own file goes from the card too. */
  forget(id: string, cardFile?: boolean): Promise<boolean>;
  cardFile(id: string, action: CardFileAction): Promise<boolean>;
  answer(id: string, answer: DeviceAnswer): Promise<boolean>;
  read(id: string, all?: boolean): Promise<void>;
  stop(id: string): Promise<void>;
  check(id: string, game: string): Promise<void>;
  pair(game: string, libraryGame: string | null): Promise<boolean>;
  clearError(): void;
}

const INITIAL = {
  view: null as DevicesView | null,
  status: 'idle' as DevicesStatus,
  error: null as BackendError | null,
  reading: {} as Record<string, ReadProgress>,
  failed: {} as Record<string, BackendError>,
  id: null as string | null,
  rows: null as OpenRows | null,
  rowsError: null as BackendError | null,
  query: NO_FILTER,
};

let viewSeq = 0;
let rowsSeq = 0;
/** A page that is being asked for. */
let paging = false;
let refreshedAt = 0;
let timer: ReturnType<typeof setTimeout> | null = null;

function without<T>(from: Record<string, T>, id: string): Record<string, T> {
  if (!(id in from)) return from;
  const rest = { ...from };
  delete rest[id];
  return rest;
}

const rowKey = (r: DeviceRow) => `${r.library?.id ?? ''}|${r.device?.id ?? ''}`;

export const useDevicesStore = create<DevicesState>()((set, get) => {
  function show(view: DevicesView) {
    viewSeq += 1;
    set({ view, status: 'ready' });
  }

  /** The first `count` rows of the open table, in the backend's pages. */
  async function fetch(count: number): Promise<void> {
    const { id, query } = get();
    if (id === null) return;
    const mine = (rowsSeq += 1);
    paging = false;
    try {
      const b = await getBackend();
      let all: DeviceRows | null = null;
      let have = 0;
      do {
        const page: DeviceRows = await b.deviceComparison(id, {
          ...query,
          offset: have,
          limit: Math.min(MOST, count - have),
        });
        if (mine !== rowsSeq) return;
        const before: DeviceRow[] = all?.rows ?? [];
        all = { ...page, rows: [...before, ...page.rows] };
        if (page.rows.length === 0) break;
        have = all.rows.length;
      } while (have < Math.min(count, all.total));
      refreshedAt = Date.now();
      set({ rows: { id, ...all }, rowsError: null });
    } catch (e) {
      if (mine === rowsSeq) set({ rowsError: toBackendError(e) });
    }
  }

  const refresh = () =>
    fetch(Math.max(DEVICE_PAGE, get().rows?.rows.length ?? 0));

  /** Now, or when a second went by since the last time. */
  function refreshSoon(now: boolean) {
    const left = refreshedAt + REFRESH - Date.now();
    if (now || left <= 0) {
      if (timer) clearTimeout(timer);
      timer = null;
      refreshedAt = Date.now();
      void refresh();
    } else
      timer ??= setTimeout(() => {
        timer = null;
        refreshedAt = Date.now();
        void refresh();
      }, left);
  }

  function onRead(e: DeviceReadEvent) {
    const { finished, error, ...progress } = e;
    set((s) => ({
      reading: finished
        ? without(s.reading, e.id)
        : { ...s.reading, [e.id]: progress },
      failed:
        finished && error
          ? { ...s.failed, [e.id]: toBackendError(error) }
          : without(s.failed, e.id),
    }));
    if (e.id === get().id && (finished || e.step === 'contents'))
      refreshSoon(finished);
  }

  async function change(
    run: (b: Backend) => Promise<DevicesView>,
  ): Promise<BackendError | null> {
    try {
      show(await run(await getBackend()));
      set({ error: null });
      return null;
    } catch (e) {
      const error = toBackendError(e);
      set({ error });
      return error;
    }
  }

  return {
    ...INITIAL,
    async connect() {
      const b = await getBackend();
      const offs = await Promise.all([
        b.onDevices(show),
        b.onDeviceRead(onRead),
      ]);
      return () => {
        offs.forEach((off) => off());
        set({ reading: {} });
      };
    },
    async load() {
      const mine = (viewSeq += 1);
      if (!get().view) set({ status: 'loading' });
      try {
        const view = await (await getBackend()).listDevices();
        if (mine === viewSeq) set({ view, status: 'ready', error: null });
      } catch (e) {
        if (mine === viewSeq)
          set({ status: 'error', error: toBackendError(e) });
      }
    },
    async open(id) {
      if (get().id !== id)
        set({ id, rows: null, rowsError: null, query: NO_FILTER });
      await fetch(DEVICE_PAGE);
    },
    close() {
      rowsSeq += 1;
      if (timer) clearTimeout(timer);
      timer = null;
      set({ id: null, rows: null, rowsError: null, query: NO_FILTER });
    },
    async setQuery(patch) {
      set((s) => ({ query: { ...s.query, ...patch } }));
      await fetch(DEVICE_PAGE);
    },
    async more() {
      const { id, rows, query } = get();
      if (paging || !rows || rows.rows.length >= rows.total) return;
      const mine = rowsSeq;
      paging = true;
      try {
        const page = await (
          await getBackend()
        ).deviceComparison(id!, {
          ...query,
          offset: rows.rows.length,
          limit: DEVICE_PAGE,
        });
        if (mine !== rowsSeq) return;
        const seen = new Set(rows.rows.map(rowKey));
        set({
          rows: {
            id: id!,
            ...page,
            rows: [
              ...rows.rows,
              ...page.rows.filter((r) => !seen.has(rowKey(r))),
            ],
          },
        });
      } catch (e) {
        if (mine === rowsSeq) set({ rowsError: toBackendError(e) });
      } finally {
        if (mine === rowsSeq) paging = false;
      }
    },
    refresh,
    add: async (request) =>
      (await change((b) => b.addDevice(request))) === null,
    update: (id, patch) => change((b) => b.updateDevice(id, patch)),
    forget: async (id, cardFile = false) =>
      (await change((b) => b.forgetDevice(id, cardFile))) === null,
    cardFile: async (id, action) =>
      (await change((b) => b.deviceCardFile(id, action))) === null,
    async answer(id, answer) {
      const ok = (await change((b) => b.answerDevice(id, answer))) === null;
      if (ok && get().id === id) await refresh();
      return ok;
    },
    async read(id, all = false) {
      set((s) => ({ failed: without(s.failed, id) }));
      try {
        await (await getBackend()).readDevice(id, all);
      } catch (e) {
        set((s) => ({ failed: { ...s.failed, [id]: toBackendError(e) } }));
      }
    },
    async stop(id) {
      await (await getBackend()).stopDeviceRead(id);
    },
    async check(id, game) {
      set((s) => ({ failed: without(s.failed, id) }));
      try {
        await (await getBackend()).checkDeviceGame(id, game);
      } catch (e) {
        set((s) => ({ failed: { ...s.failed, [id]: toBackendError(e) } }));
      }
    },
    async pair(game, libraryGame) {
      try {
        await (await getBackend()).pairDeviceGame(game, libraryGame);
        await refresh();
        return true;
      } catch (e) {
        set({ rowsError: toBackendError(e) });
        return false;
      }
    },
    clearError: () => set({ error: null }),
  };
});

export function resetDevicesStore(): void {
  viewSeq += 1;
  rowsSeq += 1;
  paging = false;
  refreshedAt = 0;
  if (timer) clearTimeout(timer);
  timer = null;
  useDevicesStore.setState({ ...INITIAL });
}
