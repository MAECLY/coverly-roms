/**
 * The jobs «Almacenamiento» starts (moves and files set aside): one at a
 * time, followed from any screen. They run as organise jobs, so their
 * progress, pause, resume and undo are the organise ones.
 */
import { create } from 'zustand';

import { getBackend, type Backend } from '@/ipc/backend';
import { toBackendError, type BackendError } from '@/ipc/errors';
import type {
  JobHistoryItem,
  MovePreview,
  OrganizeJobView,
  OrganizeReport,
} from '@/ipc/types';

import { useNavStore } from './navStore';
import { useStorageStore } from './storageStore';

export interface StorageJob {
  kind: 'move' | 'reclaim';
  /** Where the games go (`move`). */
  to: string;
  /** Titles by plan item; empty for a job resumed from the history. */
  names: ReadonlyMap<number, string>;
  /** How many suggestions were asked for (`reclaim`). */
  asked?: number;
}

export type StorageJobStatus =
  | 'idle'
  | 'running'
  | 'paused'
  | 'done'
  | 'cancelled'
  | 'failed'
  | 'undoing'
  | 'undone';

interface StorageJobState {
  /** The games «Mover a…» is open for; null when it is closed. */
  moving: { games: readonly string[]; to: string | null } | null;
  job: StorageJob | null;
  /** The journal to resume or undo. */
  id: string | null;
  status: StorageJobStatus;
  counts: { done: number; total: number } | null;
  report: OrganizeReport | null;
  error: BackendError | null;
  stopping: boolean;
  /** The job goes on without its dialog. */
  hidden: boolean;
  /** Files an undo left where they were. */
  left: number;
  openMove(games: readonly string[], to?: string): void;
  closeMove(): void;
  move(preview: MovePreview, to: string): Promise<boolean>;
  reclaim(ids: string[], trash: boolean): Promise<boolean>;
  resume(from?: JobHistoryItem): Promise<void>;
  stop(): Promise<void>;
  undo(): Promise<void>;
  setHidden(hidden: boolean): void;
  /** Forgets an ended job. */
  close(): void;
}

const INITIAL = {
  moving: null as StorageJobState['moving'],
  job: null as StorageJob | null,
  id: null as string | null,
  status: 'idle' as StorageJobStatus,
  counts: null as StorageJobState['counts'],
  report: null as OrganizeReport | null,
  error: null as BackendError | null,
  stopping: false,
  hidden: false,
  left: 0,
};

let unlisten: (() => void) | null = null;
/** The job being started has already ended. */
let ended = false;

/** Sizes, places and the open library are out of date. */
function refresh(): void {
  const storage = useStorageStore.getState();
  storage.markChanged();
  void storage.load();
  if (useNavStore.getState().screen === 'main') void storage.leave();
}

export const useStorageJobStore = create<StorageJobState>()((set, get) => {
  function unfollow() {
    unlisten?.();
    unlisten = null;
  }

  /** The job as its last event says it is. */
  function accept(v: OrganizeJobView) {
    if (v.state === 'applying') return;
    ended = true;
    unfollow();
    set({
      id: v.report?.job ?? v.job ?? get().id,
      status: v.state,
      report: v.report,
      error: v.error ? toBackendError(v.error) : null,
      stopping: false,
      counts: null,
      hidden: false,
    });
    refresh();
  }

  /** Starts `run` and follows it; false: it was refused, nothing ran. */
  async function start(
    job: StorageJob,
    run: (b: Backend) => Promise<OrganizeJobView>,
  ): Promise<boolean> {
    const before = get();
    if (before.status === 'running' || before.status === 'undoing')
      return false;
    set({ error: null });
    try {
      const b = await getBackend();
      unfollow();
      const offs = await Promise.all([
        // Before the call: a short job may end before it answers.
        b.onOrganizeChanged(accept),
        b.onOrganizeProgress((p) => {
          if (p.phase === 'apply')
            set({ counts: { done: p.done, total: p.total } });
        }),
      ]);
      unlisten = () => offs.forEach((off) => off());
      // Shown as running once it is accepted: a refusal keeps the dialog
      // it was asked from.
      ended = false;
      set({ job, counts: null });
      await run(b);
      set({
        moving: null,
        ...(!ended && {
          status: 'running' as const,
          report: null,
          stopping: false,
          left: 0,
        }),
      });
      return true;
    } catch (e) {
      unfollow();
      // Asked from the strip, a refusal is told in the dialog.
      set({
        job: before.job,
        error: toBackendError(e),
        ...(before.status === 'paused' && { hidden: false }),
      });
      return false;
    }
  }

  return {
    ...INITIAL,
    openMove(games, to) {
      if (games.length === 0) return;
      const { status } = get();
      // One at a time: the running one is shown instead.
      if (status === 'running' || status === 'undoing') set({ hidden: false });
      else set({ ...INITIAL, moving: { games: [...games], to: to ?? null } });
    },
    closeMove: () => set({ moving: null, error: null }),
    move: (preview, to) => {
      const titles = new Map(
        useStorageStore.getState().view?.games.map((g) => [g.id, g.title]),
      );
      const units = preview.legs.flatMap((l) => l.games);
      return start(
        {
          kind: 'move',
          to,
          names: new Map(
            units.map((u) => [u.item, titles.get(u.game_id) ?? u.from_rel]),
          ),
        },
        (b) =>
          b.applyMove(
            preview.plan_id,
            // What the preview showed is what is confirmed (S14).
            preview.large && {
              bytes: preview.large.bytes,
              items: preview.large.huge.map((h) => h.item),
            },
          ),
      ).then((ok) => {
        if (ok) useStorageStore.getState().clearPicked();
        return ok;
      });
    },
    // Its items are named by their files: the backend leaves out what
    // changed since the scan, so their numbers are its own.
    reclaim: (ids, trash) =>
      start(
        { kind: 'reclaim', to: '', names: new Map(), asked: ids.length },
        (b) => b.applyReclaim(ids, trash),
      ),
    async resume(from) {
      const id = from?.job ?? get().id;
      const job: StorageJob | null = from
        ? from.reclaimed === undefined
          ? { kind: 'move', to: from.moved?.to ?? '', names: new Map() }
          : { kind: 'reclaim', to: '', names: new Map() }
        : get().job;
      if (!id || !job) return;
      // From the history, it is shown paused until it goes on.
      if (from) set({ ...INITIAL, id, job, status: 'paused' });
      await start(job, (b) => b.organizeResume(id));
    },
    async stop() {
      set({ stopping: true });
      try {
        await (await getBackend()).organizeCancelApply();
      } catch (e) {
        set({ stopping: false, error: toBackendError(e) });
      }
    },
    async undo() {
      const { id, status } = get();
      if (!id || status === 'running' || status === 'undoing') return;
      set({ status: 'undoing', error: null });
      try {
        const { report } = await (await getBackend()).organizeUndo(id, false);
        set({
          status: 'undone',
          left: report.reduce(
            (n, r) => n + r.skipped_modified.length + r.skipped_occupied.length,
            0,
          ),
        });
      } catch (e) {
        set({ status, error: toBackendError(e) });
      }
      refresh();
    },
    setHidden: (hidden) => set({ hidden }),
    close() {
      const { status } = get();
      if (status === 'running' || status === 'undoing') return;
      set({ ...INITIAL });
    },
  };
});

export function resetStorageJobStore(): void {
  unlisten?.();
  unlisten = null;
  useStorageJobStore.setState({ ...INITIAL });
}
