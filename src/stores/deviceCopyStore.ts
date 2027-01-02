/**
 * What is written on a card (devices spec §11.4 and §11.6): the list of what
 * would be copied, removed or changed, the question of which card it is, how
 * it goes and how it ended. The job is the backend's: closing its panel, or
 * this screen, does not stop it.
 */
import { create } from 'zustand';

import { getBackend, type Backend } from '@/ipc/backend';
import { toBackendError, type BackendError } from '@/ipc/errors';
import type {
  BackQuestion,
  DeviceBothWays,
  DeviceBringGames,
  DeviceCopyAnswer,
  DeviceCopyPlan,
  DeviceCopyQuestion,
  DeviceCopyView,
  DeviceDecision,
  DeviceImport,
  DeviceOutAnswer,
  DeviceOutGames,
  DeviceRemoval,
  DeviceTask,
  DeviceVersionChange,
} from '@/ipc/types';

import {
  answersFor,
  isToFollow,
  lostAnswers,
  resetDeviceAnswers,
  NOTHING_SAID,
  useDeviceAnswers,
  type Said,
} from './deviceAnswers';
import { useDevicesStore } from './devicesStore';
import { useMyLibraryStore } from './myLibraryStore';

export type JobGoes = 'on' | 'back';

/** What a job needs to know before it goes on, or back. */
export interface JobAsk {
  goes: JobGoes;
  job: string;
  onlyWhatMatches: boolean;
  /** «Is it this card?» */
  question: { token: string; ask: DeviceCopyQuestion } | null;
  /** What its undo takes out of the library. */
  back: { token: string; ask: BackQuestion } | null;
  /** Few of its files are there. */
  notHere: { there: number; of: number } | null;
}

/** The games that would leave the card, change their version or come to the
 * library. */
export type OutList =
  | { task: 'remove'; of: DeviceOutGames; view: DeviceRemoval }
  | { task: 'change'; of: { games: string[] }; view: DeviceVersionChange }
  | { task: 'bring'; of: DeviceBringGames; view: DeviceImport };
/** The same, before its list comes. */
type OutAsked =
  | { task: 'remove'; of: DeviceOutGames }
  | { task: 'change'; of: { games: string[] } }
  | { task: 'bring'; of: DeviceBringGames };

/** Both directions, for the answers that they were asked with. */
export interface BothList {
  said: Said;
  view: DeviceBothWays;
}

/** What is not the same as in the list that was shown before. */
export interface ListChange {
  added: ReadonlySet<string>;
  removed: number;
  /** Answers that do not count any more. */
  lost?: number;
}

interface DeviceCopyState {
  /** The device whose panel is open. */
  id: string | null;
  plan: DeviceCopyPlan | null;
  /** The list, when it is not of a copy. */
  out: OutList | null;
  both: BothList | null;
  /** The panel is the one of both directions, also before its list comes. */
  isBoth: boolean;
  /** What was answered is stored, and there was nothing else to do. */
  stored: boolean;
  /** What the panel is about, also before its list comes. */
  task: DeviceTask;
  changed: ListChange | null;
  /** It was said that the card is the one. */
  saidYes: boolean;
  /** Since when that card is connected: another one is asked about. */
  yesSince: number | null;
  /** Also the covers that lack the games that were there before. */
  allCovers: boolean;
  /** Something is being asked of the backend. */
  busy: boolean;
  ask: JobAsk | null;
  error: BackendError | null;
  /** The copy that runs, or how the last one ended. */
  view: DeviceCopyView | null;
  stopping: boolean;
  /** The device whose card can be taken out now. */
  ejected: string | null;
  /** The one that is being ejected now, and the one that could not be. */
  ejecting: string | null;
  ejectFailed: string | null;
  connect(): Promise<() => void>;
  /** What `id` would get now; or the copy that runs or waits. */
  open(id: string, allCovers?: boolean): Promise<void>;
  setAllCovers(on: boolean): Promise<void>;
  /** What removing those games would do. */
  remove(id: string, of: DeviceOutGames): Promise<void>;
  /** What changing them for the library's version would do. */
  change(id: string, games: string[]): Promise<void>;
  /** What bringing those games to the library would do. */
  bring(id: string, of: DeviceBringGames): Promise<void>;
  /** That game comes too, although it seems cut; or with another name. */
  bringToo(
    how: 'also_incomplete' | 'other_name',
    game: string,
    on: boolean,
  ): Promise<void>;
  /** What both directions would do, with what was answered. */
  openBoth(id: string): Promise<void>;
  /** The answers of `id` are others: its list, with them. */
  answeredBoth(): Promise<void>;
  /** The same list again, as it is now. */
  lookAgain(): Promise<void>;
  /** Of the folders with files that nobody knows, what is known goes too. */
  onlyKnown(on: boolean): Promise<void>;
  /** The panel, with what there is to show. */
  show(id: string): void;
  close(): void;
  sayYes(): void;
  apply(large: boolean): Promise<void>;
  stop(): Promise<void>;
  go(
    id: string,
    goes: JobGoes,
    job: string,
    how?: { onlyWhatMatches?: boolean; task?: DeviceTask },
  ): Promise<void>;
  /** «Sí, es esta», of a job. */
  goSure(): Promise<void>;
  finishJob(job: string): Promise<void>;
  eject(id: string): Promise<void>;
  setFolder(system: string, folder: string): Promise<boolean>;
  decide(games: string[], decision: DeviceDecision): Promise<void>;
  /** How it ended is not shown any more. */
  dismiss(): void;
}

const INITIAL = {
  id: null as string | null,
  plan: null as DeviceCopyPlan | null,
  out: null as OutList | null,
  both: null as BothList | null,
  isBoth: false,
  stored: false,
  task: 'copy' as DeviceTask,
  changed: null as ListChange | null,
  saidYes: false,
  yesSince: null as number | null,
  allCovers: false,
  busy: false,
  ask: null as JobAsk | null,
  error: null as BackendError | null,
  view: null as DeviceCopyView | null,
  stopping: false,
  ejected: null as string | null,
  ejecting: null as string | null,
  ejectFailed: null as string | null,
};
const NO_LIST = {
  plan: null,
  out: null,
  both: null,
  stored: false,
  changed: null,
  saidYes: false,
  ask: null,
};

/** Only the last thing that was asked for counts. */
let seq = 0;

/** What changed from one list to the next. */
export const listChange = (
  before: DeviceCopyPlan,
  now: DeviceCopyPlan,
): ListChange =>
  changeOf(
    before.plan.games.map((g) => g.game),
    now.plan.games.map((g) => g.game),
  );

/** The games of a list, by their ids on the device. */
export const outIds = (out: OutList): string[] =>
  out.task === 'change'
    ? out.view.plan.changes.map((c) => c.out.id)
    : out.view.plan.games.map((g) => g.id);

/** «Is it this card?», of a list that writes on it. */
export const questionOf = (out: OutList): DeviceCopyQuestion | null =>
  out.task === 'bring' ? null : out.view.question;

function changeOf(before: string[], now: string[]): ListChange {
  const had = new Set(before);
  const has = new Set(now);
  return {
    added: new Set([...has].filter((g) => !had.has(g))),
    removed: [...had].filter((g) => !has.has(g)).length,
  };
}

export const useDeviceCopyStore = create<DeviceCopyState>()((set, get) => {
  const letGo = () =>
    void getBackend()
      .then((b) => b.closeDeviceSync())
      .catch(() => undefined);

  /** Asks the backend, and shows what it answers if nothing newer did. */
  async function run<T>(
    what: (b: Backend) => Promise<T>,
    then: (got: T) => void,
  ): Promise<boolean> {
    const mine = (seq += 1);
    set({ busy: true, error: null, ejectFailed: null });
    try {
      const got = await what(await getBackend());
      if (mine !== seq) {
        // A list or a question that nobody waits for holds its card.
        if (get().id === null) letGo();
        return false;
      }
      set({ busy: false });
      then(got);
      return true;
    } catch (e) {
      if (mine === seq) set({ busy: false, error: toBackendError(e) });
      return false;
    }
  }

  const saidOf = (id: string) =>
    useDeviceAnswers.getState().said[id] ?? NOTHING_SAID;
  const sinceOf = (id: string | null) =>
    useDevicesStore.getState().view?.devices.find((d) => d.id === id)
      ?.connected_since ?? null;
  const shownBoth = () => get().both?.view.conflicts ?? [];

  /** Shows both directions, and what is not as it was. */
  function showBoth(id: string, view: DeviceBothWays, expired = false) {
    const { both: before, saidYes, yesSince } = get();
    const said = saidOf(id);
    const lost = before
      ? lostAnswers(said, before.view.conflicts, view.conflicts)
      : // One that was changed or removed since has nothing left to answer.
        view.dropped.filter((g) => !isToFollow(said.games[g])).length;
    useDeviceAnswers.getState().keepOnly(id, view.conflicts);
    const ids = ({ copy, bring }: DeviceBothWays) => [
      ...copy.games.map((g) => g.game),
      ...bring.games.map((g) => g.id),
    ];
    const change =
      expired && before
        ? changeOf(ids(before.view), ids(view))
        : { added: new Set<string>(), removed: 0 };
    // The same card, asked about with the same words: the yes is of it too.
    const isYes =
      saidYes &&
      !expired &&
      yesSince !== null &&
      yesSince === sinceOf(id) &&
      JSON.stringify(before?.view.question) === JSON.stringify(view.question);
    set({
      ...NO_LIST,
      saidYes: isYes,
      stored: get().stored,
      both: { said: saidOf(id), view },
      changed: expired || lost > 0 ? { ...change, lost } : null,
    });
  }
  const listBoth = (id: string) => {
    const answers = answersFor(saidOf(id), shownBoth());
    return run(
      (b) => b.planDeviceBoth(id, answers),
      (view) => showBoth(id, view),
    );
  };

  const list = (id: string) => (get().isBoth ? listBoth(id) : listCopy(id));
  const listCopy = (id: string) =>
    run(
      (b) => b.planDeviceSync(id, get().allCovers),
      (plan) => set({ ...NO_LIST, plan }),
    );

  async function listOut(
    b: Backend,
    id: string,
    asked: OutAsked,
  ): Promise<OutList> {
    switch (asked.task) {
      case 'remove':
        return { ...asked, view: await b.planDeviceRemoval(id, asked.of) };
      case 'change':
        return {
          ...asked,
          view: await b.planDeviceChange(id, asked.of.games),
        };
      case 'bring':
        return { ...asked, view: await b.planDeviceImport(id, asked.of) };
    }
  }
  async function openOut(id: string, asked: OutAsked) {
    const { view } = get();
    set({
      ...NO_LIST,
      isBoth: false,
      id,
      task: asked.task,
      error: null,
      ejected: null,
    });
    if (view && view.state !== 'ended') return;
    set({ view: null });
    await run(
      (b) => listOut(b, id, asked),
      (out) => set({ ...NO_LIST, out }),
    );
  }

  /** The backend may have told how it goes before it answers. */
  function started() {
    set({ ...NO_LIST, stopping: false });
    // The games that were being chosen are going.
    const devices = useDevicesStore.getState();
    if (devices.query.there) void devices.setQuery({ there: false });
  }

  function answeredOut<P extends OutList['view']>(
    answer: DeviceOutAnswer<P>,
    list: (view: P) => OutList,
  ) {
    const { id, out: before } = get();
    if (answer.kind === 'started') {
      if (id !== null && before && before.task !== 'bring')
        useDeviceAnswers
          .getState()
          .followed(
            id,
            before.task === 'remove' ? 'remove' : 'put-back',
            outIds(before),
          );
      return started();
    }
    const out = list(answer.plan);
    set({
      ...NO_LIST,
      out,
      changed: before && changeOf(outIds(before), outIds(out)),
    });
  }

  function answered(answer: DeviceCopyAnswer) {
    const { ask, plan } = get();
    if (answer.kind === 'started') started();
    else if (answer.kind === 'expired')
      set({
        ...NO_LIST,
        plan: answer.plan,
        changed: plan && listChange(plan, answer.plan),
      });
    else if (ask && answer.kind === 'ask')
      set({
        ask: {
          ...ask,
          question: { token: answer.token, ask: answer.question },
          notHere: null,
        },
      });
    else if (ask && answer.kind === 'ask-back')
      set({
        ask: { ...ask, back: { token: answer.token, ask: answer.question } },
      });
    else if (ask && answer.kind === 'not-done-here')
      set({
        ask: {
          ...ask,
          question: null,
          notHere: { there: answer.there, of: answer.of },
        },
      });
  }

  const goWith = (ask: JobAsk) =>
    run((b) => {
      const request = {
        job: ask.job,
        token: ask.question?.token ?? ask.back?.token ?? null,
        only_what_matches: ask.onlyWhatMatches,
      };
      return ask.goes === 'on'
        ? b.resumeDeviceSync(request)
        : b.undoDeviceSync(request);
    }, answered);

  return {
    ...INITIAL,
    async connect() {
      const b = await getBackend();
      const off = await b.onDeviceCopy((view) => {
        const ended = view.state === 'ended';
        set({ view, ...(ended && { stopping: false }) });
        if (ended && useDevicesStore.getState().id === view.id)
          void useDevicesStore.getState().refresh();
        if (ended && view.end?.bring?.not_started)
          useDeviceAnswers.getState().notBrought(view.id);
        // It has other games now, also if it broke halfway.
        if (ended && (view.task === 'bring' || view.end?.bring))
          void useMyLibraryStore.getState().load();
      });
      // One that is connected again is not to be taken out as it is.
      const since = (s: ReturnType<typeof useDevicesStore.getState>) => {
        const card = s.view?.devices.find((d) => d.id === get().ejected);
        return card?.state === 'connected' ? card.connected_since : null;
      };
      const unwatch = useDevicesStore.subscribe((now, before) => {
        const { id, saidYes, yesSince } = get();
        if (saidYes && yesSince !== null && sinceOf(id) !== yesSince)
          set({ saidYes: false });
        if (get().ejected === null || now.view === before.view) return;
        if (since(now) !== null && since(now) !== since(before))
          set({ ejected: null });
      });
      const view = await b.deviceCopy();
      if (view && get().view === null) set({ view });
      return () => {
        off();
        unwatch();
      };
    },
    async open(id, allCovers = false) {
      const { view } = get();
      set({
        ...NO_LIST,
        isBoth: false,
        id,
        allCovers,
        task: 'copy',
        error: null,
        ejected: null,
      });
      if (view && view.state !== 'ended') return;
      // How the last one ended was seen: this is a new list.
      set({ view: null });
      const devices = useDevicesStore.getState().view?.devices;
      if (devices?.find((d) => d.id === id)?.job) return;
      await list(id);
    },
    async setAllCovers(on) {
      const { id } = get();
      set({ allCovers: on });
      if (id !== null) await list(id);
    },
    remove: (id, of) => openOut(id, { task: 'remove', of }),
    change: (id, games) => openOut(id, { task: 'change', of: { games } }),
    bring: (id, of) => openOut(id, { task: 'bring', of }),
    async openBoth(id) {
      const { view } = get();
      set({
        ...NO_LIST,
        isBoth: true,
        id,
        task: 'copy',
        error: null,
        ejected: null,
      });
      if (view && view.state !== 'ended') return;
      set({ view: null });
      await listBoth(id);
    },
    async answeredBoth() {
      const { id, both } = get();
      if (id === null || !both) return;
      // Several answers in a row are one question; only the last one counts.
      const mine = (seq += 1);
      set({ busy: true, stored: false });
      await new Promise((r) => setTimeout(r, 150));
      if (mine === seq) await listBoth(id);
    },
    async bringToo(how, game, on) {
      const { id, out } = get();
      if (id === null || out?.task !== 'bring') return;
      const others = (out.of[how] ?? []).filter((g) => g !== game);
      const of = { ...out.of, [how]: on ? [...others, game] : others };
      // The tick is there at once, and only the last list counts.
      set({ out: { ...out, of } });
      const done = await run(
        (b) => listOut(b, id, { task: 'bring', of }),
        (now) => set({ ...NO_LIST, out: now }),
      );
      // Without its list, the tick is not true.
      if (!done && get().out?.of === of) set({ out });
    },
    async lookAgain() {
      const { id, out, isBoth } = get();
      if (id !== null && isBoth) await listBoth(id);
      if (id === null || !out) return;
      await run(
        (b) => listOut(b, id, out),
        (now) => set({ ...NO_LIST, out: now }),
      );
    },
    async onlyKnown(on) {
      const { id, out, busy } = get();
      if (id === null || out?.task !== 'remove' || busy) return;
      const of = { ...out.of, only_known: on };
      await run(
        (b) => listOut(b, id, { task: 'remove', of }),
        // The card was looked at again, and a yes was of the one before.
        (now) => set({ ...NO_LIST, out: now }),
      );
    },
    show: (id) => set({ id, error: null }),
    close() {
      seq += 1;
      const { view } = get();
      const seen = view?.state === 'ended' && view.id === get().id;
      set({
        ...NO_LIST,
        isBoth: false,
        id: null,
        busy: false,
        error: null,
        ...(seen && { view: null }),
      });
      // Also when the list or the question has not come yet.
      letGo();
    },
    sayYes: () => set({ saidYes: true, yesSince: sinceOf(get().id) }),
    async apply(large) {
      const { id, plan, out, both, saidYes } = get();
      if (id === null || get().busy) return;
      // A list of other answers is not the one that was said yes to.
      if (both && both.said === saidOf(id))
        await run(
          (b) => b.applyDeviceBoth(id, both.view.token, saidYes, large),
          (answer) => {
            if (answer.kind === 'expired')
              return showBoth(id, answer.plan, true);
            useDeviceAnswers.getState().ran(id, both.view.conflicts);
            if (answer.kind === 'started') return started();
            set({ stored: true });
            void listBoth(id);
          },
        );
      if (out?.task === 'remove')
        await run(
          (b) => b.applyDeviceRemoval(id, out.view.token, saidYes),
          (a) =>
            answeredOut(a, (view) => ({ task: 'remove', of: out.of, view })),
        );
      if (out?.task === 'change')
        await run(
          (b) => b.applyDeviceChange(id, out.view.token, saidYes),
          (a) =>
            answeredOut(a, (view) => ({ task: 'change', of: out.of, view })),
        );
      if (out?.task === 'bring')
        await run(
          (b) => b.applyDeviceImport(id, out.view.token, large),
          (a) =>
            answeredOut(a, (view) => ({ task: 'bring', of: out.of, view })),
        );
      if (!plan) return;
      await run(
        (b) => b.applyDeviceSync(id, plan.token, saidYes, large),
        answered,
      );
    },
    async stop() {
      set({ stopping: true });
      try {
        await (await getBackend()).stopDeviceSync();
      } catch (e) {
        set({ stopping: false, error: toBackendError(e) });
      }
    },
    async go(id, goes, job, { onlyWhatMatches = false, task } = {}) {
      if (get().busy) return;
      const ask = {
        goes,
        job,
        onlyWhatMatches,
        question: null,
        back: null,
        notHere: null,
      };
      set((s) => ({
        ...NO_LIST,
        isBoth: false,
        id,
        ask,
        task: task ?? s.view?.task ?? 'copy',
        ejected: null,
      }));
      await goWith(ask);
    },
    async goSure() {
      const { ask, busy } = get();
      if ((ask?.question || ask?.back) && !busy) await goWith(ask);
    },
    async finishJob(job) {
      await run(
        (b) => b.closeDeviceJob(job),
        (view) => {
          useDevicesStore.setState({ view, status: 'ready' });
          set({ ...NO_LIST, isBoth: false, id: null, view: null });
        },
      );
    },
    async eject(id) {
      if (get().busy) return;
      set({ ejecting: id, ejected: null });
      const done = await run(
        (b) => b.ejectDevice(id),
        () => set({ ejected: id }),
      );
      set({ ejecting: null, ejectFailed: done ? null : id });
    },
    async setFolder(system, folder) {
      const { id } = get();
      if (id === null) return false;
      const done = await run(
        (b) => b.setDeviceFolder(id, system, folder),
        () => undefined,
      );
      return done && list(id);
    },
    async decide(games, decision) {
      const { id } = get();
      if (id === null) return;
      const done = await run(
        (b) => b.decideDeviceGames(id, { games, decision }),
        () => undefined,
      );
      if (done) await list(id);
    },
    dismiss: () => set({ view: null, ejected: null }),
  };
});

export function resetDeviceCopyStore(): void {
  seq += 1;
  useDeviceCopyStore.setState({ ...INITIAL });
  resetDeviceAnswers();
}
