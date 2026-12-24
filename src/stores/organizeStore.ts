/**
 * The organise proposal and its apply, as the organise screen follows them.
 * The backend keeps every dry run; this store keeps the request, the user's
 * decisions and the latest plan, and sends back only `plan_id` + decisions.
 * A `seq` counter drops plan answers that a newer request superseded.
 */
import { create } from 'zustand';

import { getBackend, type Backend } from '@/ipc/backend';
import { toBackendError, type BackendError } from '@/ipc/errors';
import type {
  DropRest,
  EmulatorChoice,
  LargeTransferDetail,
  OrganizeDecision,
  OrganizeJobView,
  OrganizePlan,
  OrganizePlanView,
  OrganizeProgressEvent,
  OrganizeRequest,
  OrganizeUndoView,
  RuleLeg,
} from '@/ipc/types';
import {
  acceptedBytes,
  asksRest,
  roomForItem,
  stillMoves,
} from '@/lib/largeTransfer';
import { itemKey } from '@/lib/organize';

import { useLibraryStore } from './libraryStore';
import { useNavStore, type OrganizeLaunch } from './navStore';

/** What the last "scan again" found, by file (see `itemKey`). */
export interface OrganizeRefresh {
  /** Keys of the files that were not in the previous plan. */
  added: string[];
  /** Files of the previous plan that are no longer in the folder. */
  gone: number;
  /** Decisions carried over to the new plan. */
  kept: number;
  /** Decisions dropped because their file is gone. */
  dropped: number;
}

/** An answer to one huge item (adjustments D16): «Sí», «Sí a todo», «No». */
export type HugeAnswer = 'yes' | 'all' | 'no';

export type OrganizeStatus =
  'idle' | 'planning' | 'ready' | 'applying' | 'done' | 'paused' | 'error';

interface OrganizeState {
  status: OrganizeStatus;
  source: string | null;
  request: OrganizeRequest | null;
  planId: number | null;
  plan: OrganizePlan | null;
  /** The user's answers by item id; every re-plan sends all of them. */
  decisions: Record<number, OrganizeDecision>;
  progress: OrganizeProgressEvent | null;
  job: OrganizeJobView | null;
  undo: OrganizeUndoView | null;
  error: BackendError | null;
  /** Applies that were refused or could not start: each one brings its
   * `error` into view, also when it is the same again. */
  applyErrors: number;
  /** Organising the loose files of a library: its layout and target stay. */
  locked: boolean;
  /** An import into the library (library spec D23, §8.4): copy by
   * default, and while copying the duplicates stay «already in the
   * library». */
  importing: NonNullable<OrganizeLaunch['import']> | null;
  /** Dropped files under another folder, left out of this import. */
  dropRest: DropRest | null;
  /** What the library's rules keep for other locations (S25). */
  ruleLegs: readonly RuleLeg[];
  /** The change summary of the last refresh; cleared by any other edit. */
  lastRefresh: OrganizeRefresh | null;
  /** The plan in flight is a refresh (the button shows it is busy). */
  refreshing: boolean;
  /** The plan-read settings when Settings was opened from this screen
   * (`organizeStamp`); null when not stamped or once a newer plan starts. */
  settingsStamp: string | null;
  /** The backend refused the apply until its size is confirmed (spec
   * D23): the decided plan's numbers, shown in the dialog. */
  pendingLarge: LargeTransferDetail | null;
  /** The huge item of `pendingLarge` being asked (adjustments D16);
   * `huge.length` once every one is answered (the aggregate question for
   * `rest` may follow, D16b). */
  hugeCursor: number;
  /** Ids of the huge items answered «Sí» in this sequence. */
  hugeAccepted: number[];
  /** Ids of the items answered «No» since the plan on screen was made:
   * sent as `decline` decisions, kept if the backend asks again. */
  hugeDeclined: number[];
  /** An apply call of the plan on screen has not answered yet (the
   * backend re-plans first): the apply button shows it is busy. */
  submitting: boolean;
  start(source: string, launch?: OrganizeLaunch): Promise<void>;
  setOption(patch: Partial<OrganizeRequest>): Promise<void>;
  /** The same folder into location `root`: before the import, keeping
   * what was decided; after it, as a new one (storage spec S25). */
  importInto(
    root: { id: string; path: string },
    rules?: 'ignore' | 'only',
  ): Promise<void>;
  /** The emulator `system` is laid out for in this run (mods spec D16):
   * `null` takes the layout's default and sends nothing. Kept in the
   * request for the session only, never in settings (Q14). */
  setEmulator(system: string, choice: EmulatorChoice | null): Promise<void>;
  decide(
    itemIds: number[],
    choice: 'leave' | { system: string },
  ): Promise<void>;
  /** Reads the folder again (files added or removed), keeping decisions
   * by file. No-op while a plan runs or once an apply started. */
  refresh(): Promise<void>;
  apply(): Promise<void>;
  /** Applies again with the size the dialog showed; one call however
   * often it is clicked. No-op without a pending confirmation. */
  confirmApply(bytes: number): Promise<void>;
  /** Answers the huge item being asked. Once the last one is answered
   * (or on «Sí a todo») the apply goes out with the declined items and
   * the confirmed numbers, unless the rest still has to be asked.
   * Resolves `'nothing'` when every item was declined and nothing else
   * would move (no apply call is made). */
  answerHuge(answer: HugeAnswer): Promise<'nothing' | void>;
  /** Closes the size confirmation without applying. */
  dismissLarge(): void;
  /** False when the backend refused or failed the cancel request. */
  cancel(): Promise<boolean>;
  resume(): Promise<void>;
  /** Resumes an interrupted job of the history (no plan on screen);
   * `source` is the folder the screen shows for it (the journal root). */
  resumeJob(job: string, source: string): Promise<void>;
  undoJob(includeLater?: boolean): Promise<void>;
  openResult(): Promise<void>;
  /** Show a pile or library copy in the file manager; a refusal
   * (`outside-library`, `not-found`) lands in `error`, the status stays. */
  reveal(path: string): Promise<void>;
  reset(): void;
}

const initial = {
  status: 'idle' as OrganizeStatus,
  source: null,
  request: null,
  planId: null,
  plan: null,
  decisions: {},
  progress: null,
  job: null,
  undo: null,
  error: null,
  applyErrors: 0,
  locked: false,
  importing: null as NonNullable<OrganizeLaunch['import']> | null,
  dropRest: null as DropRest | null,
  ruleLegs: [] as readonly RuleLeg[],
  lastRefresh: null,
  refreshing: false,
  settingsStamp: null as string | null,
  pendingLarge: null as LargeTransferDetail | null,
  hugeCursor: 0,
  hugeAccepted: [] as number[],
  hugeDeclined: [] as number[],
  submitting: false,
};

/** Bumped by every plan request (and by cancel/reset): older answers are dropped. */
let seq = 0;
/** Highest plan id seen in progress events of `seenOn` (ids restart with a backend). */
let maxSeenPlan = 0;
let seenOn: Backend | null = null;
/** Plan id of the dry run in flight, once its progress named it. */
let planning: number | null = null;
/** Plan id the running apply reports progress under (null: not known yet). */
let applyPlan: number | null = null;
/** Bumped by every `organize-changed` event: an older command result is dropped. */
let jobEvents = 0;
/** The request and decisions the shown plan was made with (restored by cancel). */
let shownWith: {
  request: OrganizeRequest;
  decisions: Record<number, OrganizeDecision>;
} | null = null;
/** The stamp of the shown plan while a newer dry run is in flight (restored
 * by cancel or a failure: the shown plan still read those settings). */
let stampOfShown: string | null = null;
/** A job of the history being resumed: its events are ours. */
let ownJob: string | null = null;
/** A confirmed apply is in flight: a second confirm sends nothing. */
let confirming = false;
/** Apply/resume event subscription. */
let following: Promise<() => void> | null = null;

function unfollow() {
  const f = following;
  following = null;
  void f?.then(
    (off) => off(),
    () => undefined,
  );
}

export const useOrganizeStore = create<OrganizeState>()((set, get) => {
  /** Supersedes the dry run in flight; the answer counts while `mine === seq`. */
  function startPlanning(refreshing = false): {
    mine: number;
    previous: number | null;
  } {
    const previous = planning;
    const mine = (seq += 1);
    planning = null;
    // This dry run reads the settings as they are now, so the stamp of the
    // shown plan no longer applies. One taken while it runs (Settings opened
    // mid-scan) is what it read, and stays when it is shown.
    stampOfShown = get().settingsStamp ?? stampOfShown;
    set({
      status: 'planning',
      progress: null,
      error: null,
      refreshing,
      settingsStamp: null,
      pendingLarge: null,
      hugeCursor: 0,
      hugeAccepted: [],
      hugeDeclined: [],
    });
    return { mine, previous };
  }

  async function backendFor(previous: number | null): Promise<Backend> {
    const b = await getBackend();
    if (seenOn !== b) {
      seenOn = b;
      maxSeenPlan = 0;
    }
    // A superseded dry run is no longer wanted.
    if (previous !== null)
      void b.organizeCancel(previous).catch(() => undefined);
    return b;
  }

  /** One `organize_plan` call, following its progress while it is ours. */
  async function dryRun(
    b: Backend,
    request: OrganizeRequest,
    decisions: OrganizeDecision[],
    mine: number,
  ): Promise<OrganizePlanView> {
    // Every dry run started before this one has an id <= floor.
    const floor = maxSeenPlan;
    const off = await b.onOrganizeProgress((p) => {
      // Apply-time phases belong to a job, never to a dry run.
      if (p.phase === 'apply' || p.phase === 'extract') return;
      maxSeenPlan = Math.max(maxSeenPlan, p.plan_id);
      if (mine !== seq || p.plan_id <= floor || p.plan_id < maxSeenPlan) return;
      planning = p.plan_id;
      set({ progress: p });
    });
    try {
      return await b.organizePlan(request, decisions);
    } finally {
      off();
    }
  }

  function shown(
    view: OrganizePlanView,
    request: OrganizeRequest,
    decisions: Record<number, OrganizeDecision>,
    lastRefresh: OrganizeRefresh | null = null,
  ) {
    planning = null;
    shownWith = { request, decisions };
    stampOfShown = null;
    set({
      status: 'ready',
      planId: view.plan_id,
      plan: view.plan,
      decisions,
      progress: null,
      lastRefresh,
      refreshing: false,
      dropRest: view.drop_rest ?? null,
      ruleLegs: view.rule_legs ?? [],
    });
  }

  /** Puts back the stamp of the plan still on screen (cancel, failure). */
  function keepShownStamp() {
    if (get().settingsStamp === null && stampOfShown !== null)
      set({ settingsStamp: stampOfShown });
    stampOfShown = null;
  }

  function failed(e: unknown, mine: number) {
    if (mine !== seq) return;
    planning = null;
    keepShownStamp();
    set({
      status: 'error',
      error: toBackendError(e),
      progress: null,
      refreshing: false,
    });
  }

  async function plan(): Promise<void> {
    const { request, decisions } = get();
    if (!request) return;
    const { mine, previous } = startPlanning();
    try {
      const b = await backendFor(previous);
      const view = await dryRun(b, request, Object.values(decisions), mine);
      if (mine !== seq) return;
      shown(view, request, decisions);
    } catch (e) {
      failed(e, mine);
    }
  }

  /** Scan again: decisions travel by file, since ids are positions. */
  async function refresh(): Promise<void> {
    const { request, plan: before, decisions, status } = get();
    if (!request || !editable() || status === 'planning') return;
    const byId = new Map(before?.items.map((i) => [i.id, i]) ?? []);
    const carried = new Map<string, OrganizeDecision>();
    for (const d of Object.values(decisions)) {
      const item = byId.get(d.item);
      if (item) carried.set(itemKey(item), d);
    }
    set({ lastRefresh: null });
    const { mine, previous } = startPlanning(true);
    try {
      const b = await backendFor(previous);
      // `rescan` goes with this call only: the kept request never has it.
      let view = await dryRun(b, { ...request, rescan: true }, [], mine);
      if (mine !== seq) return;
      const remapped: Record<number, OrganizeDecision> = {};
      for (const item of view.plan.items) {
        const d = carried.get(itemKey(item));
        if (d) remapped[item.id] = { ...d, item: item.id };
      }
      const kept = Object.keys(remapped).length;
      // Reuses the scan just made: no file is read again.
      if (kept > 0) {
        view = await dryRun(b, request, Object.values(remapped), mine);
        if (mine !== seq) return;
      }
      const oldKeys = new Set(before?.items.map(itemKey) ?? []);
      const newKeys = new Set(view.plan.items.map(itemKey));
      shown(view, request, remapped, {
        added: before ? [...newKeys].filter((k) => !oldKeys.has(k)) : [],
        gone: [...oldKeys].filter((k) => !newKeys.has(k)).length,
        kept,
        dropped: carried.size - kept,
      });
    } catch (e) {
      failed(e, mine);
    }
  }

  function accept(view: OrganizeJobView) {
    const cur = get().job;
    const ours =
      (applyPlan !== null && view.plan_id === applyPlan) ||
      (cur?.job != null && view.job === cur.job) ||
      (ownJob !== null && view.job === ownJob);
    if (!ours) return;
    applyPlan = view.plan_id;
    const status: OrganizeStatus =
      view.state === 'applying'
        ? 'applying'
        : view.state === 'paused'
          ? 'paused'
          : view.state === 'failed'
            ? 'error'
            : 'done';
    set({
      job: view,
      status,
      progress: status === 'applying' ? get().progress : null,
      error:
        view.state === 'failed' && view.error
          ? toBackendError(view.error)
          : null,
    });
    if (status !== 'applying') unfollow();
  }

  function follow(b: Backend): Promise<() => void> {
    if (!following) {
      const sub = Promise.all([
        b.onOrganizeChanged((view) => {
          jobEvents += 1;
          accept(view);
        }),
        b.onOrganizeProgress((p) => {
          // Applying reports items (`apply`) and, inside an archive, the
          // bytes of the game being extracted (`extract`).
          if (p.phase !== 'apply' && p.phase !== 'extract') return;
          if (get().status !== 'applying') return;
          if (applyPlan !== null && p.plan_id !== applyPlan) return;
          set({ progress: p });
        }),
      ]).then((offs) => () => offs.forEach((off) => off()));
      sub.catch(() => {
        if (following === sub) following = null;
      });
      following = sub;
    }
    return following;
  }

  async function run(
    f: (b: Backend) => Promise<OrganizeJobView>,
    plan: number | null,
  ): Promise<void> {
    const before = get().status;
    applyPlan = plan;
    set({
      status: 'applying',
      progress: null,
      error: null,
      undo: null,
      pendingLarge: null,
      // Only an apply of the plan on screen keeps the proposal shown.
      submitting: plan !== null,
    });
    const seen = jobEvents;
    try {
      const b = await getBackend();
      await follow(b);
      const view = await f(b);
      if (applyPlan === null) applyPlan = view.plan_id;
      if (jobEvents === seen) accept(view);
    } catch (e) {
      unfollow();
      const err = toBackendError(e);
      // The plan (or the paused job) is still there to retry from; a size
      // refusal waits for the user's answer instead (spec D23).
      if (err.code === 'large-transfer' && err.largeTransfer) {
        // Asked again from the first huge item with the fresh numbers;
        // the items declined so far stay declined.
        set({
          status: before,
          pendingLarge: err.largeTransfer,
          hugeCursor: 0,
          hugeAccepted: [],
          progress: null,
        });
      } else {
        set((s) => ({
          status: before,
          error: err,
          progress: null,
          // A refused resume shows in the result, which is on screen.
          applyErrors: s.applyErrors + (plan === null ? 0 : 1),
        }));
      }
    } finally {
      set({ submitting: false });
    }
  }

  /** Options and decisions change only before an apply started (and not
   * while one runs): afterwards the job, not a new plan, is on screen. */
  function editable(): boolean {
    const { request, status, job } = get();
    return (
      request !== null &&
      job === null &&
      (status === 'ready' || status === 'planning' || status === 'error')
    );
  }

  /** The apply once every question was answered (D16): the declined
   * items as `decline` decisions, and `rest + Σ accepted` with the
   * accepted ids, all from the numbers the refusal carried. */
  async function submitLarge(): Promise<'nothing' | void> {
    const { planId, plan, decisions, pendingLarge: d } = get();
    const { hugeAccepted, hugeDeclined } = get();
    if (confirming || !d || planId === null || !plan) return;
    if (hugeAccepted.length === 0 && !stillMoves(plan, d, hugeDeclined)) {
      set({
        pendingLarge: null,
        hugeCursor: 0,
        hugeAccepted: [],
        hugeDeclined: [],
      });
      return 'nothing';
    }
    const sent: Record<number, OrganizeDecision> = { ...decisions };
    for (const item of hugeDeclined) sent[item] = { item, choice: 'decline' };
    const confirm = {
      bytes: d.rest + acceptedBytes(d, hugeAccepted),
      items: [...hugeAccepted],
    };
    confirming = true;
    set({ pendingLarge: null });
    try {
      await run(
        (b) => b.organizeApply(planId, Object.values(sent), confirm),
        planId,
      );
    } finally {
      confirming = false;
    }
  }

  return {
    ...initial,
    async start(source, launch) {
      unfollow();
      planning = null;
      applyPlan = null;
      ownJob = null;
      shownWith = null;
      // A drop's folder comes from its token (the source is a key).
      const request: OrganizeRequest =
        launch?.drop != null ? { source: '', drop: launch.drop } : { source };
      if (launch?.layout != null) request.layout = launch.layout;
      if (launch?.mode != null) request.mode = launch.mode;
      if (launch?.flat != null) request.flat = launch.flat;
      const importing = launch?.import ?? null;
      if (importing) {
        // The backend's preset decides layout and target from the root.
        request.import = { root_id: importing.rootId };
        request.mode = launch?.mode ?? 'copy';
      }
      set({
        ...initial,
        status: 'planning',
        source,
        request,
        locked: launch?.locked === true || importing !== null,
        importing,
      });
      await plan();
    },
    async setOption(patch) {
      const { request, locked, importing } = get();
      if (!request || !editable()) return;
      const next = { ...patch };
      if (locked) {
        delete next.layout;
        delete next.target;
        delete next.flat;
      }
      // Copying into the library never copies a game it already has (D14).
      if (importing && (next.mode ?? request.mode) !== 'move')
        delete next.duplicates;
      if (Object.keys(next).length === 0) return;
      set({ request: { ...request, ...next }, lastRefresh: null });
      await plan();
    },
    async importInto(root, rules) {
      const { request, importing, job, status, source } = get();
      if (!request || !importing || status === 'applying') return;
      const next: OrganizeRequest = {
        ...request,
        import: { root_id: root.id, ...(rules && { rules }) },
      };
      const place = { ...importing, rootId: root.id, rootPath: root.path };
      if (job) {
        unfollow();
        set({
          ...initial,
          status: 'planning',
          source,
          request: next,
          locked: true,
          importing: place,
        });
      } else {
        set({ request: next, importing: place, lastRefresh: null });
      }
      await plan();
    },
    async setEmulator(system, choice) {
      const { request } = get();
      if (!request || !editable()) return;
      const current = request.emulators?.[system] ?? null;
      if (current === choice) return;
      const { emulators: _old, ...rest } = request;
      const map = { ...(request.emulators ?? {}) };
      if (choice === null) delete map[system];
      else map[system] = choice;
      const next: OrganizeRequest =
        Object.keys(map).length > 0 ? { ...rest, emulators: map } : rest;
      set({ request: next, lastRefresh: null });
      await plan();
    },
    async decide(itemIds, choice) {
      if (!editable()) return;
      const decisions = { ...get().decisions };
      for (const item of itemIds) {
        decisions[item] =
          choice === 'leave'
            ? { item, choice: 'leave' }
            : { item, choice: 'assign', system: choice.system };
      }
      set({ decisions, lastRefresh: null });
      await plan();
    },
    refresh,
    async apply() {
      const { planId, decisions, status, hugeDeclined } = get();
      // Only the plan on screen, made with the options on screen.
      if (planId === null || status !== 'ready') return;
      // A new apply sends no `decline`, so the backend asks every huge
      // item again: earlier «No» answers (an apply that then failed)
      // must not override this sequence's «Sí».
      if (hugeDeclined.length > 0)
        set({ hugeCursor: 0, hugeAccepted: [], hugeDeclined: [] });
      await run(
        (b) => b.organizeApply(planId, Object.values(decisions)),
        planId,
      );
    },
    async confirmApply(bytes) {
      const { planId, status, pendingLarge, hugeCursor } = get();
      if (confirming || !pendingLarge || planId === null || status !== 'ready')
        return;
      // With huge items, the aggregate dialog only follows their answers
      // and confirms the rest with them.
      if (pendingLarge.huge.length > 0) {
        if (hugeCursor < pendingLarge.huge.length) return;
        await submitLarge();
        return;
      }
      confirming = true;
      set({ pendingLarge: null });
      try {
        await run(
          (b) =>
            b.organizeApply(planId, Object.values(get().decisions), {
              bytes,
              items: [],
            }),
          planId,
        );
      } finally {
        confirming = false;
      }
    },
    async answerHuge(answer) {
      const { pendingLarge: d, hugeCursor, status } = get();
      if (confirming || !d || status !== 'ready') return;
      const h = d.huge[hugeCursor];
      if (!h) return;
      const { hugeAccepted, hugeDeclined } = get();
      if (answer === 'no') {
        // Its overlays stay with it (they follow the base's answer).
        set({
          hugeCursor: hugeCursor + 1,
          hugeDeclined: [...hugeDeclined, h.item, ...h.followers],
        });
      } else {
        // An item that does not fit takes only «No» (D17).
        if (roomForItem(d, hugeAccepted, h)?.fits === false) return;
        const now = answer === 'all' ? d.huge.slice(hugeCursor) : [h];
        set({
          hugeCursor: answer === 'all' ? d.huge.length : hugeCursor + 1,
          hugeAccepted: [...hugeAccepted, ...now.map((x) => x.item)],
        });
        // «Sí a todo» also answers the question for the rest (D16b).
        if (answer === 'all') return submitLarge();
      }
      if (get().hugeCursor < d.huge.length || asksRest(d)) return;
      return submitLarge();
    },
    dismissLarge() {
      set({
        pendingLarge: null,
        hugeCursor: 0,
        hugeAccepted: [],
        hugeDeclined: [],
      });
    },
    async cancel() {
      const { status } = get();
      if (status === 'planning') {
        const id = planning;
        seq += 1;
        planning = null;
        // Back to the shown plan with the options it was made with, so an
        // apply cannot run it under options the user no longer sees.
        if (get().plan && shownWith) {
          keepShownStamp();
          set({
            status: 'ready',
            progress: null,
            request: shownWith.request,
            decisions: shownWith.decisions,
            refreshing: false,
          });
        } else {
          set({ status: 'idle', progress: null, refreshing: false });
        }
        if (id === null) return true;
        try {
          await (await getBackend()).organizeCancel(id);
        } catch (e) {
          set({ error: toBackendError(e) });
          return false;
        }
      } else if (status === 'applying') {
        try {
          await (await getBackend()).organizeCancelApply();
        } catch (e) {
          set({ error: toBackendError(e) });
          return false;
        }
      }
      return true;
    },
    async resume() {
      const job = get().job?.job;
      if (!job) return;
      await run((b) => b.organizeResume(job), null);
    },
    async resumeJob(job, source) {
      get().reset();
      ownJob = job;
      set({ source });
      await run((b) => b.organizeResume(job), null);
    },
    async undoJob(includeLater = false) {
      const job = get().job?.job;
      if (!job) return;
      set({ error: null });
      try {
        const b = await getBackend();
        set({ undo: await b.organizeUndo(job, includeLater) });
      } catch (e) {
        // `later-jobs` keeps the list of newer jobs in `detail`.
        set({ error: toBackendError(e) });
      }
    },
    async reveal(path) {
      try {
        await (await getBackend()).revealPath(path);
      } catch (e) {
        set({ error: toBackendError(e) });
      }
    },
    async openResult() {
      const { job, plan, importing } = get();
      if (importing) {
        await useLibraryStore
          .getState()
          .openRoot(importing.rootId, importing.rootPath);
        useNavStore.getState().closeOrganize();
        get().reset();
        return;
      }
      const target = job?.target_root ?? plan?.target_root;
      const layout = job?.layout ?? plan?.layout;
      if (!target) return;
      await useLibraryStore.getState().open(target, layout);
      useNavStore.getState().closeOrganize();
      get().reset();
    },
    reset() {
      seq += 1;
      planning = null;
      applyPlan = null;
      ownJob = null;
      shownWith = null;
      stampOfShown = null;
      confirming = false;
      unfollow();
      set(initial);
    },
  };
});
