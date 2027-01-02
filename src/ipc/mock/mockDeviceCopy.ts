/**
 * Copying to a mock device (devices spec §11.4). A scenario says how the
 * card behaves; the list itself comes from the rows of `mockDevices`.
 */
import type { Backend } from '../backend';
import type {
  DeviceCopyAnswer,
  DeviceCopyEnd,
  DeviceCopyPlan,
  DeviceCopyQuestion,
  DeviceCopyView,
  DeviceJobRequest,
  CardTask,
  DeviceTask,
  LeftGame,
  PictureTally,
} from '../deviceCopyTypes';
import type { JobHistoryItem, OrganizeUndoView } from '../types';
import type {
  DeviceCard,
  DeviceRow,
  DeviceRowsQuery,
  DeviceSpace,
} from '../deviceTypes';
import { BackendError } from '../errors';
import {
  createMockDeviceBring,
  type MockDeviceBringApi,
} from './mockDeviceBring';
import { createMockDeviceOut, type MockDeviceOutApi } from './mockDeviceOut';

export const MOCK_COPY_SCENARIOS = [
  'copy',
  // Of the list.
  'copy-left',
  'copy-large',
  'copy-expired',
  'copy-no-covers',
  'copy-lists',
  'copy-lists-failed',
  'copy-only-covers',
  // Of how it ends.
  'copy-slow',
  'copy-unplugged',
  'copy-full',
  'copy-failed',
  'copy-covers-failed',
  'copy-not-kept',
  'copy-in-use',
  // Of a job that stopped before.
  'copy-paused',
  'copy-paused-offline',
  'copy-paused-covers',
  'copy-other-card',
  'copy-undone-partly',
  'copy-undone-in-use',
  'copy-undone-gone',
] as const;
export type MockCopyScenario = (typeof MOCK_COPY_SCENARIOS)[number];

export const MOCK_COPY_JOB = '20261225-101500-000000000';

export type MockDeviceCopyApi = Pick<
  Backend,
  | 'planDeviceSync'
  | 'applyDeviceSync'
  | 'closeDeviceSync'
  | 'stopDeviceSync'
  | 'resumeDeviceSync'
  | 'undoDeviceSync'
  | 'closeDeviceJob'
  | 'deviceCopy'
  | 'ejectDevice'
  | 'setDeviceFolder'
  | 'onDeviceCopy'
> &
  MockDeviceOutApi &
  MockDeviceBringApi & {
    copyHistory(): JobHistoryItem[];
    /** Of the jobs that the history undoes by itself. */
    undoBrought(job: string): Promise<OrganizeUndoView> | null;
  };

export interface MockCopyHost {
  scenario: string;
  tick(): Promise<void>;
  devices(): DeviceCard[];
  find(id: string): DeviceCard;
  set(id: string, patch: Partial<DeviceCard>): void;
  tell(): void;
  view: Backend['listDevices'];
  rows(id: string): DeviceRow[];
  setRows(id: string, rows: DeviceRow[]): void;
  space(id: string): DeviceSpace;
  matching(id: string, q: DeviceRowsQuery): DeviceRow[];
}

interface Doing {
  id: string;
  /** What the card has of it. */
  done: string[];
  left: string[];
  /** What an undo that stopped took out. */
  undone: string[];
  covers: number;
}

const GB = 1_000_000_000;

const LEFT: LeftGame['why'][] = [
  { kind: 'too-big', file: 'Ember Harbor.iso' },
  { kind: 'too-big', file: 'Glass Harbor.iso' },
  { kind: 'incomplete', file: null },
  { kind: 'incomplete', file: 'Iron Harbor (Disc 2).chd' },
  { kind: 'not-one-game' },
  { kind: 'name-taken', path: 'Roms/GBA/Lunar Harbor.gba' },
  { kind: 'offline', root_id: 'root-2' },
  { kind: 'ask-folder', proposed: 'PSP' },
];

export function createMockDeviceCopy(host: MockCopyHost): MockDeviceCopyApi {
  const { scenario, find } = host;
  const onCopy = new Set<(v: DeviceCopyView) => void>();
  /** The cards that were said to be the one. */
  const proven = new Set<string>();
  const folders = new Set<string>();
  let view: DeviceCopyView | null = null;
  let token = 0;
  let shown: { token: string; id: string } | null = null;
  let question: string | null = null;
  let allCovers = false;
  let expires = scenario === 'copy-expired';
  let stopped = false;
  /** What a job that stopped left to be done, and what it did. */
  let job: Doing | null = null;
  let undone = false;
  /** The one that is done with, for the history. */
  let past: Doing | null = null;

  const wanted = (id: string) => host.rows(id).filter((r) => r.will === 'copy');
  const say = (v: DeviceCopyView) => {
    view = v;
    onCopy.forEach((cb) => cb(structuredClone(v)));
  };
  const idle = () => {
    if (view && view.state !== 'ended') throw new BackendError('job-running');
  };
  const connected = (id: string) => {
    if (find(id).path === null) throw new BackendError('device-not-connected');
  };

  if (scenario.startsWith('copy-paused') || scenario === 'copy-other-card') {
    const titles = wanted('dev-1').map((r) => r.library!.title);
    const at = scenario === 'copy-paused-covers' ? titles.length : 7;
    job = {
      id: 'dev-1',
      done: titles.slice(0, at),
      left: titles.slice(at),
      undone: [],
      covers: 7,
    };
    settle();
  }
  if (scenario === 'copy-not-kept')
    host.set('dev-1', {
      not_kept: wanted('dev-1')
        .slice(0, 2)
        .map((r) => r.library!.title),
    });

  /** The card says which job waits on it. */
  function settle() {
    for (const id of ['dev-1'])
      host.set(id, {
        job: job && {
          job: MOCK_COPY_JOB,
          task: 'copy',
          ...howFar(job),
          pictures: false,
          pictures_left:
            job.left.length + job.undone.length === 0
              ? Math.max(0, art(job.done.length).covers - job.covers)
              : 0,
          not_begun: 0,
        },
      });
  }

  /** As Rust counts them: an undo is of the games that were copied. */
  function howFar({ done, left, undone }: Doing) {
    return undone.length > 0
      ? {
          undoing: true,
          done: undone.length,
          of: undone.length + done.length,
        }
      : { undoing: false, done: done.length, of: done.length + left.length };
  }

  function ask(
    id: string,
    undo: number | null = null,
    pictures = 0,
    task: CardTask = 'copy',
  ): DeviceCopyQuestion {
    const d = find(id);
    return {
      task,
      nickname: d.nickname,
      face: {
        name: 'ROMS',
        total: d.total,
        free: d.free,
        games: host
          .rows(id)
          .filter((r) => r.device)
          .slice(0, 3)
          .map((r) => r.device!.title),
      },
      undo,
      pictures,
      only_covers: true,
      sure: proven.has(id),
    };
  }

  /** One is there already, and one is not in the library. */
  function art(games: number): PictureTally {
    const some = { covers: 0, others: 0, taken: 0, without: 0, offered: 0 };
    if (scenario === 'copy-no-covers') return { ...some, none: 'unknown' };
    const [taken, without] = games > 2 ? [1, 1] : [0, 0];
    return {
      ...some,
      covers: games - taken - without + (allCovers ? 5 : 0),
      taken,
      without,
      offered: allCovers ? 0 : 5,
      none: null,
    };
  }

  /** Of a console that shows only the covers that its lists name. The first
   * one is damaged, and others break later. In one of the two scenarios the
   * card has only the games; in the other, the console did not save. */
  function lists(systems: string[]) {
    const of = [...new Set(systems)];
    const on = scenario.startsWith('copy-lists');
    const unsaved = scenario === 'copy-lists-failed';
    return {
      lists: on ? of.slice(unsaved ? 2 : 1) : [],
      bad_lists: on ? of.slice(0, 1) : [],
      unsaved_lists: unsaved ? of.slice(1, 2) : [],
      console_unseen: on && !unsaved,
    };
  }

  function plan(id: string): DeviceCopyPlan {
    const d = find(id);
    const rows = scenario === 'copy-only-covers' ? [] : wanted(id);
    const why = (at: number): LeftGame['why'] | undefined => {
      if (scenario !== 'copy-left') return undefined;
      const w = LEFT[at];
      if (w?.kind === 'ask-folder' && folders.has(rows[at]!.system_id))
        return undefined;
      return w?.kind === 'incomplete' && rows[at]!.library!.incomplete === false
        ? undefined
        : w;
    };
    const root = d.places.find((p) => p.role === 'roms')?.rel_path ?? 'Roms';
    const going = rows.filter((_, at) => !why(at));
    token += 1;
    shown = { token: String(token), id };
    const space = host.space(id);
    const adds =
      scenario === 'copy-large'
        ? 62 * GB
        : going.reduce((n, r) => n + r.library!.bytes, 0);
    const tally = art(going.length);
    const covers = tally.covers * 60_000;
    const need = adds + covers + 100_000_000;
    return {
      token: String(token),
      question: proven.has(id) ? null : ask(id),
      large: adds >= 50 * GB,
      tried: d.profile_id === 'anbernic-stock',
      plan: {
        storage: `s-${id}`,
        games: going.map((r, at) => ({
          game: r.library!.id,
          title: r.library!.title,
          system: r.system_id,
          files: [
            {
              root_id: 'root-1',
              from: r.library!.rel_path,
              to: `${root}/${r.system_id.toUpperCase()}/${r.library!.rel_path.split('/').at(-1)}`,
              size: r.library!.bytes,
              mtime_ns: 0,
            },
          ],
          new_folder: null,
          renamed:
            scenario === 'copy-left' && at === 1
              ? `${r.library!.title} - Special.${r.library!.format}`
              : null,
          warn:
            scenario === 'copy-left' && at < 2
              ? [
                  { kind: 'shows-not-known' as const },
                  { kind: 'extracted' as const },
                ]
              : [],
        })),
        by_ra: [],
        left: rows.flatMap((r, at) => {
          const w = why(at);
          return w
            ? [
                {
                  game: r.library!.id,
                  title: r.library!.title,
                  system: r.system_id,
                  why: w,
                },
              ]
            : [];
        }),
        never:
          scenario === 'copy-left'
            ? { licences: 2, bios: 1, saves: 0 }
            : { licences: 0, bios: 0, saves: 0 },
        space: {
          ...space,
          games: going.length,
          adds,
          art: covers,
          need,
          free: scenario === 'copy-large' ? 212 * GB : d.free,
          total: scenario === 'copy-large' ? 512 * GB : d.total,
          short_by:
            d.free === null || scenario === 'copy-large'
              ? 0
              : Math.max(0, need - d.free),
        },
        art: tally,
        ...lists(going.map((r) => r.system_id)),
        stamp: String(going.length),
      },
    };
  }

  const blank = (
    id: string,
    kind: DeviceCopyView['kind'],
    games: number,
    task: DeviceTask = 'copy',
  ) =>
    ({
      task,
      both: false,
      id,
      nickname: find(id).nickname,
      kind,
      state: 'running',
      game: 0,
      games,
      title: '',
      bytes: 0,
      total: 0,
      end: null,
      error: null,
    }) satisfies DeviceCopyView;

  const NO_END: DeviceCopyEnd = {
    job: MOCK_COPY_JOB,
    task: 'copy',
    of: 0,
    done: [],
    failed: [],
    not_taken: [],
    kept: 0,
    stayed: [],
    not_back: [],
    change_pictures_failed: 0,
    gone: [],
    changed: [],
    only_copy: [],
    waiting: [],
    in_use: [],
    partly: [],
    left: 0,
    paused: null,
    library: null,
    not_kept: false,
    not_kept_games: [],
    pictures: 0,
    pictures_failed: [],
    pictures_left: 0,
    pictures_kept: [],
    lists_failed: [],
    lists_kept: [],
    only_pictures: false,
    only_covers: true,
    bring: null,
  };

  /** Copies `titles`, one after another, as the scenario says. `last`: gets
   * how it ended, and it is not told. */
  async function copy(
    id: string,
    before: string[],
    titles: string[],
    last?: (view: DeviceCopyView) => void,
  ) {
    const again = before.length > 0;
    const bytesOf = new Map(
      wanted(id).map((r) => [r.library!.title, r.library!.bytes]),
    );
    const size = (t: string) => bytesOf.get(t) ?? 8_000_000;
    const total = titles.reduce((n, t) => n + size(t), 0);
    const base = {
      ...blank(id, 'copy', titles.length),
      both: last !== undefined,
    };
    const done = [...before];
    let bytes = 0;
    let paused: DeviceCopyEnd['paused'] = null;
    for (const [at, title] of titles.entries()) {
      for (const part of [0, 0.5, 1]) {
        say({
          ...base,
          game: at + 1,
          title,
          bytes: bytes + Math.round(size(title) * part),
          total,
        });
        await host.tick();
      }
      // It holds here until it is stopped.
      while (scenario === 'copy-slow' && at === 6 && !stopped)
        await new Promise((r) => setTimeout(r, 25));
      if (stopped) paused = { kind: 'stopped' };
      else if (!again && at === 7 && scenario === 'copy-unplugged')
        paused = { kind: 'card' };
      else if (!again && at === 7 && scenario === 'copy-full')
        paused = { kind: 'full' };
      if (paused) break;
      bytes += size(title);
      done.push(title);
    }
    const failed =
      scenario === 'copy-failed' && !again ? done.splice(3, 1) : [];
    if (!paused) {
      say({ ...base, game: titles.length, state: 'finishing', bytes, total });
      await host.tick();
    }
    const now = new Set(done);
    host.setRows(
      id,
      host.rows(id).map((r) =>
        r.will === 'copy' && now.has(r.library!.title)
          ? {
              ...r,
              status: 'same',
              will: 'nothing',
              proof: 'full',
              whole: true,
              device: { ...r.library!, id: `d-${r.library!.id.slice(2)}` },
            }
          : r,
      ),
    );
    const left = titles.filter((t) => !now.has(t) && !failed.includes(t));
    const only = !again && titles.length === 0;
    const all = only
      ? art(0).covers
      : art(before.length + titles.length).covers;
    const bad = scenario === 'copy-covers-failed' ? done.slice(0, 2) : [];
    const covers =
      scenario === 'copy-no-covers'
        ? 0
        : paused || again
          ? Math.min(done.length, all)
          : all - bad.length;
    job = { id, done, left: paused ? left : [], undone: [], covers };
    if (paused?.kind === 'card')
      host.set(id, { state: 'offline', path: null, connected_since: null });
    settleIf(paused !== null);
    (last ?? say)({
      ...base,
      game: titles.length,
      state: 'ended',
      bytes,
      total,
      end: {
        ...NO_END,
        of: only ? all : before.length + titles.length,
        done,
        pictures: covers,
        pictures_failed: bad.map((title, at) => ({
          title,
          why: at === 0 ? 'unreadable' : 'name-taken',
        })),
        pictures_left: paused ? left.length : 0,
        lists_failed:
          scenario === 'copy-lists-failed'
            ? [
                { title: 'gba', why: 'bad-list' },
                { title: 'snes', why: 'changed' },
                { title: 'psx', why: 'unsaved-list' },
              ]
            : [],
        only_pictures: only,
        failed: failed.map((title) => ({ title, why: 'unreadable' })),
        left: left.length,
        paused,
      },
    });
    if (!last) host.tell();
  }

  function settleIf(waits: boolean) {
    const now = job;
    if (!waits) job = null;
    settle();
    job = now;
  }

  async function undo(id: string, all: string[]) {
    const base = blank(id, 'undo', all.length);
    const before = job!;
    let titles = all;
    for (const [at, title] of all.entries()) {
      say({ ...base, game: at + 1, title });
      await host.tick();
      if (stopped && at + 1 < all.length) {
        titles = all.slice(0, at + 1);
        break;
      }
    }
    const cut = titles.length < all.length;
    const gone =
      scenario === 'copy-undone-gone'
        ? titles
        : scenario === 'copy-undone-partly'
          ? titles.slice(-3)
          : [];
    // They go when it is undone again.
    const holds =
      scenario === 'copy-undone-in-use' && !cut && titles.length > 3
        ? { in_use: titles.slice(0, 2), partly: titles.slice(2, 3) }
        : { in_use: [], partly: [] };
    const stay = [...holds.in_use, ...holds.partly];
    const kept =
      scenario === 'copy-covers-failed' && !cut ? titles.slice(0, 1) : [];
    const pictures = cut
      ? Math.min(before.covers, titles.length)
      : Math.max(0, before.covers - kept.length - stay.length);
    const back = new Set(titles.filter((t) => ![...gone, ...stay].includes(t)));
    host.setRows(
      id,
      host
        .rows(id)
        .map((r) =>
          r.library && back.has(r.library.title) && r.goes === 'picked'
            ? { ...r, status: 'only-library', will: 'copy', device: null }
            : r,
        ),
    );
    if (cut)
      job = {
        ...before,
        done: all.slice(titles.length),
        undone: [...before.undone, ...titles],
        covers: before.covers - pictures,
      };
    else {
      // One that ended is over, also with games that stay.
      past = { ...before, done: stay.length > 0 ? stay : before.done };
      undone = stay.length === 0;
      job = null;
    }
    settle();
    say({
      ...base,
      game: titles.length,
      state: 'ended',
      end: {
        ...NO_END,
        of: all.length || before.covers,
        done: [...back],
        pictures,
        pictures_kept: kept,
        lists_kept:
          scenario === 'copy-lists-failed'
            ? [
                { title: 'gba', why: 'changed' },
                { title: 'snes', why: 'unsaved-list' },
                { title: 'psx', why: 'no-backup' },
              ]
            : [],
        only_pictures: all.length === 0,
        gone,
        ...holds,
        paused: cut ? { kind: 'stopped' } : null,
      },
    });
    host.tell();
  }

  async function go(
    request: DeviceJobRequest,
    run: (id: string) => void,
    back: boolean,
  ): Promise<DeviceCopyAnswer> {
    await host.tick();
    idle();
    mine(request.job);
    if (back) job ??= past;
    if (!job) throw new BackendError('bad-request', 'nothing to go on with');
    const { id } = job;
    connected(id);
    if (scenario === 'copy-other-card' && !(back && request.only_what_matches))
      return { kind: 'not-done-here', there: 1, of: 7 };
    const said = question !== null && request.token === question;
    question = null;
    // An undo deletes: it is asked also of a card that says which one it is.
    if (!said && (back || !proven.has(id))) {
      token += 1;
      question = String(token);
      const games = back ? job.done.length : null;
      return {
        kind: 'ask',
        token: question,
        question: ask(id, games, back ? job.covers : 0),
      };
    }
    stopped = false;
    run(id);
    return { kind: 'started' };
  }

  /** An undo that left nothing of it there took its journal too. */
  function mine(asked: string) {
    if (asked !== MOCK_COPY_JOB || !(job ?? (undone ? null : past)))
      throw new BackendError('nothing-to-undo');
  }

  const both = {
    ...host,
    say,
    idle,
    connected,
    token: () => String((token += 1)),
    proven,
    ask,
    blank,
    noEnd: NO_END,
  };
  const out = createMockDeviceOut(both, host.matching);
  const bring = createMockDeviceBring({
    ...both,
    copyPlan: plan,
    copyOnly: (id, titles) => {
      stopped = false;
      return new Promise((done) => void copy(id, [], titles, done));
    },
  });

  return {
    ...out.api,
    ...bring.api,
    undoBrought: (job) => (bring.isMine(job) ? bring.undoHere() : null),
    copyHistory() {
      const of = job ?? past;
      const others = [...bring.history(), ...out.history()];
      if (!of) return others;
      const d = host.devices().find((x) => x.id === of.id);
      const { undoing, done: games, of: all } = howFar(of);
      return [
        ...others,
        {
          job: MOCK_COPY_JOB,
          root: '/Volumes/ANBERNIC-2',
          created_at: '2026-12-25T10:15:00Z',
          entries: of.done.length,
          complete: of === past || of.left.length === 0,
          undone,
          kind: 'device',
          undoable: true,
          device: {
            task: 'copy',
            nickname: 'Mi Anbernic',
            id: d?.id ?? null,
            games,
            of: all,
            undoing,
            pictures: false,
            not_kept: (d?.not_kept.length ?? 0) > 0,
          },
        },
      ];
    },
    async planDeviceSync(id, all) {
      await host.tick();
      allCovers = all;
      idle();
      connected(id);
      if (find(id).job) throw new BackendError('device-job-waiting');
      return plan(id);
    },
    async applyDeviceSync(id, given, saidYes, large) {
      await host.tick();
      idle();
      connected(id);
      const mine = shown?.token === given && shown.id === id;
      shown = null;
      if (!mine || expires) {
        if (expires) {
          // One was removed from what goes, and another one was added.
          const rows = host.rows(id);
          const out = rows.findIndex((r) => r.will === 'copy');
          const into = rows.findIndex(
            (r) => r.status === 'only-library' && r.goes === 'no',
          );
          host.setRows(
            id,
            rows.map((r, at) =>
              at === out
                ? { ...r, goes: 'no', will: 'nothing' }
                : at === into
                  ? { ...r, goes: 'picked', will: 'copy' }
                  : r,
            ),
          );
        }
        expires = false;
        return { kind: 'expired', plan: plan(id) };
      }
      const now = plan(id);
      if (now.question && !saidYes)
        throw new BackendError('device-needs-answer');
      if (now.large && !large)
        throw new BackendError('bad-request', 'a copy so large is asked twice');
      proven.add(id);
      stopped = false;
      const titles = now.plan.games.map((g) => g.title);
      say(blank(id, 'copy', titles.length));
      void copy(id, [], titles);
      return { kind: 'started' };
    },
    closeDeviceSync() {
      shown = null;
      question = null;
      out.letGo();
      bring.letGo();
      return Promise.resolve();
    },
    stopDeviceSync() {
      stopped = true;
      out.stop();
      bring.stop();
      return Promise.resolve();
    },
    resumeDeviceSync: (request) =>
      bring.isMine(request.job)
        ? bring.go(request, false)
        : out.isMine(request.job)
          ? out.go(request, false)
          : go(
              request,
              (id) => {
                const { done, left } = job!;
                say(blank(id, 'copy', left.length));
                void copy(id, done, left);
              },
              false,
            ),
    undoDeviceSync: (request) =>
      bring.isMine(request.job)
        ? bring.go(request, true)
        : out.isMine(request.job)
          ? out.go(request, true)
          : go(
              request,
              (id) => {
                const { done } = job!;
                say(blank(id, 'undo', done.length));
                void undo(id, done);
              },
              true,
            ),
    async closeDeviceJob(asked) {
      await host.tick();
      if (bring.isMine(asked)) bring.finish();
      else if (out.isMine(asked)) out.finish();
      else {
        mine(asked);
        past = job ?? past;
        job = null;
        settle();
      }
      if (view?.state === 'ended') view = null;
      host.tell();
      return host.view();
    },
    deviceCopy: () => Promise.resolve(structuredClone(view)),
    async ejectDevice(id) {
      await host.tick();
      idle();
      connected(id);
      if (scenario === 'copy-in-use')
        throw new BackendError('device-in-use', 'Finder');
      host.set(id, { state: 'offline', path: null, connected_since: null });
      host.tell();
    },
    async setDeviceFolder(_id, system, folder) {
      await host.tick();
      if (/^\/|\.\./.test(folder.trim()) || folder.trim() === '')
        throw new BackendError('device-bad-folder', folder);
      folders.add(system);
    },
    onDeviceCopy(cb) {
      onCopy.add(cb);
      return Promise.resolve(() => void onCopy.delete(cb));
    },
  };
}
