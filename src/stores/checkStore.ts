/**
 * «Comprobar la biblioteca» (tanda D §8.3): the dialog, the one check
 * that runs, and a counter that moves when one ends, so an open sheet
 * reads its integrity again. Rust owns the task; its events come through
 * `LibraryCheckEvents`.
 */
import { create } from 'zustand';

import { getBackend } from '@/ipc/backend';
import type {
  CheckDoneEvent,
  CheckPhase,
  CheckProgressEvent,
  CheckScope,
} from '@/ipc/libraryDTypes';

export interface CheckOptions {
  integrity: boolean;
  ra: boolean;
  downloadDats: boolean;
}

export interface RunningCheck {
  task: number;
  done: number;
  /** 0 until the first progress event says how many. */
  total: number;
  phase: CheckPhase | null;
  cancelling: boolean;
}

interface CheckState {
  /** The dialog, for these games (`null`: the whole library). */
  dialog: { ids: readonly string[] | null } | null;
  running: RunningCheck | null;
  /** What the last check was asked for, so its end says the right thing.
   * Set before Rust answers: a short check can end first. */
  asked: { scope: CheckScope; opts: CheckOptions } | null;
  /** Moves every time what a check stores may have changed. */
  rev: number;
  open(ids?: readonly string[]): void;
  close(): void;
  /** Starts a check; rejects with Rust's reason (`busy`, …). */
  start(scope: CheckScope, opts: CheckOptions): Promise<void>;
  cancel(): Promise<void>;
  onProgress(e: CheckProgressEvent): void;
  onDone(e: CheckDoneEvent): void;
  /** The pass over achievements after a scan ended. */
  onAchievements(): void;
}

/** The last task that ended: its late events are ignored (task numbers
 * only grow). */
let ended = 0;

const INITIAL = {
  dialog: null,
  running: null,
  asked: null,
  rev: 0,
} satisfies Partial<CheckState>;

export const useCheckStore = create<CheckState>()((set, get) => ({
  ...INITIAL,
  open: (ids) => set({ dialog: { ids: ids ?? null } }),
  close: () => set({ dialog: null }),
  async start(scope, opts) {
    const before = get().asked;
    set({ asked: { scope, opts } });
    let task: number;
    try {
      ({ task } = await (
        await getBackend()
      ).startLibraryCheck(scope, opts.integrity, opts.ra, opts.downloadDats));
    } catch (e) {
      // Refused: the one that runs keeps its own.
      set({ asked: before });
      throw e;
    }
    // A short check can end, or move on, before this answer arrives.
    if (task <= ended || get().running?.task === task) return;
    set({
      running: { task, done: 0, total: 0, phase: null, cancelling: false },
    });
  },
  async cancel() {
    const { running } = get();
    if (!running) return;
    set({ running: { ...running, cancelling: true } });
    await (await getBackend()).cancelLibraryCheck(running.task);
  },
  onProgress(e) {
    if (e.task <= ended) return;
    set((s) => ({
      running: {
        task: e.task,
        done: e.done,
        total: e.total,
        phase: e.phase,
        cancelling: s.running?.task === e.task && s.running.cancelling,
      },
    }));
  },
  onDone(e) {
    ended = Math.max(ended, e.task);
    set((s) => ({
      rev: s.rev + 1,
      running: s.running && s.running.task > e.task ? s.running : null,
    }));
  },
  onAchievements: () => set((s) => ({ rev: s.rev + 1 })),
}));

/** Back to nothing running (tests). */
export function resetCheckStore(): void {
  ended = 0;
  useCheckStore.setState(INITIAL);
}
