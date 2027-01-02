/**
 * Tanda D in the mock backend (spec §7.1): RetroAchievements per game,
 * «Comprobar la biblioteca» with timed progress, and the library copy.
 * Nothing here talks to RetroAchievements: every answer is made up from
 * the open library's games.
 *
 * `?mockRa=none | some | all` picks the achievements start (default
 * `some`: one game of each state, some with progress); `?mockIntegrity=
 * none | some` the integrity start (default `some`: good, bad, unknown and
 * a stale one).
 */
import type { Backend } from '../backend';
import type { GameFactsView } from '../collectionTypes';
import { BackendError } from '../errors';
import type {
  AchievementsView,
  AchievementView,
  CheckDoneEvent,
  CheckProgressEvent,
  CheckScope,
  CheckSummary,
  IntegrityFileView,
  IntegrityView,
  LibraryImportPreviewView,
  RaState,
} from '../libraryDTypes';
import type {
  CredentialKey,
  EntryView,
  LibraryHome,
  LibraryView,
} from '../types';

export type MockRaScenario = 'none' | 'some' | 'all';
export type MockIntegrityScenario = 'none' | 'some';

function param(name: string): string | null {
  try {
    return new URLSearchParams(window.location.search).get(name);
  } catch {
    return null;
  }
}

export function readMockRa(): MockRaScenario {
  const v = param('mockRa');
  return v === 'none' || v === 'all' ? v : 'some';
}

export function readMockIntegrity(): MockIntegrityScenario {
  return param('mockIntegrity') === 'none' ? 'none' : 'some';
}

export interface MockLibraryDHost {
  /** The open library view (library mode), or `null`. */
  view(): LibraryView | null;
  /** Both RetroAchievements credentials are stored. */
  account(): Promise<boolean>;
  /** «Logros» on, «Mostrar insignias» on. */
  achievementSettings(): Promise<{ enabled: boolean; showBadges: boolean }>;
  setCredential(key: CredentialKey, value: string): Promise<unknown>;
  /** Records a good test for the card, as Rust's `ra_connect` does. */
  recordConnected(): Promise<unknown>;
  home(): Promise<LibraryHome>;
  /** How many devices the library has. */
  devices(): Promise<number>;
}

export type MockLibraryDApi = Pick<
  Backend,
  | 'raConnect'
  | 'gameAchievements'
  | 'refreshAchievements'
  | 'achievementBadge'
  | 'onAchievementsChanged'
  | 'startLibraryCheck'
  | 'cancelLibraryCheck'
  | 'onLibraryCheck'
  | 'gameIntegrity'
  | 'libraryExportSize'
  | 'exportLibrary'
  | 'inspectLibraryImport'
  | 'applyLibraryImport'
  | 'undoLibraryImport'
> & {
  /** The tanda D facts of every game, merged into `libraryGameFacts`. */
  facts(): Record<string, Pick<GameFactsView, 'ra' | 'integrity'>>;
};

const DAY = 86_400;
const TOKEN_SECS = 600;
const MOCK_ULID = '00003EMFWR7XB8SDPEHB3K56ZQ';

interface RaRow {
  state: RaState;
  ra_game_id?: number;
  ra_title?: string;
  total?: number;
  points_total?: number;
  earned?: number;
  earned_hardcore?: number;
  points_earned?: number;
  points_earned_hardcore?: number;
  last_unlock?: { title: string; at: number };
  compatible?: string[];
  resolved_at: number;
  progress_at?: number;
  /** The list was asked for (after «Actualizar logros»). */
  listed?: boolean;
}

interface IntegrityRow {
  view: IntegrityView;
}

const ACHIEVEMENT_TITLES = [
  'First Steps',
  'Warp Zone',
  'No Damage',
  'Speed Runner',
  'Collector',
  'Secret Room',
  'Boss Rush',
  'Perfectionist',
];

/** A badge the mock can show offline: a coloured disc with a number. */
function badgeUrl(n: number, locked: boolean): string {
  const hue = (n * 47) % 360;
  const fill = locked ? '#8a8f98' : `hsl(${hue} 62% 46%)`;
  const svg =
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">` +
    `<rect width="64" height="64" rx="10" fill="${fill}"/>` +
    `<text x="32" y="41" font-family="sans-serif" font-size="26" ` +
    `text-anchor="middle" fill="#fff">${n}</text></svg>`;
  return `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
}

export function createMockLibraryD(
  host: MockLibraryDHost,
  raScenario: MockRaScenario = readMockRa(),
  integrityScenario: MockIntegrityScenario = readMockIntegrity(),
  now: () => number = () => Math.floor(Date.now() / 1000),
): MockLibraryDApi {
  let ra: Record<string, RaRow> | null = null;
  let integrity: Record<string, IntegrityRow> | null = null;
  const previews = new Map<string, { at: number; art_bad: number }>();
  let lastImport = false;
  let nextTask = 1;
  let running: { task: number; cancelled: boolean } | null = null;
  const progressListeners = new Set<(e: CheckProgressEvent) => void>();
  const doneListeners = new Set<(e: CheckDoneEvent) => void>();

  /** Games in the library, open or not (Ajustes can open before it). */
  const gameCount = async () =>
    entries().length ||
    (await host.home()).roots.reduce((n, r) => n + r.games, 0);

  async function exportSize(
    withArt: boolean,
    withDevices: boolean,
  ): Promise<number> {
    const n = await gameCount();
    const each = 3 + (withArt ? 180 : 0);
    const own = withDevices ? (await host.devices()) * 700 : 0;
    return (64 + n * each + own) * 1024;
  }

  function entries(): EntryView[] {
    return (host.view()?.entries ?? []).filter((e) => Boolean(e.game_id));
  }

  function entryOf(game: string): EntryView {
    const e = entries().find((x) => x.game_id === game);
    if (!e) throw new BackendError('unknown-game', game);
    return e;
  }

  function offlineLabel(e: EntryView): string | undefined {
    const loc = host.view()?.locations[e.location ?? 0];
    return loc && loc.state !== 'online' ? loc.label : undefined;
  }

  function hasRow(
    i: number,
    title: string,
    earned: number,
    total = 20 + (i % 4) * 6,
  ): RaRow {
    const points = total * 10 + (i % 3) * 5;
    const e = Math.min(earned, total);
    const t = now();
    return {
      state: 'has-achievements',
      ra_game_id: 1000 + i,
      ra_title: title,
      total,
      points_total: points,
      earned: e,
      earned_hardcore: Math.floor(e / 2),
      points_earned: Math.round((points * e) / total),
      points_earned_hardcore: Math.round((points * Math.floor(e / 2)) / total),
      ...(e > 0
        ? {
            last_unlock: {
              title: ACHIEVEMENT_TITLES[i % ACHIEVEMENT_TITLES.length]!,
              at: t - (i + 1) * DAY,
            },
          }
        : {}),
      resolved_at: t - 3 * DAY,
      progress_at: t - 3600,
    };
  }

  function seedRa(): Record<string, RaRow> {
    const out: Record<string, RaRow> = {};
    if (raScenario === 'none') return out;
    const t = now();
    entries().forEach((e, i) => {
      const g = e.game_id!;
      const title = e.name.replace(/\s*\(.*$/, '').trim() || e.name;
      if (raScenario === 'all') {
        out[g] = hasRow(i, title, (i * 7) % 30);
        return;
      }
      switch (i % 8) {
        case 0:
          out[g] = hasRow(i, title, 9);
          break;
        case 1: {
          const r = hasRow(i, title, 24, 24);
          out[g] = {
            ...r,
            last_unlock: { title: 'Perfectionist', at: t - 2 * DAY },
          };
          break;
        }
        case 2:
          out[g] = { state: 'no-achievements', resolved_at: t - DAY };
          break;
        case 3:
          out[g] = {
            state: 'unsupported-version',
            ra_game_id: 2000 + i,
            ra_title: title,
            total: 30,
            points_total: 400,
            compatible: [`${title} (USA)`, `${title} (USA) (Rev 1)`],
            resolved_at: t - DAY,
          };
          break;
        case 4:
          out[g] = { state: 'not-hashed', resolved_at: t - DAY };
          break;
        case 5:
          out[g] = { state: 'unsupported', resolved_at: t - DAY };
          break;
        case 6:
          out[g] = { state: 'unknown-system', resolved_at: t - DAY };
          break;
        default:
          // Never resolved: «sin comprobar».
          break;
      }
    });
    return out;
  }

  function goodView(e: EntryView, at: number): IntegrityView {
    return {
      status: 'good',
      reason: 'dat-match',
      dat: 'No-Intro',
      dat_game: e.name.replace(/\.[^.]+$/, ''),
      checked_at: at,
      files: [{ rel_path: e.rel_path, state: 'ok' }],
    };
  }

  function seedIntegrity(): Record<string, IntegrityRow> {
    const out: Record<string, IntegrityRow> = {};
    if (integrityScenario === 'none') return out;
    const t = now();
    entries().forEach((e, i) => {
      const g = e.game_id!;
      const at = t - (i + 1) * 3600;
      switch (i % 6) {
        case 0:
        case 1:
          out[g] = { view: goodView(e, at) };
          break;
        case 2:
          out[g] = {
            view: {
              status: 'bad',
              reason: 'dat-mismatch',
              dat: 'No-Intro',
              dat_game: e.name.replace(/\.[^.]+$/, ''),
              checked_at: at,
              files: [
                {
                  rel_path: e.rel_path,
                  state: 'mismatch',
                  crc32: '1a2b3c4d',
                  expected_crc32: '9f8e7d6c',
                },
              ],
            },
          };
          break;
        case 3:
          out[g] = {
            view: {
              status: 'unknown',
              reason: 'not-in-dat',
              dat: 'No-Intro',
              checked_at: at,
              files: [{ rel_path: e.rel_path, state: 'unknown' }],
            },
          };
          break;
        case 4:
          out[g] = {
            view: {
              ...goodView(e, at),
              stale: true,
              files: [{ rel_path: e.rel_path, state: 'changed' }],
            },
          };
          break;
        default:
          break;
      }
    });
    return out;
  }

  function raRows(): Record<string, RaRow> {
    ra ??= seedRa();
    return ra;
  }

  function integrityRows(): Record<string, IntegrityRow> {
    integrity ??= seedIntegrity();
    return integrity;
  }

  function list(r: RaRow, badges: boolean): AchievementView[] {
    const total = r.total ?? 0;
    const earned = r.earned ?? 0;
    const t = now();
    return Array.from({ length: total }, (_, i) => {
      const got = i < earned;
      const title =
        i < ACHIEVEMENT_TITLES.length
          ? ACHIEVEMENT_TITLES[i]!
          : `Challenge ${i + 1}`;
      return {
        id: (r.ra_game_id ?? 0) * 100 + i,
        title,
        description: got
          ? 'Earned in a past session.'
          : 'Still waiting to be earned.',
        points: [5, 10, 25, 50][i % 4]!,
        ...(badges ? { badge_url: badgeUrl(i + 1, !got) } : {}),
        ...(got ? { earned_at: t - (i + 1) * DAY } : {}),
        ...(got && i % 2 === 0
          ? { earned_hardcore_at: t - (i + 1) * DAY }
          : {}),
      };
    });
  }

  async function viewOf(game: string): Promise<AchievementsView> {
    const e = entryOf(game);
    const account = await host.account();
    const { enabled, showBadges } = await host.achievementSettings();
    const r = raRows()[game];
    const v: AchievementsView = {
      account,
      enabled,
      state: r?.state ?? 'not-hashed',
    };
    if (offlineLabel(e) !== undefined) v.offline = true;
    if (!r) return v;
    if (r.state !== 'not-hashed' && r.state !== 'unknown-system')
      v.hashed = true;
    const { listed, last_unlock, ...rest } = r;
    Object.assign(v, rest);
    if (r.ra_game_id !== undefined) v.source = 'hash';
    if (!account) {
      // The person's progress goes with the account.
      delete v.earned;
      delete v.earned_hardcore;
      delete v.points_earned;
      delete v.points_earned_hardcore;
      delete v.progress_at;
    } else if (last_unlock) {
      v.last_unlock = {
        ...last_unlock,
        ...(showBadges ? { badge_url: badgeUrl(1, false) } : {}),
      };
    }
    if (account && listed && r.state === 'has-achievements')
      v.achievements = list(r, showBadges);
    return v;
  }

  function inScope(scope: CheckScope): EntryView[] {
    const all = entries();
    switch (scope.kind) {
      case 'all':
        return all;
      case 'games':
        return all.filter((e) => scope.ids.includes(e.game_id!));
      case 'location': {
        const v = host.view();
        const idx = v?.locations.findIndex((l) => l.id === scope.id) ?? -1;
        return all.filter((e) => (e.location ?? 0) === idx);
      }
    }
  }

  const tick = (ms: number) =>
    new Promise<void>((resolve) => setTimeout(resolve, ms));

  async function runCheck(
    task: number,
    games: EntryView[],
    doIntegrity: boolean,
    doRa: boolean,
    dats: boolean,
  ): Promise<void> {
    const summary: CheckSummary = {
      checked: 0,
      good: 0,
      bad: 0,
      unknown: 0,
      offline_skipped: 0,
      ra_hashed: 0,
      cancelled: false,
    };
    const online = games.filter((e) => offlineLabel(e) === undefined);
    summary.offline_skipped = games.length - online.length;
    const rows = integrityRows();
    const send = (e: Omit<CheckProgressEvent, 'task'>) => {
      for (const cb of progressListeners) cb({ task, ...e });
    };
    const DATS = 3;
    for (let i = 0; dats && i < DATS && !running?.cancelled; i += 1) {
      send({ done: i, total: DATS, phase: 'dats' });
      await tick(150);
    }
    for (let i = 0; i < online.length; i += 1) {
      if (running?.task !== task || running.cancelled) {
        summary.cancelled = true;
        break;
      }
      const e = online[i]!;
      // About four seconds for a thousand games, so the bar moves.
      if (i % 20 === 0) {
        send({
          done: i,
          total: online.length,
          current: e.rel_path,
          phase: 'files',
        });
        await tick(80);
      }
      const g = e.game_id!;
      if (doIntegrity) {
        const old = rows[g]?.view;
        const view: IntegrityView =
          old && old.status === 'bad'
            ? { ...old, checked_at: now() }
            : old && old.status === 'unknown'
              ? { ...old, checked_at: now() }
              : goodView(e, now());
        rows[g] = { view };
        if (view.status === 'good') summary.good += 1;
        else if (view.status === 'bad') summary.bad += 1;
        else summary.unknown += 1;
      }
      if (doRa && (raRows()[g]?.state ?? 'not-hashed') === 'not-hashed') {
        raRows()[g] = hasRow(
          entries().findIndex((x) => x.game_id === g),
          e.name.replace(/\s*\(.*$/, '').trim() || e.name,
          3,
        );
        summary.ra_hashed += 1;
      }
      summary.checked += 1;
    }
    if (doRa && !summary.cancelled) {
      send({ done: 0, total: 0, phase: 'achievements' });
      await tick(300);
    }
    if (running?.task === task) running = null;
    for (const cb of doneListeners) cb({ task, summary });
  }

  return {
    async raConnect(user, key) {
      const k = key.trim();
      if (!user.trim() || k.startsWith('bad'))
        throw new BackendError('bad-key');
      if (k.startsWith('offline')) throw new BackendError('offline');
      if (k.startsWith('slow')) throw new BackendError('rate-limited');
      await host.setCredential('retroachievements-api-key', k);
      await host.setCredential('retroachievements-user', MOCK_ULID);
      await host.recordConnected();
      return { name: user.trim() };
    },
    gameAchievements: (game) => viewOf(game),
    async refreshAchievements(game) {
      const e = entryOf(game);
      const { enabled } = await host.achievementSettings();
      if (!enabled)
        throw new BackendError('bad-request', 'achievements are off');
      if (!(await host.account())) throw new BackendError('no-ra-account');
      const rows = raRows();
      const r = rows[game];
      const off = offlineLabel(e);
      if (off !== undefined && (!r || r.state === 'not-hashed'))
        throw new BackendError('location-offline', off);
      await tick(400);
      if (!r || r.state === 'not-hashed') {
        const i = entries().findIndex((x) => x.game_id === game);
        rows[game] = hasRow(
          i,
          e.name.replace(/\s*\(.*$/, '').trim() || e.name,
          3,
        );
      }
      rows[game]!.progress_at = now();
      rows[game]!.listed = true;
      return viewOf(game);
    },
    // The mock's badges are data URLs: nothing asks for one.
    achievementBadge: () =>
      Promise.reject(new BackendError('bad-request', 'not a badge')),
    onAchievementsChanged: async () => () => undefined,
    async startLibraryCheck(scope, doIntegrity, doRa, downloadDats) {
      if (!host.view()?.library) throw new BackendError('no-library');
      if (running) throw new BackendError('busy');
      const task = nextTask;
      nextTask += 1;
      running = { task, cancelled: false };
      const games = inScope(scope);
      const account = await host.account();
      void runCheck(
        task,
        games,
        doIntegrity,
        doRa && account,
        doIntegrity && downloadDats && scope.kind === 'all',
      );
      return { task };
    },
    async cancelLibraryCheck(task) {
      if (running?.task === task) running.cancelled = true;
    },
    async onLibraryCheck(progress, done) {
      progressListeners.add(progress);
      doneListeners.add(done);
      return () => {
        progressListeners.delete(progress);
        doneListeners.delete(done);
      };
    },
    async gameIntegrity(game) {
      const e = entryOf(game);
      const row = integrityRows()[game];
      if (row) return row.view;
      const files: IntegrityFileView[] = [
        { rel_path: e.rel_path, state: 'unknown' },
      ];
      return { files };
    },
    libraryExportSize: exportSize,
    async exportLibrary(withArt, withDevices) {
      const n = await gameCount();
      await tick(300);
      return {
        path: '/Users/demo/Desktop/Mi biblioteca.coverly-library',
        bytes: await exportSize(withArt, withDevices),
        games: n,
        art: withArt ? n : 0,
        devices: withDevices ? await host.devices() : null,
      };
    },
    async inspectLibraryImport(path) {
      if ((await gameCount()) > 0) throw new BackendError('library-not-empty');
      if (/newer/i.test(path)) throw new BackendError('library-newer');
      if (!path.endsWith('.coverly-library') || /bad/i.test(path))
        throw new BackendError('import-format', 'not a library copy');
      const t = now();
      const token = `${t.toString(16)}${Math.floor(Math.random() * 1e8).toString(16)}`;
      const art_bad = /damaged/i.test(path) ? 2 : 0;
      previews.set(token, { at: t, art_bad });
      const preview: LibraryImportPreviewView = {
        token,
        library_name: 'Mi biblioteca',
        created_at: t - 5 * DAY,
        app_version: '0.9.0',
        counts: { games: 812, locations: 3, collections: 6, tags: 4, art: 640 },
        locations: [
          {
            id: 'r-1',
            label: 'TinyExt',
            games: 700,
            state: 'connected',
          },
          {
            id: 'r-2',
            label: 'SD de la portátil',
            games: 100,
            state: 'found',
            path: '/Volumes/SD/Roms',
          },
          { id: 'r-3', label: 'System', games: 12, state: 'offline' },
        ],
        art_bad,
        devices: /devices/i.test(path) ? 3 : null,
        devices_here: await host.devices(),
      };
      return preview;
    },
    async applyLibraryImport(token) {
      const p = previews.get(token);
      previews.delete(token);
      if (!p || now() - p.at > TOKEN_SECS)
        throw new BackendError('import-expired');
      if ((await gameCount()) > 0) throw new BackendError('library-not-empty');
      await tick(500);
      lastImport = true;
      return {
        rebound: 1,
        offline: 1,
        art_copied: 640 - p.art_bad,
        art_skipped: p.art_bad,
        aside:
          '/Users/demo/Library/Application Support/coverly/library/library.sqlite3.replaced-1766000100',
      };
    },
    async undoLibraryImport() {
      if (!lastImport) throw new BackendError('undo-expired');
      lastImport = false;
      return host.home();
    },
    facts() {
      const out: Record<string, Pick<GameFactsView, 'ra' | 'integrity'>> = {};
      for (const [g, r] of Object.entries(raRows())) {
        const pending =
          r.state === 'has-achievements' &&
          r.earned !== undefined &&
          (r.total ?? 0) > 0 &&
          r.earned < (r.total ?? 0);
        const complete =
          r.state === 'has-achievements' &&
          (r.total ?? 0) > 0 &&
          r.earned === r.total;
        out[g] = { ra: { state: r.state, pending, complete } };
      }
      for (const [g, row] of Object.entries(integrityRows())) {
        const v = row.view;
        const missing = v.files.filter((f) => f.state === 'missing').length;
        const changed = v.files.filter((f) => f.state === 'changed').length;
        out[g] = {
          ...(out[g] ?? {}),
          integrity: {
            ...(v.status ? { status: v.status } : {}),
            stale: v.stale === true,
            missing,
            changed,
          },
        };
      }
      return out;
    },
  };
}
