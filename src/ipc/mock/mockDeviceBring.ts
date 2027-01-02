/**
 * Games of a mock device that come to the library, and both directions
 * (devices spec §9 and V36). A scenario says how it goes; the games come from
 * the rows of `mockDevices`.
 */
import type { Backend } from '../backend';
import { NOT_BROUGHT } from '../deviceBringTypes';
import type {
  BothAnswers,
  BringEnd,
  BringGame,
  BringList,
  ConflictAnswer,
  ConflictKind,
  DeviceBothWays,
  DeviceBringGames,
  DeviceConflict,
  DeviceImport,
  NotBrought,
  NotStarted,
} from '../deviceBringTypes';
import type {
  DeviceCopyAnswer,
  DeviceCopyPlan,
  DeviceCopyView,
  DeviceJobRequest,
} from '../deviceCopyTypes';
import type { DeviceRow, DeviceRowsQuery } from '../deviceTypes';
import { BackendError } from '../errors';
import type { JobHistoryItem, OrganizeUndoView } from '../types';
import type { MockOutHost } from './mockDeviceOut';

export const MOCK_BRING_SCENARIOS = [
  'bring',
  // Of the list.
  'bring-left',
  'bring-expired',
  'bring-no-room',
  'bring-large',
  'bring-empty',
  'bring-locked',
  // Of how it ends.
  'bring-slow',
  'bring-two',
  'bring-undo-stops',
  'bring-unplugged',
  'bring-full',
  'bring-failed',
  'bring-undone-kept',
  'bring-undone-away',
  'bring-later',
  // Of a job that stopped before.
  'bring-paused',
  // Both directions.
  'both',
  'both-nothing',
  'both-many',
  'both-12000',
  'both-expired',
  'both-slow',
  'both-changed',
  'both-broke',
] as const;
export type MockBringScenario = (typeof MOCK_BRING_SCENARIOS)[number];

export const MOCK_BRING_JOB = '20270102T101500Z-9e72-0021';
const MOCK_LATER_JOB = '20270102T111500Z-9e72-0022';

export type MockDeviceBringApi = Pick<
  Backend,
  | 'planDeviceImport'
  | 'applyDeviceImport'
  | 'planDeviceBoth'
  | 'applyDeviceBoth'
>;

export interface MockBringHost extends MockOutHost {
  /** What would be copied now. */
  copyPlan(id: string): DeviceCopyPlan;
  /** Copies it, and gives how it ended instead of telling it. */
  copyOnly(id: string, titles: string[]): Promise<DeviceCopyView>;
}

interface Doing {
  id: string;
  done: DeviceRow[];
  left: DeviceRow[];
  /** How many went back, of an undo that stopped. */
  back?: number;
}

const GB = 1_000_000_000;
const NO_LIST: BringList = {
  games: [],
  bytes: 0,
  left: [],
  stays: { saves: 0, licences: 0, bios: 0 },
  places: [],
  large: false,
};
const NO_END: BringEnd = {
  jobs: [MOCK_BRING_JOB],
  of: 0,
  done: [],
  left: [],
  had: 0,
  only_copies: [],
  waiting: 0,
  not_begun: 0,
  paused: null,
  library: null,
  unread: false,
  not_started: null,
  error: null,
  back: null,
  later: 0,
};

const nameOf = (path: string) => path.split('/').at(-1)!;
const titleOf = (r: DeviceRow) => (r.device ?? r.library)!.title;
/** The library has it already: no failure. */
const has = (why: NotBrought) =>
  why.kind === 'in-library' || why.kind === 'other-format';

function whyOf(kind: NotBrought['kind'], r: DeviceRow): NotBrought {
  const path = r.device!.rel_path;
  const root_id = 'root-1';
  switch (kind) {
    case 'in-library':
    case 'other-format':
      return { kind, root_id, path: r.library?.rel_path ?? path };
    case 'location-offline':
    case 'location-read-only':
      return { kind, root_id };
    case 'may-be-there':
    case 'incomplete':
      return { kind, file: null };
    case 'name-taken':
      return { kind, path };
    case 'bad-name':
    case 'too-big':
      return { kind, file: nameOf(path) };
    case 'other-files':
      return { kind, files: 3 };
    default:
      return { kind };
  }
}

function conflictOf(r: DeviceRow): ConflictKind | null {
  if (!r.device) return r.will === 'held' ? 'gone-from-device' : null;
  switch (r.status) {
    case 'incomplete':
      return r.device.incomplete ? 'incomplete' : null;
    case 'only-device':
      if (r.was_in_library) return 'was-in-library';
      return Number(r.device.id.slice(2)) % 69 === 47
        ? 'name-taken'
        : 'only-device';
    case 'changed':
      return r.changed_both ? 'changed-both' : 'changed';
    case 'other-version':
    case 'other-format':
    case 'unsure':
      return r.status;
    default:
      return null;
  }
}

function offersOf(kind: ConflictKind, r: DeviceRow): ConflictAnswer[] {
  const replaces = r.library && !r.library.incomplete && !r.library_offline;
  const put: ConflictAnswer[] = replaces ? ['put-back'] : [];
  const decides = r.will === 'decide' && r.both !== null;
  const keep: ConflictAnswer[] = decides ? ['keep-theirs'] : [];
  const more: Record<ConflictKind, ConflictAnswer[]> = {
    'only-device': ['bring'],
    incomplete: ['bring'],
    'name-taken': ['bring-other-name'],
    'was-in-library': ['bring', 'remove'],
    changed: ['bring-other-name', ...put, ...keep],
    'changed-both': ['bring-other-name', ...put, ...keep],
    'other-version': [
      'bring',
      ...put,
      ...keep,
      ...(decides && r.both === 'yes' ? (['both'] as const) : []),
    ],
    'other-format': [...put, ...keep],
    'gone-from-device': ['copy-again', 'stop-picking'],
    unsure: ['pair'],
  };
  return ['leave', ...more[kind]];
}

export function createMockDeviceBring(host: MockBringHost) {
  const { scenario, find, say, idle, connected } = host;
  let shown:
    | { token: string; id: string; of: DeviceBringGames }
    | { token: string; id: string; said: BothAnswers }
    | null = null;
  let question: string | null = null;
  let expires = scenario === 'bring-expired' || scenario === 'both-expired';
  let stopped = false;
  let job: Doing | null = null;
  let past: Doing | null = null;
  let undone = false;
  /** Games of a second location, that does not begin if the first stops. */
  let rest = 0;
  let later = scenario === 'bring-later';
  const there = (id: string) => host.rows(id).filter((r) => r.device);

  if (scenario === 'bring-paused') {
    const all = there('dev-1').filter((r) => r.status === 'only-device');
    job = { id: 'dev-1', done: all.slice(0, 4), left: all.slice(4) };
    came('dev-1', job.done);
    settle();
  }

  function settle() {
    host.set('dev-1', {
      job: job && {
        job: MOCK_BRING_JOB,
        task: 'bring',
        done: job.back ?? job.done.length,
        of: (job.back ?? 0) + job.done.length + job.left.length + rest,
        undoing: job.back !== undefined,
        pictures: false,
        pictures_left: 0,
        not_begun: rest,
      },
    });
  }

  function rowsOf(id: string, of: DeviceBringGames): DeviceRow[] {
    if (of.filter) {
      const filter: DeviceRowsQuery = { ...of.filter, there: true };
      return host
        .matching(id, filter)
        .filter((r) => !of.except?.includes(r.device!.id));
    }
    const ids = new Set(of.games);
    return there(id).filter(
      (r) => ids.has(r.device!.id) || (r.library && ids.has(r.library.id)),
    );
  }

  function whyNot(r: DeviceRow, at: number, of: DeviceBringGames) {
    if (scenario === 'bring-left' && at < NOT_BROUGHT.length)
      return whyOf(NOT_BROUGHT[at]!, r);
    const id = r.device!.id;
    switch (r.status) {
      case 'same':
        return whyOf(r.proof === 'full' ? 'in-library' : 'may-be-there', r);
      case 'other-format':
      case 'unchecked':
      case 'unsure':
        return whyOf(
          r.status === 'other-format' ? 'other-format' : 'may-be-there',
          r,
        );
      case 'changed':
        return of.other_name?.includes(id) ? null : whyOf('may-be-there', r);
      case 'incomplete':
        return of.also_incomplete?.includes(id) ? null : whyOf('incomplete', r);
      default:
        return conflictOf(r) === 'name-taken' && !of.other_name?.includes(id)
          ? whyOf('name-taken', r)
          : null;
    }
  }

  function gameOf(r: DeviceRow, of: DeviceBringGames): BringGame {
    const d = r.device!;
    const other =
      (of.other_name?.includes(d.id) ?? false) &&
      ['changed', 'name-taken'].includes(conflictOf(r)!);
    const name = nameOf(d.rel_path);
    return {
      id: d.id,
      title: d.title,
      system: r.system_id,
      root_id: 'root-1',
      to: `${r.system_id.toUpperCase()}/${
        other ? name.replace(/(\.\w+)$/, ' (2)$1') : name
      }`,
      files: d.files,
      bytes: d.bytes,
      other_name: other,
      incomplete: d.incomplete,
      is_parts: false,
      may_need: scenario === 'bring-left' && r.system_id === 'psp' ? 2 : 0,
    };
  }

  function list(id: string, of: DeviceBringGames): BringList {
    const rows = rowsOf(id, of);
    const left = rows.flatMap((r, at) => {
      const why = whyNot(r, at, of);
      const { title, id } = r.device!;
      return why ? [{ id, title, system: r.system_id, why }] : [];
    });
    const stay = new Set(left.map((l) => l.id));
    const games = rows
      .filter((r) => !stay.has(r.device!.id))
      .map((r) => gameOf(r, of));
    const bytes =
      scenario === 'bring-large'
        ? 62 * GB
        : games.reduce((n, g) => n + g.bytes, 0);
    const some = games.length > 0;
    return {
      games,
      bytes,
      left,
      stays: some
        ? { saves: Math.ceil(games.length / 4), licences: 0, bios: 0 }
        : NO_LIST.stays,
      places: some
        ? [
            {
              root_id: 'root-1',
              label: 'Juegos',
              path: '/Volumes/Juegos/ROMs',
              needed: Math.ceil(bytes * 1.01),
              free: scenario === 'bring-no-room' ? bytes / 2 : 212 * GB,
            },
          ]
        : [],
      large: bytes >= 50 * GB,
    };
  }

  function planImport(id: string, of: DeviceBringGames): DeviceImport {
    const token = host.token();
    shown = { token, id, of };
    return { token, plan: list(id, of) };
  }

  function planBoth(id: string, said: BothAnswers): DeviceBothWays {
    const found = host.rows(id).flatMap((r) => {
      const conflict = conflictOf(r);
      return conflict ? [{ r, conflict }] : [];
    });
    const offered = new Map<string, ConflictAnswer[]>();
    const conflicts = found.map(({ r, conflict }): DeviceConflict => {
      const side = (r.device ?? r.library)!;
      const offers = offersOf(conflict, r);
      offered.set(side.id, offers);
      const own = said.of_game[side.id];
      const all = said.of_kind[conflict];
      const counts = said.seen?.[conflict]?.includes(side.id) ?? !said.seen;
      const answer =
        own && offers.includes(own)
          ? own
          : !own && all && counts && offers.includes(all)
            ? all
            : 'leave';
      return {
        id: side.id,
        library: r.library?.id ?? null,
        title: side.title,
        system: r.system_id,
        conflict,
        offers,
        answer,
        not_brought:
          conflict === 'other-format' ? whyOf('other-format', r) : null,
      };
    });
    const dropped = Object.entries(said.of_game)
      .filter(([game, a]) => !offered.get(game)?.includes(a))
      .map(([game]) => game)
      .sort();
    const ids = (...of: ConflictAnswer[]) =>
      conflicts.filter((c) => of.includes(c.answer)).map((c) => c.id);
    const games = ids('bring', 'bring-other-name');
    const copy = host.copyPlan(id);
    const token = host.token();
    shown = { token, id, said };
    return {
      token,
      copy: scenario === 'both-nothing' ? nothing(copy.plan) : copy.plan,
      bring:
        games.length > 0
          ? list(id, {
              games,
              other_name: ids('bring-other-name'),
              also_incomplete: games,
            })
          : NO_LIST,
      conflicts,
      other_covers: scenario === 'both-nothing' ? 0 : 7,
      dropped,
      question: scenario === 'both-nothing' ? null : copy.question,
      large: copy.large,
      tried: copy.tried,
    };
  }

  function nothing(plan: DeviceCopyPlan['plan']): DeviceCopyPlan['plan'] {
    return {
      ...plan,
      games: [],
      left: [],
      art: { ...plan.art, covers: 0, others: 0 },
      space: { ...plan.space, games: 0, adds: 0, art: 0, need: 0, short_by: 0 },
    };
  }

  /** The rows, once `rows` came. */
  function came(id: string, rows: DeviceRow[]) {
    const ids = new Set(rows.map((r) => r.device!.id));
    host.setRows(
      id,
      host.rows(id).map((r): DeviceRow =>
        r.device && ids.has(r.device.id) && !r.library
          ? {
              ...r,
              status: 'same',
              proof: 'full',
              whole: true,
              was_in_library: false,
              library: { ...r.device, id: `l-${r.device.id.slice(2)}` },
            }
          : r,
      ),
    );
  }

  function wentBack(id: string, rows: DeviceRow[]) {
    const was = new Map(rows.map((r) => [r.device!.id, r]));
    host.setRows(
      id,
      host.rows(id).map((r) => (r.device && was.get(r.device.id)) || r),
    );
  }

  async function run(
    now: Doing,
    left: BringList['left'],
    first?: DeviceCopyView,
  ) {
    const { id } = now;
    const again = now.done.length > 0;
    if (scenario === 'bring-two' && now.left.length > 3) rest = 1;
    const todo = again ? now.left : now.left.slice(0, now.left.length - rest);
    const base: DeviceCopyView = {
      ...host.blank(id, 'copy', todo.length, 'bring'),
      both: first !== undefined,
    };
    const total = todo.reduce((n, r) => n + r.device!.bytes, 0);
    const went: DeviceRow[] = [];
    let bytes = 0;
    let paused: BringEnd['paused'] = null;
    for (const [at, r] of todo.entries()) {
      say({ ...base, game: at + 1, title: titleOf(r), bytes, total });
      await host.tick();
      while (/-slow$/.test(scenario) && at === 2 && !stopped)
        await new Promise((r) => setTimeout(r, 25));
      if (stopped) paused = { kind: 'stopped' };
      else if (!again && at === 2 && scenario === 'bring-unplugged')
        paused = { kind: 'card' };
      else if (rest > 0 && !again && at === 2) paused = { kind: 'stopped' };
      else if (!again && at === 2 && scenario === 'bring-full')
        paused = { kind: 'full', root_id: 'root-1' };
      if (paused) break;
      bytes += r.device!.bytes;
      went.push(r);
    }
    const bad = scenario === 'bring-failed' && !again ? went.splice(0, 2) : [];
    if (!paused) {
      say({ ...base, game: todo.length, state: 'finishing', bytes, total });
      await host.tick();
    }
    came(id, went);
    const wait = paused ? todo.slice(went.length) : [];
    const end = { id, done: [...now.done, ...went], left: wait };
    job = paused ? end : null;
    past = paused ? null : end;
    undone = false;
    if (paused?.kind === 'card')
      host.set(id, { state: 'offline', path: null, connected_since: null });
    settle();
    const fails = left.filter((l) => !has(l.why));
    const bring: BringEnd = {
      ...NO_END,
      of: end.done.length + wait.length + bad.length + rest,
      done: end.done.map(titleOf),
      left: [
        ...bad.map((r, at) => ({
          title: titleOf(r),
          why: whyOf(at === 0 ? 'unreadable' : 'changed', r),
        })),
        ...fails.map(({ title, why }) => ({ title, why })),
      ],
      had: left.length - fails.length,
      waiting: wait.length + rest,
      not_begun: rest,
      paused,
      library: paused?.kind === 'full' ? 'Juegos' : null,
    };
    say({
      ...base,
      game: todo.length,
      state: 'ended',
      bytes,
      total,
      end: {
        ...(first?.end ?? {
          ...host.noEnd,
          job: MOCK_BRING_JOB,
          task: 'bring',
        }),
        bring,
      },
    });
    host.tell();
    if (!paused) rest = 0;
  }

  async function undo(now: Doing, away: boolean) {
    const { id, done } = now;
    const base = host.blank(id, 'undo', done.length, 'bring');
    say({ ...base, game: 1, title: done[0] ? titleOf(done[0]) : '' });
    await host.tick();
    if (scenario === 'bring-undo-stops' && now.back === undefined) {
      while (!stopped) await new Promise((r) => setTimeout(r, 25));
      const gone = done.slice(0, 2);
      wentBack(id, gone);
      job = { id, done: done.slice(2), left: [], back: gone.length };
      past = null;
      settle();
      say({
        ...base,
        game: gone.length,
        state: 'ended',
        end: {
          ...host.noEnd,
          job: MOCK_BRING_JOB,
          task: 'bring',
          bring: {
            ...NO_END,
            of: done.length,
            paused: { kind: 'stopped' },
            back: {
              nickname: 'Mi Anbernic',
              gone: gone.map(titleOf),
              kept: [],
              not_there: 0,
              waits: [],
              away: false,
              unread: false,
            },
          },
        },
      });
      host.tell();
      return;
    }
    const waits = away ? done : [];
    const kept =
      scenario === 'bring-undone-kept' && !away ? done.slice(0, 2) : [];
    const gone = done.filter((r) => !waits.includes(r) && !kept.includes(r));
    wentBack(id, gone);
    past = { id, done: [...waits, ...kept], left: [] };
    job = null;
    undone = !away && kept.length === 0;
    const wasLater = later ? 1 : 0;
    if (!away) later = false;
    settle();
    say({
      ...base,
      game: done.length,
      state: 'ended',
      end: {
        ...host.noEnd,
        job: MOCK_BRING_JOB,
        task: 'bring',
        bring: {
          ...NO_END,
          of: done.length,
          later: wasLater,
          back: {
            nickname: 'Mi Anbernic',
            gone: gone.map(titleOf),
            kept: kept.map((r, at) => ({
              title: titleOf(r),
              why: at === 0 ? 'only-copy' : 'changed',
            })),
            not_there: 0,
            waits: waits.map(titleOf),
            away,
            unread: false,
          },
        },
      },
    });
    host.tell();
  }

  /** The list `token`, that is no longer on screen. */
  function take(id: string, token: string) {
    idle();
    connected(id);
    const mine = shown;
    shown = null;
    if (!mine || mine.token !== token || mine.id !== id)
      throw new BackendError('device-choice-changed');
    return mine;
  }

  /** One that was going to come left the card meanwhile. */
  function loseOne(id: string, games: BringGame[]) {
    expires = false;
    const gone = games[0]?.id;
    host.setRows(
      id,
      host.rows(id).filter((r) => r.device?.id !== gone || r.library),
    );
  }

  const waiting = (id: string) => {
    idle();
    connected(id);
    if (find(id).job) throw new BackendError('device-job-waiting');
  };

  const begin = (id: string, plan: BringList) => {
    const of = new Set(plan.games.map((g) => g.id));
    return {
      id,
      done: [],
      left: there(id).filter((r) => of.has(r.device!.id)),
    };
  };

  const api: MockDeviceBringApi = {
    async planDeviceImport(id, of) {
      await host.tick();
      waiting(id);
      return structuredClone(planImport(id, of));
    },
    async applyDeviceImport(id, token, large) {
      await host.tick();
      const mine = take(id, token);
      if (!('of' in mine)) throw new BackendError('device-choice-changed');
      let plan = list(id, mine.of);
      if (expires) {
        loseOne(id, plan.games);
        return { kind: 'expired', plan: planImport(id, mine.of) };
      }
      if (plan.games.length === 0) throw new BackendError('bad-request');
      if (plan.places.some((p) => p.free !== null && p.free < p.needed))
        throw new BackendError('no-space', '2/1');
      if (plan.large && !large)
        throw new BackendError('bad-request', 'a copy so large is asked twice');
      stopped = false;
      plan = structuredClone(plan);
      const now = begin(id, plan);
      say(host.blank(id, 'copy', now.left.length, 'bring'));
      void run(now, plan.left);
      return { kind: 'started' };
    },
    async planDeviceBoth(id, answers) {
      await host.tick();
      waiting(id);
      return structuredClone(planBoth(id, structuredClone(answers)));
    },
    async applyDeviceBoth(id, token, saidYes) {
      await host.tick();
      const mine = take(id, token);
      if (!('said' in mine)) throw new BackendError('device-choice-changed');
      const plan = planBoth(id, mine.said);
      shown = null;
      if (expires) {
        loseOne(id, plan.bring.games);
        return { kind: 'expired', plan: planBoth(id, mine.said) };
      }
      if (plan.question && !saidYes)
        throw new BackendError('device-needs-answer');
      const titles = plan.copy.games.map((g) => g.title);
      const now = begin(id, plan.bring);
      if (titles.length + now.left.length === 0) return { kind: 'kept' };
      stopped = false;
      host.proven.add(id);
      const both = true;
      if (titles.length === 0) {
        say({ ...host.blank(id, 'copy', now.left.length, 'bring'), both });
        void run(now, plan.bring.left, {
          ...host.blank(id, 'copy', 0, 'bring'),
          both,
        });
        return { kind: 'started' };
      }
      say({ ...host.blank(id, 'copy', titles.length, 'copy'), both });
      void host.copyOnly(id, titles).then((first) => {
        const end = first.end!;
        const not: NotStarted | null =
          end.paused?.kind === 'stopped'
            ? 'stopped'
            : end.paused
              ? 'copy-stopped'
              : scenario === 'both-changed'
                ? 'changed'
                : null;
        if (now.left.length === 0 || not) {
          const bring =
            now.left.length === 0
              ? null
              : {
                  ...NO_END,
                  jobs: [],
                  of: now.left.length,
                  not_started: not,
                };
          say({ ...first, both, end: { ...end, bring } });
          host.tell();
        } else if (scenario === 'both-broke') {
          const bring: BringEnd = {
            ...NO_END,
            jobs: [],
            of: now.left.length,
            error: { code: 'io', detail: 'broken' },
          };
          say({ ...first, both, end: { ...end, bring } });
          host.tell();
        } else void run(now, plan.bring.left, { ...first, both });
      });
      return { kind: 'started' };
    },
  };

  return {
    api,
    isMine: (asked: string) => asked === MOCK_BRING_JOB,
    history(): JobHistoryItem[] {
      const of = job ?? past;
      if (!of) return [];
      const newer: JobHistoryItem = {
        job: MOCK_LATER_JOB,
        root: '/Volumes/Juegos/ROMs',
        created_at: '2027-01-02T11:15:00Z',
        entries: 3,
        complete: true,
        undone: !later,
        kind: 'organize',
        undoable: true,
      };
      const d = host.devices().find((x) => x.id === of.id);
      return [
        ...(scenario === 'bring-later' ? [newer] : []),
        {
          job: MOCK_BRING_JOB,
          root: '/Volumes/Juegos/ROMs',
          created_at: '2027-01-02T10:15:00Z',
          entries: of.done.length,
          complete: of === past,
          undone,
          kind: 'bring',
          undoable: true,
          device: {
            task: 'bring',
            nickname: 'Mi Anbernic',
            id: d?.id ?? null,
            games: of.done.length,
            of: of.done.length + of.left.length,
            undoing: false,
            pictures: false,
            not_kept: false,
          },
        },
      ];
    },
    stop() {
      stopped = true;
    },
    finish() {
      past = job ?? past;
      job = null;
      settle();
    },
    /** From the history, also of a device that was forgotten. */
    async undoHere(): Promise<OrganizeUndoView> {
      await host.tick();
      idle();
      const of = undone ? null : (job ?? past);
      if (!of) throw new BackendError('nothing-to-undo');
      wentBack(of.id, of.done);
      past = of;
      job = null;
      undone = true;
      settle();
      host.tell();
      return {
        report: [],
        brought: [
          {
            nickname: 'Mi Anbernic',
            gone: of.done.map(titleOf),
            kept: [],
            not_there: 0,
            waits: [],
            away: false,
            unread: false,
          },
        ],
        later_jobs: [],
      };
    },
    async go(
      request: DeviceJobRequest,
      back: boolean,
    ): Promise<DeviceCopyAnswer> {
      await host.tick();
      idle();
      const now = undone ? null : (job ?? past);
      if (!now) throw new BackendError('nothing-to-undo');
      const { id } = now;
      if (!back) {
        connected(id);
        if (now.left.length === 0) throw new BackendError('bad-request');
        stopped = false;
        say(host.blank(id, 'copy', now.left.length, 'bring'));
        void run(now, []);
        return { kind: 'started' };
      }
      const away = scenario === 'bring-undone-away' || find(id).path === null;
      const said = question !== null && request.token === question;
      question = null;
      if (!said) {
        question = host.token();
        return {
          kind: 'ask-back',
          token: question,
          question: {
            nickname: 'Mi Anbernic',
            games: now.done.length,
            away,
            later: later ? [MOCK_LATER_JOB] : [],
          },
        };
      }
      stopped = false;
      say(host.blank(id, 'undo', now.done.length, 'bring'));
      void undo(now, away);
      return { kind: 'started' };
    },
    letGo() {
      shown = null;
      question = null;
    },
  };
}
