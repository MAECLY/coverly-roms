/**
 * The table of all the devices (devices spec §9.3): what it is filtered by,
 * the rows that were asked for, and where it was left. Only the latest
 * answer counts, and the pages are all of one table.
 */
import { create } from 'zustand';

import { getBackend } from '@/ipc/backend';
import { toBackendError, type BackendError } from '@/ipc/errors';
import type { OverviewLine, OverviewPage, OverviewQuery } from '@/ipc/types';

export const OVERVIEW_PAGE = 200;
/** The most rows the backend gives at once. */
const MOST = 500;
/** Times that a table that changes meanwhile is asked for from the start. */
const TRIES = 3;

export const ALL_LINES: OverviewQuery = { system: null, text: '', only: 'all' };

/** A cell: -1 is the row of the heads, and the column of the names. */
export interface CellAt {
  row: number;
  column: number;
}

interface AllDevicesState {
  page: OverviewPage | null;
  error: BackendError | null;
  query: OverviewQuery;
  /** What `page` is of: after one that failed, not what is asked for now. */
  pageOf: OverviewQuery | null;
  at: CellAt;
  /** How far it was scrolled, to go back to it. */
  scroll: { top: number; left: number };
  /** A device was opened from the table: the keys go on there. */
  left: boolean;
  /** Goes up when the filters are taken off: what is half typed goes too. */
  cleared: number;
  setQuery(patch: Partial<OverviewQuery>): Promise<void>;
  clear(): Promise<void>;
  /** The same rows, as they are now. */
  refresh(): Promise<void>;
  /** The next page. */
  more(): Promise<void>;
  setAt(at: CellAt): void;
  reset(): void;
}

const START = { at: { row: 0, column: -1 }, scroll: { top: 0, left: 0 } };
const INITIAL = {
  page: null as OverviewPage | null,
  error: null as BackendError | null,
  query: ALL_LINES,
  pageOf: null as OverviewQuery | null,
  cleared: 0,
  left: false,
  ...START,
};

let seq = 0;
/** Rows are being asked for: the next page waits for them. */
let paging = false;

const same = (a: OverviewLine, b: OverviewLine) =>
  a.game === b.game && a.device_game === b.device_game;

export const useAllDevicesStore = create<AllDevicesState>()((set, get) => {
  /** The first `count` rows, in the backend's pages and of one table. */
  async function fetch(count: number, keepAt = true): Promise<void> {
    const mine = (seq += 1);
    paging = true;
    try {
      const b = await getBackend();
      let all: OverviewPage | null = null as OverviewPage | null;
      for (let tries = 0; ;) {
        const have: number = all?.rows.length ?? 0;
        const next: OverviewPage = await b.devicesOverview(
          get().query,
          have,
          Math.min(MOST, count - have),
          all?.token ?? null,
        );
        if (mine !== seq) return;
        if (all && next.token !== all.token) {
          // Of another table. What there is goes alone if it keeps changing.
          if ((tries += 1) >= TRIES) break;
          all = null;
          continue;
        }
        all = { ...next, rows: [...(all?.rows ?? []), ...next.rows] };
        if (
          next.rows.length === 0 ||
          all.rows.length >= Math.min(count, all.total)
        )
          break;
      }
      // Its device was forgotten.
      const { only } = get().query;
      if (
        typeof only === 'object' &&
        !all.devices.some((d) => d.id === only.in)
      )
        return void (await get().setQuery({ only: 'all' }));
      // The same game, wherever it went.
      const { page: before, at } = get();
      const was = keepAt ? before?.rows[at.row] : undefined;
      const row = was ? all.rows.findIndex((r) => same(r, was)) : at.row;
      set({
        page: all,
        pageOf: get().query,
        error: null,
        at: row >= 0 && row !== at.row ? { ...at, row } : at,
      });
    } catch (e) {
      if (mine === seq) set({ error: toBackendError(e) });
    } finally {
      if (mine === seq) paging = false;
    }
  }

  return {
    ...INITIAL,
    async setQuery(patch) {
      // They are other rows: it starts from the first one.
      set((s) => ({ query: { ...s.query, ...patch }, ...START }));
      await fetch(OVERVIEW_PAGE, false);
    },
    clear() {
      set((s) => ({ cleared: s.cleared + 1 }));
      return get().setQuery(ALL_LINES);
    },
    refresh: () => fetch(Math.max(OVERVIEW_PAGE, get().page?.rows.length ?? 0)),
    async more() {
      const { page, pageOf, query } = get();
      if (paging || !page || pageOf !== query) return;
      if (page.rows.length >= page.total) return;
      const mine = seq;
      paging = true;
      try {
        const next = await (
          await getBackend()
        ).devicesOverview(query, page.rows.length, OVERVIEW_PAGE, page.token);
        if (mine !== seq) return;
        if (next.token !== page.token)
          await fetch(page.rows.length + OVERVIEW_PAGE);
        else
          set({
            page: { ...next, rows: [...page.rows, ...next.rows] },
            error: null,
          });
      } catch (e) {
        if (mine === seq) set({ error: toBackendError(e) });
      } finally {
        if (mine === seq) paging = false;
      }
    },
    setAt: (at) => set({ at }),
    reset() {
      seq += 1;
      paging = false;
      set(INITIAL);
    },
  };
});
