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
  cancelling: boolean;
}

interface CheckState {
  /** The dialog, for these games (`null`: the whole library). */
  dialog: { ids: readonly string[] | null } | null;
  running: RunningCheck | null;
  /** Moves every time a check ends. */
  rev: number;
  open(ids?: readonly string[]): void;
  close(): void;
  /** Starts a check; rejects with Rust's reason (`busy`, …). */
  start(scope: CheckScope, opts: CheckOptions): Promise<void>;
  cancel(): Promise<void>;
  onProgress(e: CheckProgressEvent): void;
  onDone(e: CheckDoneEvent): void;
}

/** The last task that ended: its late events are ignored (task numbers
 * only grow). */
let ended = 0;

const INITIAL = {
  dialog: null,
  running: null,
  rev: 0,
} satisfies Partial<CheckState>;

export const useCheckStore = create<CheckState>()((set, get) => ({
  ...INITIAL,
  open: (ids) => set({ dialog: { ids: ids ?? null } }),
  close: () => set({ dialog: null }),
  async start(scope, opts) {
    const { task } = await (
      await getBackend()
    ).startLibraryCheck(scope, opts.integrity, opts.ra, opts.downloadDats);
    // A short check can end, or move on, before this answer arrives.
    if (task <= ended || get().running?.task === task) return;
    set({ running: { task, done: 0, total: 0, cancelling: false } });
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
}));

/** Back to nothing running (tests). */
export function resetCheckStore(): void {
  ended = 0;
  useCheckStore.setState(INITIAL);
}
