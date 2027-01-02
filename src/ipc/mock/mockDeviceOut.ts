/**
 * Games that leave a mock device, or change their version, and what the
 * computer keeps of them (devices spec §11.6 and §11.7). A scenario says how
 * it goes; the games come from the rows of `mockDevices`.
 */
import type { Backend } from '../backend';
import type {
  DeviceCopyAnswer,
  DeviceCopyEnd,
  DeviceCopyQuestion,
  DeviceCopyView,
  DeviceJobRequest,
  CardTask,
  DeviceTask,
} from '../deviceCopyTypes';
import type {
  BackWhy,
  ChangeWhy,
  DeviceOutGames,
  DeviceRemoval,
  DeviceVersionChange,
  KeptCard,
  NotOut,
  OutSure,
  PlannedOut,
} from '../deviceOutTypes';
import type { DeviceRow, DeviceRowsQuery } from '../deviceTypes';
import { BackendError } from '../errors';
import type { JobHistoryItem } from '../types';
import type { MockCopyHost } from './mockDeviceCopy';

export const MOCK_OUT_SCENARIOS = [
  'out',
  // Of the list.
  'out-left',
  'out-none',
  'out-expired',
  'out-no-room',
  // Of how it ends.
  'out-slow',
  'out-unplugged',
  'out-computer-full',
  'out-failed',
  'out-undone-partly',
  // Of a job that stopped before.
  'out-paused',
  'out-change-paused',
  // What is kept, of several jobs.
  'out-kept',
] as const;
export type MockOutScenario = (typeof MOCK_OUT_SCENARIOS)[number];

export const MOCK_OUT_JOB = '20261226T181500Z-9e72-0012';

export type MockDeviceOutApi = Pick<
  Backend,
  | 'planDeviceRemoval'
  | 'applyDeviceRemoval'
  | 'planDeviceChange'
  | 'applyDeviceChange'
  | 'keptFiles'
  | 'emptyKeptFiles'
>;

/** What both kinds of job have in common, of `mockDeviceCopy`. */
export interface MockOutHost extends MockCopyHost {
  say(view: DeviceCopyView): void;
  idle(): void;
  connected(id: string): void;
  token(): string;
  /** The cards that were said to be the one. */
  proven: Set<string>;
  ask(
    id: string,
    undo: number | null,
    pictures: number,
    task: CardTask,
  ): DeviceCopyQuestion;
  blank(
    id: string,
    kind: DeviceCopyView['kind'],
    games: number,
    task: DeviceTask,
  ): DeviceCopyView;
  noEnd: DeviceCopyEnd;
}

export interface MockDeviceOut {
  api: MockDeviceOutApi;
  isMine(job: string): boolean;
  history(): JobHistoryItem[];
  stop(): void;
  go(request: DeviceJobRequest, back: boolean): Promise<DeviceCopyAnswer>;
  finish(): void;
  letGo(): void;
}

interface Item {
  /** As the rows had it. */
  row: DeviceRow;
  title: string;
  kept: boolean;
}
interface Doing {
  id: string;
  task: 'remove' | 'change';
  done: Item[];
  left: Item[];
  undoing: boolean;
  back: number;
}

const MB = 1_000_000;

const KEPT: KeptCard[] = [
  {
    job: '20261224T091000Z-9e72-0003',
    device: 'dev-1',
    nickname: 'Mi Anbernic',
    games: [
      { title: 'Lunar Harbor', system: 'gba', bytes: 16 * MB, only_copy: true },
      { title: 'Iron Valley', system: 'snes', bytes: 4 * MB, only_copy: false },
    ],
    bytes: 20 * MB,
    only_bytes: 16 * MB,
    lost: 0,
    unnamed: 0,
    paused: false,
    undone: false,
    created_at: '2026-12-24T09:10:00Z',
  },
  {
    job: '20261220T180000Z-9e72-0002',
    device: 'dev-1',
    nickname: 'Mi Anbernic',
    games: [
      {
        title: 'Glass Kingdom',
        system: 'psx',
        bytes: 420 * MB,
        only_copy: true,
      },
    ],
    bytes: 420 * MB,
    only_bytes: 420 * MB,
    lost: 0,
    unnamed: 0,
    paused: false,
    undone: true,
    created_at: '2026-12-20T18:00:00Z',
  },
  {
    job: '20261201T120000Z-9e72-0001',
    device: null,
    nickname: 'RG vieja',
    games: [
      { title: 'Copper Fields', system: 'nes', bytes: 2 * MB, only_copy: true },
    ],
    bytes: 2 * MB,
    only_bytes: 2 * MB,
    lost: 1,
    unnamed: 1,
    paused: false,
    undone: false,
    created_at: '2026-12-01T12:00:00Z',
  },
];

const titleOf = (r: DeviceRow) => (r.library ?? r.device)!.title;
const changes = (r: DeviceRow) =>
  r.library !== null &&
  ['other-version', 'other-format', 'changed'].includes(r.status);

export function createMockDeviceOut(
  host: MockOutHost,
  matching: (id: string, q: DeviceRowsQuery) => DeviceRow[],
): MockDeviceOut {
  const { scenario, find, say, idle, connected } = host;
  let kept = scenario === 'out-kept' ? structuredClone(KEPT) : [];
  let shown: {
    token: string;
    id: string;
    task: Doing['task'];
    of: DeviceOutGames;
  } | null = null;
  let question: string | null = null;
  let expires = scenario === 'out-expired';
  let stopped = false;
  let job: Doing | null = null;
  /** The one that ended, until it is undone. */
  let past: Doing | null = null;

  const there = (id: string) => host.rows(id).filter((r) => r.device);

  if (scenario === 'out-paused' || scenario === 'out-change-paused') {
    const task = scenario === 'out-paused' ? 'remove' : 'change';
    const all = there('dev-1')
      .filter((r) => (task === 'change' ? changes(r) : r.status === 'same'))
      .slice(0, 5)
      .map(itemOf);
    // The first two are gone already.
    job = {
      id: 'dev-1',
      task,
      done: all.slice(0, 2),
      left: all.slice(2),
      undoing: false,
      back: 0,
    };
    takeOff('dev-1', job.done, task);
    settle();
  }

  function itemOf(row: DeviceRow): Item {
    return { row, title: titleOf(row), kept: sureOf(row).kind !== 'same' };
  }

  function sureOf(r: DeviceRow): OutSure {
    if (!r.library) return { kind: 'keep', why: 'not-in-library' };
    if (r.library_offline) return { kind: 'keep', why: 'offline' };
    if (changes(r)) return { kind: 'keep', why: 'differs' };
    if (r.status === 'incomplete') return { kind: 'keep', why: 'incomplete' };
    return { kind: r.status === 'same' ? 'same' : 'compare' };
  }

  function settle() {
    const now = job;
    host.set('dev-1', {
      job: now && {
        job: MOCK_OUT_JOB,
        task: now.task,
        done: now.undoing ? now.back : now.done.length,
        of: now.undoing
          ? now.back + now.done.length
          : now.done.length + now.left.length,
        undoing: now.undoing,
        pictures: false,
        pictures_left: 0,
        not_begun: 0,
      },
    });
  }

  function rowsOf(id: string, of: DeviceOutGames): DeviceRow[] {
    const named = new Set(of.games ?? []);
    const out = new Set(of.except ?? []);
    const all = of.filter
      ? matching(id, { ...of.filter, there: true })
      : there(id).filter(
          (r) => named.has(r.device!.id) || named.has(r.library?.id ?? ''),
        );
    return all.filter((r) => r.device && !out.has(r.device.id));
  }

  function planned(r: DeviceRow, at: number): PlannedOut {
    const own = r.device!;
    const beside = own.rel_path.replace(/\.\w+$/, '');
    const extra = scenario === 'out-left';
    return {
      id: own.id,
      game: r.library?.id ?? null,
      title: titleOf(r),
      system: r.system_id,
      rel: own.rel_path,
      is_folder: false,
      files: [{ rel: own.rel_path, size: own.bytes, mtime_ns: 0 }],
      dirs: [],
      pictures: [],
      sure: sureOf(r),
      library_cut: false,
      stays: [
        ...(at === 0 ? [{ rel: `${beside}.srm`, kind: 'save' as const }] : []),
        ...(extra && at === 1
          ? [
              { rel: `${beside}.state1`, kind: 'save' as const },
              { rel: `${beside}.dat`, kind: 'unknown' as const },
            ]
          : []),
        ...(extra && at === 2
          ? [
              {
                rel: `${own.rel_path.split('/').slice(0, -1).join('/')}/shared.bin`,
                kind: 'shared' as const,
                title: 'Aurora Tales',
              },
            ]
          : []),
      ],
    };
  }

  const LEFT: NotOut[] = [
    {
      kind: 'unknown-files',
      count: 3,
      names: ['PLAYER1.DAT', 'SLOT2.DAT', 'config.bak'],
    },
    { kind: 'may-be-library' },
    { kind: 'unreadable' },
  ];

  function removal(id: string, of: DeviceOutGames): DeviceRemoval {
    const rows = rowsOf(id, of);
    const why = (at: number): NotOut | undefined => {
      if (scenario === 'out-none') return { kind: 'not-there' };
      if (scenario === 'out-no-room' && sureOf(rows[at]!).kind === 'keep')
        return { kind: 'no-room-to-keep', bytes: rows[at]!.device!.bytes };
      const w =
        scenario === 'out-left' ? LEFT[rows.length - 1 - at] : undefined;
      return w?.kind === 'unknown-files' && of.only_known ? undefined : w;
    };
    const games = rows.filter((_, at) => !why(at)).map(planned);
    const size = (kind: OutSure['kind'] | null) =>
      games
        .filter((g) => kind === null || g.sure.kind === kind)
        .reduce((n, g) => n + g.files[0]!.size, 0);
    const count = (kind: OutSure['kind']) =>
      games.filter((g) => g.sure.kind === kind).length;
    const token = host.token();
    shown = { token, id, task: 'remove', of };
    return {
      token,
      question: host.proven.has(id) ? null : host.ask(id, null, 0, 'remove'),
      plan: {
        storage: `s-${id}`,
        games,
        left: rows.flatMap((r, at) => {
          const w = why(at);
          return w
            ? [
                {
                  id: r.device!.id,
                  title: titleOf(r),
                  system: r.system_id,
                  why: w,
                },
              ]
            : [];
        }),
        counts: {
          same: count('same'),
          compare: count('compare'),
          keep: count('keep'),
          only: games.filter(
            (g) => g.sure.kind === 'keep' && g.sure.why === 'not-in-library',
          ).length,
        },
        frees: size(null),
        keeps: size('keep'),
        may_keep: size('compare'),
        computer_free: 64_000 * MB,
        lists_stay: scenario === 'out-left' ? [['gba', 'unsaved-list']] : [],
        stamp: String(games.length),
      },
    };
  }

  function change(id: string, games: string[]): DeviceVersionChange {
    const rows = rowsOf(id, { games });
    const token = host.token();
    shown = { token, id, task: 'change', of: { games } };
    const goes = rows.filter((r) => changes(r) && scenario !== 'out-none');
    return {
      token,
      question: host.proven.has(id) ? null : host.ask(id, null, 0, 'change'),
      plan: {
        storage: `s-${id}`,
        changes: goes.map((r) => {
          const out = planned(r, 0);
          const lib = r.library!;
          const dir = out.rel.split('/').slice(0, -1).join('/');
          return {
            out,
            new: {
              game: lib.id,
              title: lib.title,
              system: r.system_id,
              files: [
                {
                  root_id: 'root-1',
                  from: lib.rel_path,
                  to: `${dir}/${lib.rel_path.split('/').at(-1)}`,
                  size: lib.bytes,
                  mtime_ns: 0,
                },
              ],
              new_folder: null,
              renamed: null,
              warn: [],
            },
            order:
              scenario === 'out-no-room'
                ? { kind: 'old-first', why: 'no-room' }
                : { kind: 'both' },
            other_format: r.status === 'other-format',
          };
        }),
        left: rows
          .filter((r) => !goes.includes(r))
          .map((r) => ({
            id: r.device!.id,
            title: titleOf(r),
            system: r.system_id,
            why: { kind: 'not-another' },
          })),
        lists_stay: [],
        stamp: String(goes.length),
      },
    };
  }

  /** The rows, once `items` left or changed. */
  function takeOff(id: string, items: Item[], task: Doing['task']) {
    const ids = new Set(items.map((i) => i.row.device!.id));
    host.setRows(
      id,
      host.rows(id).flatMap((r): DeviceRow[] => {
        if (!r.device || !ids.has(r.device.id)) return [r];
        if (!r.library) return [];
        return [
          task === 'change'
            ? {
                ...r,
                status: 'same',
                will: 'nothing',
                both: null,
                proof: 'full',
                whole: true,
                device: { ...r.library, id: r.device.id },
              }
            : {
                ...r,
                status: 'only-library',
                goes: 'refused',
                will: 'nothing',
                both: null,
                missing: [],
                proof: null,
                device: null,
              },
        ];
      }),
    );
  }

  function putBack(id: string, items: Item[]) {
    const all = [...host.rows(id)];
    for (const { row } of items) {
      const at = all.findIndex(
        (r) => row.library && r.library?.id === row.library.id,
      );
      if (at < 0) all.push(row);
      else all[at] = row;
    }
    host.setRows(id, all);
  }

  function keep(of: Doing, paused: boolean, undone = false) {
    const card = {
      job: MOCK_OUT_JOB,
      device: of.id,
      nickname: find(of.id).nickname,
      games: of.done
        .filter((i) => i.kept)
        .map((i) => ({
          title: i.title,
          system: i.row.system_id,
          bytes: i.row.device!.bytes,
          only_copy: !i.row.library,
        })),
      lost: 0,
      unnamed: 0,
      paused,
      undone,
      created_at: '2026-12-26T18:15:00Z',
    };
    const sum = (games: typeof card.games) =>
      games.reduce((n, g) => n + g.bytes, 0);
    const had = kept.find((k) => k.job === MOCK_OUT_JOB);
    kept = kept.filter((k) => k.job !== MOCK_OUT_JOB);
    if (undone && had) kept.unshift({ ...had, paused, undone });
    else if (card.games.length > 0)
      kept.unshift({
        ...card,
        bytes: sum(card.games),
        only_bytes: sum(card.games.filter((g) => g.only_copy)),
      });
  }

  const FAILS: ChangeWhy[] = [
    { kind: 'out', why: 'in-use' },
    { kind: 'out', why: 'changed' },
    { kind: 'out', why: 'library-changed' },
  ];

  async function run(now: Doing) {
    const { id, task } = now;
    const again = now.done.length > 0;
    const todo = now.left;
    const base = host.blank(id, 'copy', todo.length, task);
    const size = (i: Item) => i.row.device!.bytes;
    const total = todo.reduce((n, i) => n + size(i), 0);
    const went: Item[] = [];
    let bytes = 0;
    let paused: DeviceCopyEnd['paused'] = null;
    for (const [at, item] of todo.entries()) {
      say({ ...base, game: at + 1, title: item.title, bytes, total });
      await host.tick();
      while (scenario === 'out-slow' && at === 2 && !stopped)
        await new Promise((r) => setTimeout(r, 25));
      if (stopped) paused = { kind: 'stopped' };
      else if (!again && at === 2 && scenario === 'out-unplugged')
        paused = { kind: 'card' };
      else if (!again && at === 2 && scenario === 'out-computer-full')
        paused = { kind: 'computer-full' };
      if (paused) break;
      bytes += size(item);
      went.push(item);
    }
    const bad =
      scenario === 'out-failed' && !again
        ? went.splice(0, Math.min(FAILS.length, went.length - 1))
        : [];
    if (!paused) {
      say({ ...base, game: todo.length, state: 'finishing', bytes, total });
      await host.tick();
    }
    takeOff(id, went, task);
    const left = paused ? todo.slice(went.length) : [];
    const end: Doing = { ...now, done: [...now.done, ...went], left };
    keep(end, paused !== null);
    job = paused ? end : null;
    past = paused ? null : end;
    if (paused?.kind === 'card')
      host.set(id, { state: 'offline', path: null, connected_since: null });
    settle();
    say({
      ...base,
      game: todo.length,
      state: 'ended',
      bytes,
      total,
      end: {
        ...host.noEnd,
        job: MOCK_OUT_JOB,
        task,
        of: end.done.length + left.length + bad.length,
        done: end.done.map((i) => i.title),
        kept: end.done.filter((i) => i.kept).length,
        not_taken: bad.map((i, at) => ({ title: i.title, why: FAILS[at]! })),
        stayed:
          scenario === 'out-failed'
            ? [went[0]!.row.device!.rel_path.replace(/\.\w+$/, '.cue')]
            : [],
        change_pictures_failed:
          scenario === 'out-failed' && task === 'change' ? 1 : 0,
        lists_failed:
          scenario === 'out-failed'
            ? [{ title: 'gba', why: 'unsaved-list' }]
            : [],
        left: left.length,
        paused,
      },
    });
    host.tell();
  }

  const NOT_BACK: BackWhy[] = [
    { kind: 'nowhere' },
    { kind: 'name-taken' },
    { kind: 'away', root_id: 'root-2' },
  ];

  async function undo(now: Doing) {
    const { id, task } = now;
    const all = now.done;
    const base = host.blank(id, 'undo', all.length, task);
    let looked = all;
    for (const [at, item] of all.entries()) {
      say({ ...base, game: at + 1, title: item.title });
      await host.tick();
      if (stopped && at + 1 < all.length) {
        looked = all.slice(0, at + 1);
        break;
      }
    }
    const cut = looked.length < all.length;
    const stays =
      scenario === 'out-undone-partly' && !cut && all.length > 3
        ? looked.slice(0, NOT_BACK.length)
        : [];
    const back = looked.filter((i) => !stays.includes(i));
    putBack(id, back);
    const rest = all.filter((i) => !back.includes(i));
    const end: Doing = {
      ...now,
      done: rest,
      left: [],
      undoing: cut,
      back: now.back + back.length,
    };
    keep(now, cut, !cut && rest.length === 0);
    job = cut ? end : null;
    past = cut || rest.length === 0 ? null : end;
    settle();
    say({
      ...base,
      game: looked.length,
      state: 'ended',
      end: {
        ...host.noEnd,
        job: MOCK_OUT_JOB,
        task,
        of: all.length,
        done: back.map((i) => i.title),
        not_back: stays.map((i, at) => ({
          title: i.title,
          system: i.row.system_id,
          why: NOT_BACK[at]!,
        })),
        left: cut ? rest.length : 0,
        paused: cut ? { kind: 'stopped' } : null,
      },
    });
    host.tell();
  }

  function begin(task: Doing['task'], id: string, token: string, yes: boolean) {
    idle();
    connected(id);
    const mine = shown;
    shown = null;
    if (!mine || mine.token !== token || mine.id !== id || mine.task !== task)
      throw new BackendError('device-choice-changed');
    if (expires) {
      // One left the card meanwhile.
      expires = false;
      const gone = rowsOf(id, mine.of)[0]!.device!.id;
      host.setRows(
        id,
        host
          .rows(id)
          .flatMap((r) =>
            r.device?.id !== gone
              ? [r]
              : r.library
                ? [{ ...r, device: null, status: 'only-library' as const }]
                : [],
          ),
      );
      return mine;
    }
    if (!host.proven.has(id) && !yes)
      throw new BackendError('device-needs-answer');
    host.proven.add(id);
    stopped = false;
    const ids =
      task === 'remove'
        ? removal(id, mine.of).plan.games.map((g) => g.id)
        : change(id, mine.of.games ?? []).plan.changes.map((c) => c.out.id);
    shown = null;
    const of = new Set(ids);
    const left = there(id)
      .filter((r) => of.has(r.device!.id))
      .sort((a, b) => titleOf(a).localeCompare(titleOf(b)))
      .map(itemOf);
    say(host.blank(id, 'copy', left.length, task));
    void run({ id, task, done: [], left, undoing: false, back: 0 });
    return null;
  }

  const waiting = (id: string) => {
    idle();
    connected(id);
    if (find(id).job) throw new BackendError('device-job-waiting');
  };

  const api: MockDeviceOutApi = {
    async planDeviceRemoval(id, of) {
      await host.tick();
      waiting(id);
      return structuredClone(removal(id, of));
    },
    async applyDeviceRemoval(id, token, saidYes) {
      await host.tick();
      const again = begin('remove', id, token, saidYes);
      return again
        ? { kind: 'expired', plan: removal(id, again.of) }
        : { kind: 'started' };
    },
    async planDeviceChange(id, games) {
      await host.tick();
      waiting(id);
      return structuredClone(change(id, games));
    },
    async applyDeviceChange(id, token, saidYes) {
      await host.tick();
      const again = begin('change', id, token, saidYes);
      return again
        ? { kind: 'expired', plan: change(id, again.of.games ?? []) }
        : { kind: 'started' };
    },
    async keptFiles() {
      await host.tick();
      return structuredClone(kept);
    },
    async emptyKeptFiles(jobs, also) {
      await host.tick();
      idle();
      const mine = kept.filter((k) => jobs.includes(k.job));
      if (mine.some((k) => k.paused))
        throw new BackendError('device-job-waiting');
      const gone = { files: 0, bytes: 0 };
      kept = kept.flatMap((k): KeptCard[] => {
        if (!jobs.includes(k.job)) return [k];
        const stay = also ? [] : k.games.filter((g) => g.only_copy);
        gone.files += k.games.length - stay.length;
        gone.bytes += also ? k.bytes : k.bytes - k.only_bytes;
        if (stay.length === 0) return [];
        return [{ ...k, games: stay, bytes: k.only_bytes }];
      });
      return gone;
    },
  };

  return {
    api,
    isMine: (asked) =>
      asked === MOCK_OUT_JOB || kept.some((k) => k.job === asked),
    history() {
      const of = job ?? past;
      if (!of) return [];
      const d = host.devices().find((x) => x.id === of.id);
      return [
        {
          job: MOCK_OUT_JOB,
          root: '/Volumes/ANBERNIC-2',
          created_at: '2026-12-26T18:15:00Z',
          entries: of.done.length,
          complete: of === past,
          undone: false,
          kind: 'device',
          undoable: true,
          device: {
            task: of.task,
            nickname: 'Mi Anbernic',
            id: d?.id ?? null,
            games: of.undoing ? of.back : of.done.length,
            of: of.undoing
              ? of.back + of.done.length
              : of.done.length + of.left.length,
            undoing: of.undoing,
            pictures: false,
            not_kept: false,
          },
        },
      ];
    },
    stop() {
      stopped = true;
    },
    async go(request, back) {
      await host.tick();
      idle();
      const now = request.job === MOCK_OUT_JOB ? (job ?? past) : null;
      const card = kept.find((k) => k.job === request.job);
      if (!now && !card) throw new BackendError('nothing-to-undo');
      const id = now?.id ?? card!.device!;
      connected(id);
      const said = question !== null && request.token === question;
      question = null;
      if (!said && (back || !host.proven.has(id))) {
        question = host.token();
        const games = back ? (now?.done.length ?? card!.games.length) : null;
        return {
          kind: 'ask',
          token: question,
          question: host.ask(id, games, 0, now?.task ?? 'remove'),
        };
      }
      host.proven.add(id);
      stopped = false;
      if (now) {
        const todo = back ? now.done : now.left;
        say(host.blank(id, back ? 'undo' : 'copy', todo.length, now.task));
        void (back ? undo(now) : run(now));
      } else {
        const all = card!.games;
        card!.undone = true;
        say({
          ...host.blank(id, 'undo', all.length, 'remove'),
          game: all.length,
          state: 'ended',
          end: {
            ...host.noEnd,
            job: card!.job,
            task: 'remove',
            of: all.length,
            done: all.map((g) => g.title),
          },
        });
      }
      return { kind: 'started' };
    },
    finish() {
      past = job ?? past;
      job = null;
      kept = kept.map((k) =>
        k.job === MOCK_OUT_JOB ? { ...k, paused: false } : k,
      );
      settle();
    },
    letGo() {
      shown = null;
      question = null;
    },
  };
}
