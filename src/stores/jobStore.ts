/**
 * The fill job as the UI follows it. The backend owns the job (one at a
 * time); this store mirrors it from events and command results, and keeps
 * the job history and the last undo.
 */
import { create } from 'zustand';

import { stageAfter, type FillStage } from '@/components/progress/seatQueue';
import { getBackend, type Backend } from '@/ipc/backend';
import { BackendError, toBackendError } from '@/ipc/errors';
import type {
  DecisionIn,
  ExportFormat,
  FillRequest,
  JobHistoryItem,
  JobProgressEvent,
  JobView,
  AskedId,
  UndoView,
} from '@/ipc/types';

import { leftToSettle } from '@/lib/fillOutcome';

import { sourcesStamp } from './credentialsStore';
import { useLibraryStore } from './libraryStore';

export function isRunning(job: JobView | null): boolean {
  return job?.state === 'gathering' || job?.state === 'applying';
}

/** A fill job an update must wait for: running, or paused with work left
 * (mirrors Rust `job_blocks_update`). */
export function blocksUpdate(job: JobView | null): boolean {
  return isRunning(job) || job?.state === 'paused';
}

/** The last fill asked for, so it can be asked again as it was. */
interface LastFill {
  job: number;
  generation: number;
  request: FillRequest;
  /** The sources and credentials it ran with ({@link sourcesStamp}). */
  stamp: string;
}

/** The sources worth asking again: those that did not answer it all. */
function toAskAgain(job: JobView | null): string[] {
  return (job?.plan?.search.sources ?? [])
    .filter((s) => s.trouble !== undefined || s.answered !== 'all')
    .map((s) => s.source);
}

interface JobStore {
  job: JobView | null;
  progress: JobProgressEvent | null;
  /** Where the scene of the last fill is; it stays once the fill ends. */
  stage: FillStage | null;
  error: BackendError | null;
  history: JobHistoryItem[];
  lastUndo: UndoView | null;
  /** A command is in flight. */
  pending: boolean;
  last: LastFill | null;
  /** The sources the current job asked again (a repeat); empty otherwise. */
  askedAgain: readonly string[];
  /** The check of a repeat that found its sources still down: no job was
   * started. */
  stillDown: {
    job: number;
    sources: AskedId[];
    /** Those of them that reached their daily limit. */
    limited: AskedId[];
    at: number;
  } | null;
  /** A job without anything to write that the user already closed: the
   * wizard starts afresh instead of showing it again. */
  dismissed: number | null;
  /** Subscribes to job events (shared, ref-counted); returns the release. */
  connect(): Promise<() => void>;
  start(generation: number, request: FillRequest): Promise<boolean>;
  /** The last fill again, really asking the sources that had a problem. */
  repeat(): Promise<boolean>;
  /** The images the finished job left waiting for these sources, and only
   * those. The sources are asked first: `false`, and no job, when none of
   * them answers. Nor while something is left to review or to write: the
   * new job would take the place of this one, and lose it. */
  repeatPending(sources: readonly AskedId[]): Promise<boolean>;
  dismiss(job: number): void;
  decide(decisions: DecisionIn[]): Promise<boolean>;
  run(): Promise<boolean>;
  resume(): Promise<boolean>;
  /** «Continuar sin {disco}» (library A.2 D54): the paused location's
   * part is left undone and the job goes on with the next ones. */
  skipLocation(): Promise<boolean>;
  cancel(): Promise<boolean>;
  undoLast(generation: number): Promise<boolean>;
  loadHistory(): Promise<void>;
  exportReport(format: ExportFormat): Promise<string | null>;
  clearError(): void;
  reset(): void;
}

const initial = {
  job: null,
  progress: null,
  stage: null,
  error: null,
  history: [],
  lastUndo: null,
  pending: false,
  last: null,
  askedAgain: [],
  stillDown: null,
  dismissed: null,
};

const ENDED: readonly JobView['state'][] = ['done', 'cancelled', 'failed'];

interface Shared {
  backend: Backend;
  refs: number;
  ready: Promise<() => void>;
}
let shared: Shared | null = null;

/** Bumped by every `changed` event: a command result older than an event is dropped. */
let events = 0;

export const useJobStore = create<JobStore>()((set, get) => {
  function accept(view: JobView) {
    const cur = get().job;
    if (cur && view.id < cur.id) return;
    set({ job: view, progress: isRunning(view) ? get().progress : null });
  }
  function onChanged(view: JobView) {
    events += 1;
    const before = get().job;
    accept(view);
    if (
      view.state === 'done' &&
      before?.id === view.id &&
      before.state !== 'done'
    )
      refreshWritten(view);
    // What it wrote may have replaced covers the frontend does not see.
    if (ENDED.includes(view.state) && before?.state !== view.state)
      void useLibraryStore.getState().recountMisplaced();
  }
  /** A job that ran on an older generation (the view was refreshed while
   * it was paused) wrote art the open view has not seen: its locations
   * are read again (library A.2 R16, F10). */
  function refreshWritten(view: JobView) {
    const lib = useLibraryStore.getState();
    const open = lib.view;
    if (!open?.library || open.generation === view.generation) return;
    for (const id of view.locations_written) {
      const loc = open.locations.find((l) => l.id === id);
      if (loc?.state === 'online') void lib.refreshLocation(id);
    }
  }
  function jobId(job: JobView | null): number {
    if (!job) throw new BackendError('no-job');
    return job.id;
  }
  async function act(
    f: (b: Backend, job: JobView | null) => Promise<JobView>,
  ): Promise<boolean> {
    const seen = events;
    set({ pending: true, error: null });
    try {
      const b = await getBackend();
      const view = await f(b, get().job);
      if (events === seen || get().job?.id !== view.id) accept(view);
      return true;
    } catch (e) {
      set({ error: toBackendError(e) });
      return false;
    } finally {
      set({ pending: false });
    }
  }
  async function begin(
    generation: number,
    request: FillRequest,
    askedAgain: readonly string[],
  ): Promise<boolean> {
    const stamp = sourcesStamp();
    const before = get().askedAgain;
    set({
      progress: null,
      stage: null,
      lastUndo: null,
      askedAgain,
      stillDown: null,
    });
    const ok = await act(async (b) => {
      const view = await b.startFill(generation, request);
      set({ last: { job: view.id, generation, request, stamp } });
      return view;
    });
    // Refused: the job on screen is still the one from before.
    if (!ok) set({ askedAgain: before });
    return ok;
  }
  return {
    ...initial,
    async connect() {
      const b = await getBackend();
      // One shared subscription however many holders (App and the library
      // screen) connect: events are handled once and survive either leaving.
      if (!shared || shared.backend !== b) {
        const sub: Shared = {
          backend: b,
          refs: 0,
          ready: Promise.all([
            b.onJobProgress((p) => {
              const cur = get().job;
              if (!cur || p.job === cur.id)
                set({ progress: p, stage: stageAfter(get().stage, p) });
            }),
            b.onJobChanged(onChanged),
            b.onEntriesUpdated((u) =>
              useLibraryStore
                .getState()
                .applyArtUpdates(u.generation, u.entries),
            ),
          ]).then((offs) => () => offs.forEach((off) => off())),
        };
        sub.ready.catch(() => {
          if (shared === sub) shared = null;
        });
        shared = sub;
      }
      const sub = shared;
      sub.refs += 1;
      let released = false;
      const release = () => {
        if (released) return;
        released = true;
        sub.refs -= 1;
        if (sub.refs > 0) return;
        if (shared === sub) shared = null;
        void sub.ready.then(
          (off) => off(),
          () => undefined,
        );
      };
      try {
        await sub.ready;
        const job = await b.fillJob();
        if (job) accept(job);
      } catch (e) {
        release();
        throw e;
      }
      return release;
    },
    start: (generation, request) => begin(generation, request, []),
    async repeat() {
      const { last, job } = get();
      if (!last) return false;
      const again = toAskAgain(job);
      // What was pending in an older job is all this one looked for.
      const pending = last.request.pending && {
        pending: { job: last.job, sources: [] },
      };
      return begin(
        last.generation,
        { ...last.request, refresh_sources: again, ...pending },
        again,
      );
    },
    async repeatPending(sources) {
      const { last, job } = get();
      if (!last || job?.id !== last.job || leftToSettle(job) > 0) return false;
      set({ pending: true, error: null, stillDown: null });
      let up: AskedId[];
      try {
        const b = await getBackend();
        const answers = await b.checkFillSources(job.id, [...sources]);
        up = answers.filter((a) => a.answers).map((a) => a.source);
        if (up.length === 0) {
          const at = Math.max(0, ...answers.map((a) => a.asked_at));
          const limited = answers
            .filter((a) => a.trouble === 'exhausted')
            .map((a) => a.source);
          set({
            stillDown: { job: job.id, sources: [...sources], limited, at },
          });
          return false;
        }
      } catch (e) {
        set({ error: toBackendError(e) });
        return false;
      } finally {
        set({ pending: false });
      }
      return begin(
        last.generation,
        {
          ...last.request,
          refresh_sources: up,
          pending: { job: job.id, sources: up },
        },
        up,
      );
    },
    dismiss: (dismissed) => set({ dismissed }),
    decide: (decisions) => act((b, job) => b.decideFill(jobId(job), decisions)),
    run: () => act((b, job) => b.runFill(jobId(job))),
    resume: () => act((b, job) => b.resumeFill(jobId(job))),
    skipLocation: () => act((b, job) => b.skipFillLocation(jobId(job))),
    cancel: () => act((b, job) => b.cancelFill(jobId(job))),
    async undoLast(generation) {
      set({ pending: true, error: null });
      try {
        const b = await getBackend();
        const undo = await b.undoLastJob(generation);
        useLibraryStore.getState().applyArtUpdates(generation, undo.entries);
        const history = await b.jobHistory();
        set({ lastUndo: undo, history });
        // A move of pictures: their folder is the old one again.
        if (history.find((h) => h.job === undo.job)?.kind === 'covers')
          useLibraryStore
            .getState()
            .applyArtPlaces(generation, await b.refreshArtPlaces(generation));
        else void useLibraryStore.getState().recountMisplaced(true);
        return true;
      } catch (e) {
        set({ error: toBackendError(e) });
        return false;
      } finally {
        set({ pending: false });
      }
    },
    async loadHistory() {
      try {
        const b = await getBackend();
        set({ history: await b.jobHistory() });
      } catch (e) {
        set({ error: toBackendError(e) });
      }
    },
    async exportReport(format) {
      const job = get().job;
      if (!job) return null;
      try {
        const b = await getBackend();
        return await b.exportJobReport(job.id, format);
      } catch (e) {
        set({ error: toBackendError(e) });
        return null;
      }
    },
    clearError: () => set({ error: null }),
    reset: () => set(initial),
  };
});
