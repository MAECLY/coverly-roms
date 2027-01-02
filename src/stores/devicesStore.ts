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
  DeviceChoiceOf,
  DeviceReadEvent,
  DeviceRow,
  DeviceRows,
  DeviceSeen,
  DeviceRowsQuery,
  DecidedGames,
  DeviceDecision,
  DeviceOutGames,
  DevicesView,
  PickedGames,
} from '@/ipc/types';
import {
  NO_TICKS,
  setTicks,
  tickAll,
  ticksAfter,
  ticksSince,
  type Ticks,
} from '@/lib/deviceChoice';

export const DEVICE_PAGE = 200;
/** The most rows the backend gives at once. */
const MOST = 500;
/** A read refreshes the table this often, in ms. */
const REFRESH = 1000;

export type DevicesStatus = 'idle' | 'loading' | 'ready' | 'error';
export type DeviceFilter = Omit<DeviceRowsQuery, 'offset' | 'limit'>;
export type ReadProgress = Omit<DeviceReadEvent, 'finished' | 'error'>;

/** What games that are on a device are chosen for. */
export type DevicePick = 'remove' | 'bring';
export type RowAt = Record<'library' | 'device', string | null>;

export interface OpenRows extends DeviceRows {
  /** The device they are of. */
  id: string;
}

/** What was just chosen, to say it. */
export interface Taken extends PickedGames {
  take: boolean;
}

/** What was just decided. */
export interface Decided extends DecidedGames {
  decision: DeviceDecision;
}

export const NO_FILTER: DeviceFilter = {
  status: null,
  todo: null,
  chosen: false,
  there: false,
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
  /** What the games that are being chosen there are for. */
  pick: DevicePick;
  /** The row the table was left at, by its game on each side. */
  at: RowAt | null;
  ticks: Ticks;
  /** The ticked games are being chosen. */
  taking: boolean;
  taken: Taken | null;
  decided: Decided | null;
  /** Listens to the backend until what it answers is called. */
  connect(): Promise<() => void>;
  load(): Promise<void>;
  /** `text`: what it is searched for, when it was not open. */
  open(id: string, text?: string): Promise<void>;
  close(): void;
  setQuery(patch: Partial<DeviceFilter>): Promise<void>;
  /** Starts to choose games that are there. */
  startPick(pick: DevicePick): Promise<void>;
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
  tick(games: readonly string[], on: boolean): void;
  /** Every row of the filter, in all its pages; or none. */
  tickAll(on: boolean): void;
  /** The ticked games go on the device, or stop going. */
  take(on: boolean, asked?: Asked): Promise<void>;
  /** What is there stays as it is, or both are to be there. */
  decide(decision: DeviceDecision, asked?: Asked): Promise<void>;
  /** What the panel stored, to say it. */
  /** `asked`: the ticks it was opened with. */
  tookDraft(id: string, done: PickedGames, asked: Ticks): Promise<void>;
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
  pick: 'remove' as DevicePick,
  at: null as RowAt | null,
  ticks: NO_TICKS,
  taking: false,
  taken: null as Taken | null,
  decided: null as Decided | null,
};
const NOTHING_SAID = { taken: null, decided: null };
const NOTHING_TICKED = { ticks: NO_TICKS, ...NOTHING_SAID };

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

/** What was ticked, and of which filter. */
export type Asked = Pick<DevicesState, 'ticks' | 'query'>;

/** The ticked games, as the backend is asked for them. */
export const tickedGames = ({
  ticks: { all, ids },
  query,
}: Asked): DeviceChoiceOf =>
  all
    ? {
        filter: {
          query: { ...query, offset: 0, limit: 0 },
          stamp: all.stamp,
          except: [...ids],
        },
      }
    : { games: [...ids] };

/** The same, of the ones to remove or to bring: they are ticked by their ids
 * there. */
export const gamesThere = ({
  ticks: { all, ids },
  query,
}: Asked): DeviceOutGames =>
  all
    ? { filter: { ...query, offset: 0, limit: 0 }, except: [...ids] }
    : { games: [...ids] };

/** One game, whatever is ticked. */
export const onlyGame = (id: string): Asked => ({
  ticks: { all: null, ids: new Set([id]) },
  query: NO_FILTER,
});

export const useDevicesStore = create<DevicesState>()((set, get) => {
  function show(view: DevicesView) {
    viewSeq += 1;
    const before = get().view;
    set({ view, status: 'ready' });
    if (before && before.looks !== view.looks && get().id !== null)
      refreshSoon(true);
  }

  /** Says something of the games of `asked`, which are no longer ticked. */
  async function choose(
    asked: Asked,
    say: (
      b: Backend,
      id: string,
      which: DeviceChoiceOf & { seen?: DeviceSeen },
    ) => Promise<Partial<Pick<DevicesState, 'taken' | 'decided'>>>,
  ): Promise<void> {
    const { id, taking } = get();
    if (id === null || taking) return;
    set({ taking: true, rowsError: null });
    const rest = () => ticksSince(get().ticks, asked.ticks);
    // One game, while a whole filter is ticked.
    const { ticks, query, rows: before } = get();
    const whole = asked.ticks.all === null ? ticks.all : null;
    const seen = whole && {
      query: { ...query, offset: 0, limit: 0 },
      stamp: whole.stamp,
    };
    let stamp: string | null = null;
    let error: BackendError | null = null;
    try {
      const which = { ...tickedGames(asked), ...(seen && { seen }) };
      const said = await say(await getBackend(), id, which);
      stamp = (said.taken ?? said.decided)?.seen ?? null;
      if (get().id === id) set({ ticks: rest(), ...NOTHING_SAID, ...said });
    } catch (e) {
      error = toBackendError(e);
      // They are not the ones that were ticked.
      if (error.code === 'device-choice-changed' && get().id === id)
        set({ ticks: rest() });
    }
    if (get().id === id) await get().refresh();
    const { rows, ticks: left } = get();
    // Only that game changed what is ticked. If not, it is refused later.
    if (stamp !== null && before && left.all === whole && rows?.stamp === stamp)
      set({ ticks: ticksAfter(left, before, rows) });
    set({ taking: false });
    if (error && get().id === id) set({ rowsError: error });
  }

  /** The first `count` rows of the open table, in the backend's pages. */
  async function fetch(count: number, fresh = false): Promise<void> {
    const { id, query } = get();
    if (id === null) return;
    const mine = (rowsSeq += 1);
    paging = false;
    try {
      const b = await getBackend();
      let all: DeviceRows | null = null;
      let have = 0;
      do {
        const page: DeviceRows = await b.deviceComparison(
          id,
          { ...query, offset: have, limit: Math.min(MOST, count - have) },
          fresh && have === 0,
        );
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
    async open(id, text = '') {
      if (get().id !== id)
        set({
          id,
          rows: null,
          rowsError: null,
          query: text === '' ? NO_FILTER : { ...NO_FILTER, text },
          at: null,
          ...NOTHING_TICKED,
        });
      await fetch(DEVICE_PAGE, true);
    },
    close() {
      rowsSeq += 1;
      if (timer) clearTimeout(timer);
      timer = null;
      set({
        id: null,
        rows: null,
        rowsError: null,
        query: NO_FILTER,
        at: null,
        ...NOTHING_TICKED,
      });
    },
    async setQuery(patch) {
      // Another order has the same games.
      const same = Object.keys(patch).every((k) => k === 'by_size');
      set((s) => ({
        query: { ...s.query, ...patch },
        ...(same ? {} : NOTHING_TICKED),
      }));
      await fetch(DEVICE_PAGE);
    },
    startPick(pick) {
      set({ pick });
      return get().setQuery({
        ...NO_FILTER,
        there: true,
        // What is in the library too has nothing to come for.
        status: pick === 'bring' ? 'only-device' : null,
      });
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
    tick: (games, on) =>
      set((s) => ({ ticks: setTicks(s.ticks, games, on), ...NOTHING_SAID })),
    tickAll: (on) =>
      set((s) => ({
        ticks:
          on && s.rows
            ? tickAll(s.rows, s.query.todo === 'held', s.query.there)
            : NO_TICKS,
        ...NOTHING_SAID,
      })),
    take: (on, asked = get()) =>
      choose(asked, async (b, id, which) => ({
        taken: {
          ...(await b.pickDeviceGames(id, { ...which, take: on })),
          take: on,
        },
      })),
    decide: (decision, asked = get()) =>
      choose(asked, async (b, id, which) => ({
        decided: {
          ...(await b.decideDeviceGames(id, { ...which, decision })),
          decision,
        },
      })),
    async tookDraft(id, done, asked) {
      if (get().id !== id) return;
      set((s) => ({
        ticks: ticksSince(s.ticks, asked),
        ...NOTHING_SAID,
        taken: { ...done, take: true },
      }));
      await refresh();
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
