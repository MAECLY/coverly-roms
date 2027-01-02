/**
 * «Dispositivos» of the mock backend (devices spec §11): consoles and cards
 * in every state, their reads and their comparison. `?mockDevices=` picks
 * the scenario (default `none`: nothing added). The scenarios of the window
 * «Añadir dispositivo» change what its folder says.
 */
import type { Backend } from '../backend';
import type {
  AddDevice,
  CardFile,
  CardState,
  DeviceAnswers,
  GameOnDevice,
  OverviewCell,
  OverviewLine,
  DeviceCard,
  DeviceChoiceOf,
  DeviceDraft,
  DeviceItem,
  DeviceProbe,
  DeviceProof,
  DeviceQuestion,
  DeviceReadEvent,
  DeviceRow,
  DeviceRows,
  DeviceRowSide,
  DeviceRowsQuery,
  DeviceSeen,
  DeviceStatus,
  DeviceSystemAnswers,
  DeviceSpace,
  DeviceStays,
  DeviceStep,
  DeviceTake,
  DeviceTally,
  DeviceTodo,
  DevicesView,
  FollowedCollection,
  DeviceVolume,
  PickedGames,
  ProfileChoice,
  QuestionWhy,
} from '../deviceTypes';
import { BackendError, toBackendError } from '../errors';
import type { LibraryRoot } from '../types';
import {
  applyDraft,
  ASKED,
  choiceOf,
  cloneRules,
  itemGoes,
  isOwn,
  itemsOf,
  noRules,
  resolve,
  resolveSystem,
  setItem,
  setPart,
  setSystemPart,
  wouldChange,
  type MockRules,
} from './mockDeviceRules';
import { MockTemplates } from './mockDeviceTemplates';
import {
  createMockDeviceCopy,
  MOCK_COPY_SCENARIOS,
  type MockDeviceCopyApi,
} from './mockDeviceCopy';
import { MOCK_BRING_SCENARIOS } from './mockDeviceBring';
import { MOCK_OUT_SCENARIOS } from './mockDeviceOut';
import { MOCK_DEVICE } from './mockLibraryDb';

export const MOCK_DEVICES_SCENARIOS = [
  'none',
  'two',
  // Of all of them in one table.
  'single',
  'three',
  'six',
  'reading',
  'offline',
  'alike',
  'imported',
  'changed',
  'empty',
  'incomplete',
  'unread',
  'links',
  'many-missing',
  'answered',
  'up-to-date',
  'cut-games',
  '12000',
  // Of what goes on it.
  'chosen',
  'no-room',
  'space-unknown',
  'followed',
  // Of the card's own file.
  'file-ask',
  'file-offline',
  'file-unwritten',
  'file-gone',
  'file-full',
  'file-damaged',
  'file-newer',
  'file-foreign',
  'file-answered',
  'file-there',
  'file-locked',
  // Of the window that adds one.
  'boot',
  'unknown-frontend',
  'two-frontends',
  'other-card',
  'same-id',
  'looks-library',
  'anbernic-android',
  'two-cards',
  ...MOCK_COPY_SCENARIOS,
  ...MOCK_OUT_SCENARIOS,
  ...MOCK_BRING_SCENARIOS,
] as const;
export type MockDevicesScenario = (typeof MOCK_DEVICES_SCENARIOS)[number];

export function readMockDevices(): MockDevicesScenario {
  try {
    const v = new URLSearchParams(window.location.search).get('mockDevices');
    return MOCK_DEVICES_SCENARIOS.find((s) => s === v) ?? 'none';
  } catch {
    return 'none';
  }
}

export interface MockDevicesHost {
  /** Unix seconds. */
  now: number;
  tick(): Promise<void>;
  /** The library's roots; empty without a library. */
  roots(): LibraryRoot[];
  /** The ids of the games of the open library. */
  games(): string[];
}

export type MockDevicesApi = Pick<
  Backend,
  | 'listDevices'
  | 'probeDevice'
  | 'addDevice'
  | 'updateDevice'
  | 'forgetDevice'
  | 'deviceCardFile'
  | 'answerDevice'
  | 'readDevice'
  | 'stopDeviceRead'
  | 'deviceComparison'
  | 'checkDeviceGame'
  | 'pairDeviceGame'
  | 'pickDeviceGames'
  | 'decideDeviceGames'
  | 'deviceChoice'
  | 'deviceDraftSpace'
  | 'takeDeviceDraft'
  | 'deviceAnswers'
  | 'setDeviceItem'
  | 'gameOnDevices'
  | 'gamesOnDevices'
  | 'devicesOverview'
  | 'setDeviceRule'
  | 'setDeviceSystemRule'
  | 'setDeviceSystemGoes'
  | 'forgetDeviceSystem'
  | 'forgetDeviceAnswers'
  | 'wholeLibrarySpace'
  | 'takeWholeLibrary'
  | 'preferDeviceRa'
  | 'deviceTemplates'
  | 'applyDeviceTemplate'
  | 'saveDeviceTemplate'
  | 'deleteDeviceTemplate'
  | 'followDeviceCollections'
  | 'onDevices'
  | 'onDeviceRead'
> &
  MockDeviceCopyApi & {
    /** Every request to add one (tests). */
    added: AddDevice[];
  };

const DAY = 86_400;
const MB = 1_000_000;
const GB = 1_000 * MB;
/** The card that is not added yet, in the scenarios of its window. */
export const MOCK_NEW_CARD = '/Volumes/SIN TITULO';
export const MOCK_CARD = '/Volumes/ANBERNIC-2';

/** A card without Coverly's own file. */
const NO_FILE: CardFile = {
  want: 'off',
  state: 'absent',
  written_at: null,
  bytes: 0,
  problem: null,
  examples: [],
};
/** What the card that is not added yet has. */
const ON_NEW: Partial<Record<MockDevicesScenario, CardState>> = {
  'file-there': 'ok',
  'file-newer': 'newer',
  'file-foreign': 'foreign',
};

const PROFILES: readonly ProfileChoice[] = [
  { id: 'anbernic-android', name: 'Anbernic con Android', tried: null },
  { id: 'anbernic-stock', name: 'Anbernic stock', tried: 'RG SP' },
  { id: 'batocera', name: 'Batocera', tried: null },
  { id: 'esde', name: 'ES-DE', tried: null },
  { id: 'garlicos', name: 'GarlicOS', tried: null },
  { id: 'knulli', name: 'Knulli', tried: null },
  { id: 'minui', name: 'MinUI', tried: null },
  { id: 'muos', name: 'muOS', tried: null },
  { id: 'onion', name: 'Onion', tried: null },
  { id: 'retroarch', name: 'RetroArch', tried: null },
];

const FIRST = [
  'Aurora',
  'Bright',
  'Copper',
  'Distant',
  'Ember',
  'Frozen',
  'Glass',
  'Hollow',
  'Iron',
  'Jade',
  'Lunar',
  'Night',
];
const SECOND = [
  'Circuit',
  'Garden',
  'Harbor',
  'Kingdom',
  'Lantern',
  'Orbit',
  'Racers',
  'Tales',
  'Valley',
  'Voyage',
];
const SYSTEMS = [
  ['gba', 'gba', 8 * MB],
  ['snes', 'sfc', 2 * MB],
  ['psx', 'chd', 420 * MB],
  ['megadrive', 'md', MB],
  ['nds', 'nds', 64 * MB],
  ['gb', 'gb', 512_000],
  ['psp', 'cso', 900 * MB],
] as const;

function side(
  who: 'l' | 'd',
  i: number,
  patch: Partial<DeviceRowSide> = {},
): DeviceRowSide {
  const [system, ext, size] = SYSTEMS[i % SYSTEMS.length]!;
  const name = `${FIRST[i % FIRST.length]} ${SECOND[Math.floor(i / FIRST.length) % SECOND.length]}`;
  const round = Math.floor(i / (FIRST.length * SECOND.length));
  const title = round > 0 ? `${name} ${round + 1}` : name;
  return {
    id: `${who}-${i}`,
    title,
    rel_path: `${system}/${title}.${ext}`,
    format: ext,
    files: 1,
    bytes: size + (i % 17) * 12_000,
    incomplete: false,
    ...patch,
  };
}

/** The rows of a device: a bit of everything, or all of one kind. */
function makeRows(
  scenario: MockDevicesScenario,
  now: number,
  count: number,
  /** So that two devices do not have the same. */
  shift = 0,
): DeviceRow[] {
  const proofs: DeviceProof[] = ['prefix', 'declared', 'title', 'full'];
  const chosen = scenario === 'chosen' || scenario === 'space-unknown';
  return Array.from({ length: count }, (_, i): DeviceRow => {
    const s = i + shift;
    // An update whose game is not in the library.
    const alone = scenario === 'chosen' && i === 13;
    const status: DeviceStatus =
      scenario === 'bring-empty'
        ? 'only-device'
        : scenario === 'up-to-date'
          ? 'same'
          : alone
            ? 'only-library'
            : scenario === 'cut-games' && s % 9 === 0
              ? 'incomplete'
              : s % 3 === 0
                ? 'only-library'
                : s % 23 === 1
                  ? 'only-device'
                  : s % 41 === 2
                    ? 'other-format'
                    : s % 43 === 4
                      ? 'other-version'
                      : s % 97 === 22
                        ? 'changed'
                        : s % 59 === 5
                          ? 'unsure'
                          : s % 61 === 7
                            ? 'incomplete'
                            : s % 97 === 8
                              ? 'unchecked'
                              : 'same';
    const both = status !== 'only-library' && status !== 'only-device';
    const cut = status === 'incomplete';
    const library = status === 'only-device' ? null : side('l', i);
    // Of one that was not compared, a file of the card may be it.
    const maybe = status === 'unchecked' && i % 2 === 1;
    let device = status === 'only-library' || maybe ? null : side('d', i);
    if (device && cut)
      device = {
        ...device,
        incomplete: true,
        bytes: Math.floor(device.bytes / 3),
      };
    if (device && status === 'other-format')
      device = {
        ...device,
        format: 'zip',
        rel_path: device.rel_path.replace(/\.\w+$/, '.zip'),
        bytes: Math.floor(device.bytes * 0.7),
      };
    // Some have the name of the library's, so both cannot be there.
    if (device && status === 'other-version' && i % 129 !== 47)
      device = {
        ...device,
        rel_path: device.rel_path.replace(/(\.\w+)$/, ' (Europe)$1'),
      };
    const proof = both && status !== 'unchecked' ? proofs[i % 4]! : null;
    const missing =
      scenario !== 'up-to-date' &&
      ((status === 'same' && i % 11 === 1) || status === 'other-format')
        ? lacking(i)
        : [];
    const everyUpdate = status === 'only-library' && i % 45 === 30;
    const row: DeviceRow = {
      goes: goesAtFirst(status),
      will: 'nothing',
      both: null,
      missing,
      stays: status === 'only-library' && i % 21 === 6 ? staying() : [],
      brings:
        status === 'only-library'
          ? {
              updates: everyUpdate ? 3 : alone || i % 5 === 0 ? 1 : 0,
              dlc: i % 12 === 0 ? 2 : 0,
              mods: 0,
            }
          : tally(missing),
      all_updates: everyUpdate,
      alone,
      collection: null,
      instead: null,
      for_ra: null,
      held_since: null,
      changed_both: false,
      was_in_library: false,
      status,
      proof,
      whole: status === 'same' && i % 2 === 0,
      read_at: device ? (i % 5 === 0 ? now - 10 * DAY : now - 60) : null,
      from_card: false,
      system_id: SYSTEMS[i % SYSTEMS.length]![0],
      library,
      device,
      odd_sheet: status !== 'only-library' && i % 101 === 10,
      by_user: false,
      library_offline: library !== null && i % 71 === 3,
      unread_library: null,
      unread_device: status === 'unchecked' ? side('d', i).rel_path : null,
      also_on:
        status === 'only-library' && i % 15 === 0 ? ['Mi Anbernic SP'] : [],
    };
    if (
      (scenario === 'no-room' && status === 'only-library') ||
      (chosen && i % 24 === 0) ||
      (chosen && row.missing.length > 0 && i % 4 === 1) ||
      (chosen && (status === 'other-version' || maybe))
    )
      row.goes = 'picked';
    else if (scenario === 'chosen' && status === 'only-library' && i % 40 === 9)
      row.held_since = now - 2 * DAY;
    // Twelve to copy, of some systems.
    if (/^(copy|both)/.test(scenario)) {
      row.goes = status === 'only-library' && i < 36 ? 'picked' : row.goes;
      if (scenario === 'copy-left' && (i === 6 || i === 9))
        row.library!.incomplete = true;
      row.brings = tally([]);
      row.stays = [];
    }
    // Removed there, or here, and changed on both sides.
    if (scenario.startsWith('both')) {
      if (status === 'only-library' && i % 40 === 9) {
        row.goes = 'picked';
        row.held_since = now - 2 * DAY;
      }
      row.was_in_library = status === 'only-device' && i % 92 === 1;
      row.changed_both = status === 'changed' && i % 194 === 22;
    }
    // The same game was removed after the user had chosen it.
    if (scenario === 'chosen' && i === 129) row.goes = 'picked';
    // Another version of it is there; and of one that is cut.
    if (scenario === 'chosen' && (i === 48 || i === 72) && row.library) {
      row.instead = `${row.library.title} (Europe)`;
      row.library.incomplete = i === 72;
    }
    return decided(row);
  });
}

/** What was on both sides stays as it is until the user says more. */
function goesAtFirst(status: DeviceStatus): DeviceRow['goes'] {
  return ['same', 'other-format', 'other-version', 'changed'].includes(status)
    ? 'as-is'
    : 'no';
}

const THERE: readonly OverviewCell[] = [
  'same',
  'changed',
  'other-format',
  'other-version',
  'by-user',
  'incomplete',
  'only-device',
];
const MAYBE: readonly OverviewCell[] = ['unsure', 'compare-again'];

/** What goes because the user said so. */
const WANTED: readonly DeviceRow['goes'][] = [
  'picked',
  'collection',
  'everything',
];

function willOf(r: DeviceRow): DeviceRow['will'] {
  if (r.held_since !== null) return 'held';
  // One that stays as it was gets only the mods that were ticked.
  if (r.goes === 'as-is' && r.status === 'same' && r.brings.mods > 0)
    return 'complete';
  if (!WANTED.includes(r.goes) || !r.library) return 'nothing';
  if (r.instead !== null && r.goes === 'picked') return 'decide';
  if (r.status === 'only-library' || !r.device) return 'copy';
  if (r.status !== 'same') return 'decide';
  return r.missing.length > 0 ? 'complete' : 'nothing';
}

/** With what will happen, and whether both may be there. */
function decided(r: DeviceRow, beside = false): DeviceRow {
  const will = willOf(r);
  if (will !== 'decide') return { ...r, will, both: null };
  if (beside) return { ...r, will: 'copy', both: null };
  const name = (s: DeviceRowSide | null) => s?.rel_path.split('/').at(-1);
  const both = r.library?.incomplete
    ? 'broken'
    : ['unsure', 'unchecked'].includes(r.status) && r.proof !== 'full'
      ? 'check-first'
      : name(r.library) === name(r.device)
        ? 'same-name'
        : 'yes';
  return { ...r, will, both };
}

function todoOf(r: DeviceRow): DeviceTodo | null {
  if (r.will === 'copy') return 'to-copy';
  if (r.will === 'complete') return 'to-update';
  if (r.will === 'decide') return 'to-decide';
  if (r.will === 'held') return 'held';
  return r.goes === 'as-is' && r.missing.length > 0 ? 'lacking' : null;
}

/** Taking a whole filter does not ask for what was removed there. */
const takes = (q: DeviceRowsQuery, r: DeviceRow) =>
  r.will !== 'held' || q.todo === 'held';

/** What a game that is there lacks: an update, a DLC or both. */
function lacking(i: number): DeviceItem[] {
  const item = (part: 'updates' | 'dlc', bytes: number): DeviceItem => ({
    part,
    rel: part === 'dlc' ? 'DLC/Extra Stages.nsp' : 'Updates/v1.2.nsp',
    bytes,
    version: part === 'updates' ? '1.2' : null,
    newest: true,
    fit: { kind: 'goes' },
    on_device: false,
  });
  return [
    ...(i % 2 === 0 ? [item('updates', 30 * MB)] : []),
    ...(i % 3 !== 0 ? [item('dlc', 120 * MB)] : []),
  ];
}

const MOD = 280_000;

/** The Mods folder of a game of a console with cartridges. */
function mockMods(r: DeviceRow): DeviceItem[] {
  if (!['snes', 'gba'].includes(r.system_id)) return [];
  const mod = (name: string, kind: DeviceItem['fit']['kind']): DeviceItem => ({
    part: 'mods',
    rel: `Mods/${name}`,
    bytes: MOD,
    version: null,
    newest: false,
    fit: { kind },
    on_device: false,
  });
  return [
    mod('Hard Mode.ips', 'goes'),
    mod('Spanish Translation (v1.1).bps', 'goes'),
    mod('Widescreen (Europe).bps', 'other-rom'),
  ];
}

function tally(items: DeviceItem[]): DeviceTally {
  const of = (part: string) => items.filter((m) => m.part === part).length;
  return { updates: of('updates'), dlc: of('dlc'), mods: of('mods') };
}

/** What the emulator of the device installs by itself. */
function staying(): DeviceItem[] {
  return [
    {
      part: 'updates',
      rel: 'Updates/v1.1.pkg',
      bytes: 40 * MB,
      version: '1.1',
      newest: true,
      fit: { kind: 'installed-in-emulator' },
      on_device: false,
    },
  ];
}

/** What goes with some rows, and what stays in the library. */
function sums(rows: DeviceRow[]) {
  const stays: DeviceStays = {};
  const brings: DeviceTally = { updates: 0, dlc: 0, mods: 0 };
  for (const r of rows) {
    brings.updates += r.brings.updates;
    brings.dlc += r.brings.dlc;
    brings.mods += r.brings.mods;
    for (const m of r.stays) {
      if (m.fit.kind === 'goes') continue;
      const t = (stays[m.fit.kind] ??= { updates: 0, dlc: 0, mods: 0 });
      t[m.part === 'updates' ? 'updates' : 'dlc'] += 1;
    }
  }
  return {
    brings,
    stays,
    all_updates: rows.filter((r) => r.all_updates).length,
  };
}

/** What a device answers, in the core's order. */
const PARTS = [
  'updates',
  'dlc',
  'art',
  'demo',
  'cheats',
  ...[
    'soundtrack',
    'manuals',
    'artwork',
    'videos',
    'themes',
    'guides',
    'root',
  ].map((e) => `extras:${e}`),
];

/** What the collections of `mockCollections` hold, for a device. */
const MOCK_FOLLOWED: Record<
  string,
  { name: string; pending?: boolean; has(i: number): boolean }
> = {
  'c-favorites': { name: '', has: (i) => i % 9 === 0 },
  'c-anbernic': { name: 'Para la Anbernic', has: (i) => i % 6 === 0 },
  'c-rpg': { name: 'RPG pendientes', has: (i) => i % 10 === 3 },
  'c-snes-nocover': {
    name: 'SNES sin portada',
    pending: true,
    has: () => false,
  },
};

function clone<T>(v: T): T {
  return JSON.parse(JSON.stringify(v)) as T;
}

export function createMockDevices(
  host: MockDevicesHost,
  scenario: MockDevicesScenario = readMockDevices(),
): MockDevicesApi {
  const { now } = host;
  const onView = new Set<(v: DevicesView) => void>();
  const onRead = new Set<(e: DeviceReadEvent) => void>();
  /** The ones that go beside the version that is there. */
  const beside = new Set<string>();
  const rows = new Map<string, DeviceRow[]>();
  const added: AddDevice[] = [];
  /** What each device says of what goes, and what each row may bring. */
  const ruled = new Map<string, MockRules>();
  const templates = new MockTemplates();
  const brought = new Map<string, DeviceItem[]>();
  const systems = new Map<string, string>();
  const rulesOf = (id: string): MockRules => {
    const own = ruled.get(id) ?? noRules((g) => systems.get(g) ?? '');
    ruled.set(id, own);
    return own;
  };
  const mayBring = (id: string) => (r: DeviceRow) =>
    brought.get(`${id}|${r.library?.id}`) ?? [];
  /** The mods of a game that are ticked for a device. */
  const ticked = new Map<string, string>();
  const modsOf = (r: DeviceRow): DeviceItem[] =>
    r.library && !r.alone ? mockMods(r) : [];
  /** The collections each device follows. */
  const follows = new Map<string, string[]>();
  if (scenario === 'followed')
    follows.set('dev-1', ['c-anbernic', 'c-snes-nocover']);
  /** The reads under way; one that is not here any more stops. */
  const reading = new Map<string, symbol>();
  let nextId = 1;
  const looks = 0;

  const card = (patch: Partial<DeviceCard>): DeviceCard => ({
    id: 'dev-1',
    nickname: 'Mi Anbernic',
    icon: 'handheld',
    profile_id: 'anbernic-android',
    state: 'connected',
    path: MOCK_CARD,
    games: 0,
    free: 18 * GB,
    total: 64 * GB,
    last_read_at: now - 60,
    connected_since: now - 120,
    answered: false,
    question: null,
    unknown_folders: [],
    skipped_links: [],
    unread_files: [],
    unread_library: [],
    problem: null,
    places: [
      { role: 'roms', emulator: '', rel_path: 'Roms' },
      { role: 'saves', emulator: 'RetroArch', rel_path: 'RetroArch/saves' },
    ],
    systems: [],
    card_file: patch.path === null ? { ...NO_FILE, state: null } : NO_FILE,
    job: null,
    not_kept: [],
    ...patch,
  });
  const KEPT: CardFile = {
    ...NO_FILE,
    want: 'on',
    state: 'ok',
    written_at: now - 2 * DAY,
    bytes: 1.6 * MB,
  };
  const ayaneo = card({
    id: 'dev-2',
    nickname: 'Mi Ayaneo',
    icon: 'nds',
    profile_id: 'esde',
    state: 'offline',
    path: null,
    free: 212 * GB,
    total: 512 * GB,
    last_read_at: now - 10 * DAY,
    connected_since: null,
    places: [{ role: 'roms', emulator: '', rel_path: 'ROMs' }],
    card_file: { ...KEPT, state: null, written_at: null, bytes: null },
  });
  const ask = (
    why: QuestionWhy,
    patch: Partial<DeviceQuestion> = {},
  ): Partial<DeviceCard> => ({
    state: 'needs-answer',
    connected_since: null,
    last_read_at: now - 10 * DAY,
    question: {
      why,
      path: MOCK_CARD,
      found: null,
      sample: null,
      options: [
        {
          device_id: 'dev-1',
          nickname: 'Mi Anbernic',
          last_seen_at: now - 10 * DAY,
        },
      ],
      ...patch,
    },
  });

  function initial(): DeviceCard[] {
    switch (scenario) {
      case 'none':
      case 'boot':
      case 'unknown-frontend':
      case 'two-frontends':
      case 'looks-library':
      case 'anbernic-android':
        return [];
      case 'offline':
        return [
          card({
            state: 'offline',
            path: null,
            connected_since: null,
            last_read_at: now - 10 * DAY,
          }),
        ];
      case 'reading':
        return [card({ state: 'reading' }), ayaneo];
      case 'alike': {
        const options = [
          {
            device_id: 'dev-1',
            nickname: 'Mi Anbernic',
            last_seen_at: now - 10 * DAY,
          },
          {
            device_id: 'dev-2',
            nickname: 'Mi Ayaneo',
            last_seen_at: now - 3 * DAY,
          },
        ];
        return [card(ask('alike', { options })), ayaneo];
      }
      case 'imported':
        return [card(ask('imported')), ayaneo];
      case 'changed':
        return [card(ask('changed-a-lot', { found: 12, sample: 64 }))];
      case 'empty':
        return [card({}), ayaneo];
      case 'single':
        return [card({})];
      case 'three':
      case 'six': {
        const more = (n: number, nickname: string, icon: string) =>
          card({
            ...ayaneo,
            id: `dev-${n}`,
            nickname,
            icon,
            last_read_at: n === 3 ? null : now - n * DAY,
          });
        return [
          card({}),
          ayaneo,
          more(3, 'RG Rotate', 'gba'),
          ...(scenario === 'three'
            ? []
            : [
                more(4, 'Miyoo del viaje', 'gb'),
                more(5, 'Steam Deck', 'psp'),
                more(
                  6,
                  'La consola de la sala con la tarjeta grande de mi hermana',
                  'snes',
                ),
              ]),
        ];
      }
      case 'incomplete':
        return [
          card({
            last_read_at: now - 10 * DAY,
            problem: {
              code: 'device-incomplete',
              detail: { folders: ['Roms/PS', 'Roms/GBA'] },
            },
          }),
        ];
      case 'links':
        return [card({ skipped_links: ['Roms/GBA', 'Roms/SFC/Hacks'] })];
      case 'unread':
        return [
          card({
            unread_files: ['Roms/GBA/Juego 01.gba', 'Roms/PS/Juego 02.chd'],
            unread_library: ['PS1/Juego 03.chd'],
          }),
        ];
      case 'many-missing':
        return [
          card({
            last_read_at: now - 10 * DAY,
            problem: {
              code: 'device-many-missing',
              detail: { missing: 60, before: 210 },
            },
          }),
        ];
      case 'answered':
        return [card({ answered: true })];
      case 'file-ask':
        return [card({ card_file: { ...NO_FILE, want: 'ask' } })];
      case 'file-unwritten':
        return [card({ card_file: { ...NO_FILE, want: 'on' } })];
      case 'file-offline':
        return [
          card({
            state: 'offline',
            path: null,
            connected_since: null,
            card_file: { ...KEPT, state: null, written_at: null, bytes: null },
          }),
        ];
      case 'file-gone':
        return [card({ card_file: { ...KEPT, state: 'gone', bytes: 0 } })];
      case 'file-full':
        return [card({ card_file: { ...KEPT, problem: 'full' } })];
      case 'file-damaged':
        return [
          card({
            card_file: { ...KEPT, state: 'damaged', problem: 'read-only' },
          }),
        ];
      case 'file-newer':
      case 'file-foreign':
        return [
          card({
            card_file: {
              ...KEPT,
              state: scenario === 'file-newer' ? 'newer' : 'foreign',
            },
          }),
        ];
      case 'file-answered':
        return [
          card({
            answered: true,
            card_file: {
              ...NO_FILE,
              want: 'ask',
              examples: ['Aurora Circuit', 'Bright Garden', 'Copper Harbor'],
            },
          }),
        ];
      default:
        return [
          card({
            ...(scenario === 'chosen' && { profile_id: 'muos' }),
            ...(scenario === 'no-room' && { free: 9 * GB }),
            ...(scenario === 'space-unknown' && { free: null, total: null }),
            unknown_folders:
              scenario === 'two' ? ['Mis juegos de PS1', 'Homebrew'] : [],
            card_file: scenario === 'two' ? KEPT : NO_FILE,
            ...(scenario === 'copy-paused-offline' && {
              state: 'offline' as const,
              path: null,
              connected_since: null,
            }),
          }),
          ...(scenario === 'up-to-date' ? [] : [ayaneo]),
        ];
    }
  }

  const many = scenario === 'three' || scenario === 'six';
  let devices = initial();
  for (const d of devices) {
    const count =
      scenario === 'empty' && d.id === 'dev-1'
        ? 0
        : scenario === '12000' || scenario === 'both-12000'
          ? 12_000
          : scenario === 'both-many'
            ? 2_400
            : 320;
    rows.set(
      d.id,
      makeRows(scenario, now, count, many ? devices.indexOf(d) * 7 : 0).flatMap(
        (made, i) => {
          // Of one that was never read, only what the library has.
          const r: DeviceRow =
            d.last_read_at === null
              ? {
                  ...made,
                  status: 'only-library',
                  goes: goesAtFirst('only-library'),
                  device: null,
                }
              : made;
          if (d.last_read_at === null && !r.library) return [];
          if (r.library) {
            brought.set(`${d.id}|${r.library.id}`, itemsOf(r, i));
            systems.set(r.library.id, r.system_id);
          }
          return settle(d.id, r);
        },
      ),
    );
  }

  /** The first followed collection that has it. */
  function collectionOf(id: string, r: DeviceRow): string | null {
    const has = (c: string) =>
      MOCK_FOLLOWED[c]?.has(Number(r.library?.id.slice(2)));
    if (!r.library || r.alone) return null;
    return (follows.get(id) ?? []).find(has) ?? null;
  }

  /** What goes by itself, and what will happen. */
  function settle(id: string, r: DeviceRow): DeviceRow {
    const by = collectionOf(id, r);
    const free = ['no', 'system-no', 'collection', 'everything'].includes(
      r.goes,
    );
    const alike = r.library && !r.alone && rulesOf(id).all;
    const goes = !free
      ? r.goes
      : r.library && !r.alone && rulesOf(id).off.has(r.system_id)
        ? 'system-no'
        : by !== null
          ? 'collection'
          : alike
            ? 'everything'
            : 'no';
    const now = { ...r, goes, collection: goes === 'collection' ? by : null };
    if (r.library && !r.alone) {
      const rules = rulesOf(id);
      const game = r.library.id;
      const wanted = mayBring(id)(r).filter((i) => itemGoes(rules, game, i));
      const mod = ticked.get(`${id}|${game}`);
      wanted.push(...modsOf(r).filter((i) => i.rel === mod));
      now.brings = tally(wanted);
      if (r.device) now.missing = wanted;
      now.all_updates = r.all_updates && now.brings.updates > 1;
    }
    return decided(now, beside.has(`${id}|${r.library?.id}`));
  }

  /** Stores a draft; how many kept their own answer. */
  function take(id: string, draft: DeviceDraft): number {
    const kept = applyDraft(rulesOf(id), draft, (g) => bringOf(id, g));
    const games = new Set(draft.games);
    rows.set(
      id,
      (rows.get(id) ?? []).map((r) => {
        const mine = r.library !== null && games.has(r.library.id);
        const stays =
          draft.keep && ['collection', 'everything'].includes(r.goes);
        const picked = { ...r, goes: 'picked' as const, held_since: null };
        return settle(id, mine && !stays ? picked : r);
      }),
    );
    return kept;
  }

  function outcome(now: DeviceRow[]): PickedGames {
    const doing = (will: DeviceRow['will']) =>
      now.filter((r) => r.will === will).length;
    const { stays, all_updates } = sums(now);
    return {
      games: now.length,
      freed: 0,
      refused: 0,
      kept_own: 0,
      to_copy: doing('copy'),
      to_update: doing('complete'),
      waiting: doing('decide'),
      stays,
      all_updates,
      seen: null,
    };
  }

  const stampNow = (id: string, q: DeviceRowsQuery) =>
    stampOf(
      matching(id, q).shown.filter((r) => r.library !== null && !r.alone),
    );
  /** The stamp of the ticked filter once `say` is done, when it was the one
   * that was seen. */
  function watching(id: string, seen: DeviceSeen | undefined, say: () => void) {
    const same = !!seen && stampNow(id, seen.query) === seen.stamp;
    say();
    return same ? stampNow(id, seen.query) : null;
  }

  /** The games that are named, or the ones of a filter. */
  function namedBy(id: string, of: DeviceChoiceOf): Set<string> {
    if ('games' in of) return new Set(of.games.map((g) => gameOf(id, g)));
    const { query, stamp, except } = of.filter;
    const found = matching(id, query).shown.filter(
      (r) => r.library !== null && !r.alone,
    );
    const left = found.filter((r) => !takes(query, r));
    if (stampOf(found) !== stamp)
      throw new BackendError('device-choice-changed');
    const games = new Set(found.map((r) => r.library!.id));
    for (const g of except) games.delete(g);
    for (const r of left) games.delete(r.library!.id);
    return games;
  }

  /** What a device says changed: everything is worked out again. */
  const settleAll = (id: string) =>
    rows.set(
      id,
      (rows.get(id) ?? []).map((r) => settle(id, r)),
    );

  function answersOf(id: string): DeviceAnswers {
    const rules = rulesOf(id);
    const d = find(id);
    const extras = [...rules.device.keys()].filter((p) => !PARTS.includes(p));
    const own = (rows.get(id) ?? []).flatMap((r) => {
      const game = r.library ? rules.games.get(r.library.id) : undefined;
      const refused = r.goes === 'refused';
      if (!r.library || (!game && !refused)) return [];
      return [
        {
          id: r.library.id,
          title: r.library.title,
          system_id: r.system_id,
          refused,
          parts: [...(game?.parts ?? [])],
          items: game?.items.size ?? 0,
        },
      ];
    });
    const said = d.systems.find((s) => s.system_id === 'switch')?.emulator;
    return {
      take_all: rules.all,
      prefer_ra: rules.ra,
      parts: [...PARTS, ...extras].map((p) => [p, resolve(rules, null, p)]),
      systems: systemsOf(id),
      own: own.sort((a, b) => a.title.localeCompare(b.title)),
      emulators:
        scenario === 'chosen' || said
          ? [
              {
                system_id: 'switch',
                said: said ?? null,
                may_be: [
                  ['eden', 'Eden'],
                  ['ryujinx', 'Ryujinx'],
                ],
                games: said ? 0 : 3,
              },
            ]
          : [],
    };
  }

  /** The systems of the library, and what each one answers. */
  function systemsOf(id: string): DeviceSystemAnswers[] {
    const rules = rulesOf(id);
    const all = (rows.get(id) ?? []).filter((r) => r.library && !isOff(id, r));
    const ids = new Set([
      ...all.map((r) => r.system_id),
      ...rules.systems.keys(),
      ...rules.off,
    ]);
    return [...ids].sort().map((system) => {
      const mine = all.filter((r) => r.system_id === system);
      const part = (p: string): DeviceSystemAnswers['parts'][number] => {
        const stay = mine.flatMap((r) => r.stays.filter((i) => i.part === p));
        const go = mine.filter((r) =>
          bringOf(id, r.library!.id).some((i) => i.part === p),
        ).length;
        const why = go === 0 ? (stay[0]?.fit.kind ?? null) : null;
        const games = p === 'art' ? mine.length : go + stay.length;
        return { part: p, ...resolveSystem(rules, system, p), games, why };
      };
      return {
        system_id: system,
        games: mine.length,
        goes: !rules.off.has(system),
        parts: ['updates', 'dlc', 'art', 'demo'].map(part),
        own: [...(rules.systems.get(system) ?? [])],
      };
    });
  }

  /** The mock's library names its games in another way: any of them is
   * one of the rows, always the same. */
  function rowOf(id: string, game: string): DeviceRow | undefined {
    const mine = (rows.get(id) ?? []).filter((r) => r.library);
    const all = mine.filter((r) => !r.alone);
    const same = mine.find((r) => r.library!.id === game);
    const n = [...game].reduce((h, c) => (h * 31 + c.charCodeAt(0)) >>> 0, 7);
    return same ?? all[n % all.length];
  }

  const gameOf = (id: string, game: string) => {
    const row = rowOf(id, game);
    if (!row) throw new BackendError('bad-request', 'unknown device or game');
    return row.library!.id;
  };
  const bringOf = (id: string, game: string) =>
    brought.get(`${id}|${game}`) ?? [];
  const isOff = (id: string, r: DeviceRow) =>
    find(id).systems.some(
      (s) => s.system_id === r.system_id && s.accepted === false,
    );

  function sheetOf(d: DeviceCard, game: string): GameOnDevice | null {
    const r = rowOf(d.id, game);
    if (!r) return null;
    const id = r.library!.id;
    const rules = rulesOf(d.id);
    const items = mayBring(d.id)(r);
    const here = new Set(items.map((i) => i.rel));
    const said = [...(rules.games.get(id)?.items.keys() ?? [])];
    const by = followed(d.id).find((c) => c.id === r.collection);
    return {
      device_id: d.id,
      nickname: d.nickname,
      by: by ? { name: by.name, system_key: by.system_key } : null,
      goes: r.goes,
      will: r.will,
      there: r.device !== null,
      collection: r.collection,
      own: isOwn(rules, id) || r.goes === 'refused',
      system_id: r.system_id,
      system_says: rules.systems.has(r.system_id) || rules.off.has(r.system_id),
      alone: false,
      parts: ASKED.map((p) => [p, resolve(rules, id, p)]),
      items: [
        ...[...items, ...r.stays].map((i) => ({
          ...i,
          take: itemGoes(rules, id, i),
        })),
        ...modsOf(r).map((i) => ({
          ...i,
          take: ticked.get(`${d.id}|${id}`) === i.rel,
        })),
      ],
      mods_away: false,
      gone: said.filter((rel) => !here.has(rel)),
      unsure:
        r.goes === 'no' &&
        followed(d.id).some((c) => c.pending || c.unknown > 0),
      instead: r.instead,
      held_since: r.held_since,
      art_place: space(d.id).art_place,
    };
  }

  function followed(id: string): FollowedCollection[] {
    const all = rows.get(id) ?? [];
    return (follows.get(id) ?? []).map((c) => ({
      id: c,
      name: MOCK_FOLLOWED[c]?.name ?? '',
      system_key: c === 'c-favorites' ? ('favorites' as const) : null,
      games: all.filter(
        (r) =>
          r.library && MOCK_FOLLOWED[c]?.has(Number(r.library.id.slice(2))),
      ).length,
      unknown: 0,
      pending: MOCK_FOLLOWED[c]?.pending ?? false,
    }));
  }

  /** What copying takes, of all that goes. */
  function space(id: string): DeviceSpace {
    const d = find(id);
    const all = rows.get(id) ?? [];
    const go = all.filter((r) => r.will === 'copy' || r.will === 'complete');
    const of = new Map<string, number>();
    for (const r of go) {
      const bytes =
        r.will === 'copy'
          ? r.library!.bytes +
            r.brings.updates * 30 * MB +
            r.brings.dlc * 120 * MB +
            r.brings.mods * MOD
          : r.missing
              .filter((m) => r.goes !== 'as-is' || m.part === 'mods')
              .reduce((n, m) => n + m.bytes, 0);
      of.set(r.system_id, (of.get(r.system_id) ?? 0) + bytes);
    }
    const adds = [...of.values()].reduce((a, b) => a + b, 0);
    const known = d.profile_id !== 'anbernic-android';
    const art = known ? go.length * 300_000 : 0;
    const need = go.length > 0 ? adds + art + 100 * MB : 0;
    return {
      games: go.length,
      adds,
      art,
      art_place: known ? 'card' : 'unknown',
      need,
      free: d.free,
      total: d.total,
      short_by: d.free === null ? 0 : Math.max(0, need - d.free),
      systems: [...of].sort((a, b) => b[1] - a[1]),
      sure: go.every((r) => r.status !== 'unchecked'),
      waiting: all.filter((r) => r.will === 'decide').length,
    };
  }

  function volumes(): DeviceVolume[] {
    const taken = new Set(devices.map((d) => d.path));
    const volume = (patch: Partial<DeviceVolume>): DeviceVolume => ({
      path: MOCK_NEW_CARD,
      label: 'SIN TITULO',
      total: 64 * GB,
      profile_id: 'muos',
      boot: false,
      games_first: true,
      ...patch,
    });
    const list = [
      volume({
        path: MOCK_DEVICE,
        label: 'ANBERNIC',
        profile_id: 'anbernic-stock',
      }),
    ];
    if (scenario !== 'none')
      list.unshift(
        volume({
          profile_id:
            scenario === 'unknown-frontend' ||
            scenario === 'two-frontends' ||
            scenario === 'anbernic-android'
              ? null
              : 'muos',
        }),
      );
    if (scenario === 'boot' || scenario === 'two')
      list.push(
        volume({
          path: '/Volumes/BATOCERA',
          label: 'BATOCERA',
          total: 256 * MB,
          profile_id: null,
          boot: true,
          games_first: false,
        }),
      );
    return list.filter((v) => !taken.has(v.path));
  }

  function view(): DevicesView {
    const own = host.roots().length > 0 ? devices : [];
    return clone({
      devices: own.map((d) => ({
        ...d,
        games: (rows.get(d.id) ?? []).filter((r) => r.device).length,
      })),
      volumes: volumes(),
      looks,
    });
  }

  function tell(): void {
    const v = view();
    onView.forEach((cb) => cb(v));
  }

  function find(id: string): DeviceCard {
    const d = devices.find((x) => x.id === id);
    if (!d) throw new BackendError('bad-request', 'unknown device or game');
    return d;
  }

  function set(id: string, patch: Partial<DeviceCard>): void {
    devices = devices.map((d) => (d.id === id ? { ...d, ...patch } : d));
  }

  async function run(
    id: string,
    steps: [DeviceStep, string | null, number, number][],
    end: () => void,
  ): Promise<void> {
    const mine = Symbol(id);
    reading.set(id, mine);
    const event = (
      step: DeviceStep,
      system: string | null,
      done: number,
      total: number,
      finished = false,
      error: DeviceReadEvent['error'] = null,
    ) =>
      onRead.forEach((cb) =>
        cb({ id, step, system, done, total, finished, error }),
      );
    const checking = steps[0]?.[0] === 'checking';
    if (!checking) {
      set(id, { state: 'reading' });
      tell();
    }
    let last: DeviceStep = 'waiting';
    for (const [step, system, done, total] of steps) {
      await host.tick();
      if (reading.get(id) !== mine) break;
      last = step;
      event(step, system, done, total);
    }
    const stopped = reading.get(id) !== mine;
    if (!stopped) reading.delete(id);
    if (!devices.some((d) => d.id === id)) return;
    if (!stopped) end();
    if (!checking) set(id, { state: 'connected' });
    tell();
    event(last, null, 0, 0, true);
  }

  function read(id: string, all: boolean, write = false): void {
    if (reading.has(id)) return;
    const systems = SYSTEMS.map((s) => s[0]);
    const total = 320;
    const contents = [...Array(all ? 20 : 8).keys()];
    void run(
      id,
      [
        ['listing', null, 0, 0],
        ...systems.map(
          (s, i) =>
            ['games', s, i, systems.length] as [
              DeviceStep,
              string,
              number,
              number,
            ],
        ),
        ...contents.map(
          (i) =>
            [
              'contents',
              null,
              Math.round(((i + 1) * total) / contents.length),
              total,
            ] as [DeviceStep, null, number, number],
        ),
      ],
      () => {
        set(id, { last_read_at: now, problem: null });
        const file = find(id).card_file;
        if (write && file.want === 'on' && file.state !== 'gone')
          set(id, { card_file: { ...KEPT, written_at: now } });
        rows.set(
          id,
          (rows.get(id) ?? []).map((r) =>
            r.device ? { ...r, read_at: now } : r,
          ),
        );
      },
    );
  }

  function probe(path: string, profileId: string | null): DeviceProbe {
    const root = host.roots().find((r) => r.path === path);
    const known = devices.find((d) => d.path === path);
    const anbernic = scenario === 'anbernic-android';
    const guessed =
      path === MOCK_DEVICE
        ? ['anbernic-stock']
        : scenario === 'unknown-frontend' || anbernic
          ? []
          : scenario === 'two-frontends'
            ? ['esde', 'retroarch']
            : [scenario === 'two-cards' ? 'anbernic-android' : 'muos'];
    const ids = profileId ? [profileId] : guessed;
    const markers = {
      'anbernic-stock': 'anbernic-stock',
      esde: 'es-de',
      retroarch: 'retro-arch',
      muos: 'muos',
      'anbernic-android': 'contents',
    } as const;
    const seen: DeviceProbe = {
      path,
      name: PROFILES.find((p) => p.id === ids[0])?.name ?? '',
      profile_ids: ids,
      because: profileId
        ? []
        : guessed.map((g) => markers[g as keyof typeof markers]),
      choices: PROFILES.map((p) => ({ ...p })),
      boot: scenario === 'boot' && path === '/Volumes/BATOCERA',
      places: [
        { role: 'roms', emulator: '', rel_path: anbernic ? 'Roms' : 'ROMS' },
        { role: 'saves', emulator: 'RetroArch', rel_path: 'MUOS/save' },
      ],
      games: anbernic ? 660 : 903,
      systems: anbernic ? 9 : 14,
      unknown_folders: anbernic
        ? ['Mis juegos de PS1', 'Homebrew', 'JUEGOS GB', 'Varios']
        : [],
      same_profile: devices.filter((d) => d.profile_id === ids[0]).length,
      refused: null,
      same_as: null,
      looks_like_library: scenario === 'looks-library',
      android: anbernic,
      card_file: ON_NEW[scenario] ?? 'absent',
      read_only: scenario === 'file-locked',
    };
    if (root) return { ...seen, refused: 'library', games: 0, systems: 0 };
    if (known) return { ...seen, refused: 'added', same_as: known.id };
    if (scenario === 'other-card') seen.same_as = 'dev-1';
    if (scenario === 'same-id') {
      seen.same_as = 'dev-1';
      seen.refused = 'same-id';
    }
    return seen;
  }

  const cellOf = (d: DeviceCard, r: DeviceRow): OverviewCell => {
    if (d.last_read_at === null) return 'never-read';
    if (r.by_user && ['unsure', 'unchecked'].includes(r.status))
      return 'by-user';
    if (r.status === 'unchecked') return 'compare-again';
    // The cut of the library is not told of the device.
    if (r.status === 'incomplete' && !r.device?.incomplete) return 'unsure';
    if (r.status !== 'only-library') return r.status;
    return isOff(d.id, r) ? 'system-off' : 'not-there';
  };
  /** A line for each game of the library, and then the ones of a device. */
  function allLines(): OverviewLine[] {
    const of = new Map<string, OverviewLine>();
    const alone: OverviewLine[] = [];
    devices.forEach((d, i) => {
      for (const r of rows.get(d.id) ?? []) {
        const side = (r.library ?? r.device)!;
        const empty = (c: OverviewCell): OverviewLine => ({
          game: r.library?.id ?? null,
          device_game: r.library ? null : `${d.id}:${r.device!.id}`,
          system_id: r.system_id,
          title: side.title,
          cells: devices.map((x) =>
            x.last_read_at === null ? 'never-read' : c,
          ),
        });
        if (!r.library) {
          const line = empty('blank');
          line.cells = devices.map(() => 'blank');
          line.cells[i] = cellOf(d, r);
          alone.push(line);
          continue;
        }
        const line = of.get(r.library.id) ?? empty('not-there');
        line.cells[i] = cellOf(d, r);
        of.set(r.library.id, line);
      }
    });
    const byTitle = (a: OverviewLine, b: OverviewLine) =>
      a.title.localeCompare(b.title, 'en', { numeric: true });
    return [...[...of.values()].sort(byTitle), ...alone.sort(byTitle)];
  }

  function matching(id: string, q: DeviceRowsQuery) {
    const text = q.text.trim().toLowerCase();
    const title = (r: DeviceRow) => (r.library ?? r.device)!.title;
    const bytes = (r: DeviceRow) => (r.library ?? r.device)!.bytes;
    const off = new Set(
      find(id)
        .systems.filter((x) => x.accepted === false)
        .map((x) => x.system_id),
    );
    const named = (rows.get(id) ?? []).filter(
      (r) =>
        !off.has(r.system_id) &&
        (!q.there || r.device !== null) &&
        title(r).toLowerCase().includes(text),
    );
    const systems = new Map<string, number>();
    for (const r of named)
      systems.set(r.system_id, (systems.get(r.system_id) ?? 0) + 1);
    const mine = named.filter((r) => !q.system || r.system_id === q.system);
    const counts: Partial<Record<DeviceStatus, number>> = {};
    for (const r of mine) counts[r.status] = (counts[r.status] ?? 0) + 1;
    const shown = mine
      .filter(
        (r) =>
          (!q.status || r.status === q.status) &&
          (!q.todo || todoOf(r) === q.todo) &&
          (!q.chosen || WANTED.includes(r.goes) || r.goes === 'as-is'),
      )
      .sort((a, b) =>
        q.by_size
          ? bytes(b) - bytes(a)
          : title(a).localeCompare(title(b), 'en', { numeric: true }),
      );
    return { shown, mine, counts, systems };
  }
  const stampOf = (of: DeviceRow[]) =>
    of
      .map((r) => r.library!.id)
      .sort()
      .join();

  if (scenario === 'reading') read('dev-1', true);

  return {
    added,
    ...createMockDeviceCopy({
      scenario,
      tick: host.tick,
      devices: () => devices,
      find,
      set,
      tell,
      view: () => Promise.resolve(view()),
      rows: (id) => rows.get(id) ?? [],
      setRows: (id, now) => void rows.set(id, now),
      space,
      matching: (id, q) => matching(id, q).shown,
    }),
    listDevices: () => Promise.resolve(view()),
    async probeDevice(path, choice) {
      await host.tick();
      const seen = probe(path, choice?.profileId ?? null);
      const told = new Set(
        (choice?.systems ?? []).map((s) => s.folder).filter(Boolean),
      );
      const left = seen.unknown_folders.filter((f) => !told.has(f));
      seen.games += (seen.unknown_folders.length - left.length) * 25;
      seen.unknown_folders = left;
      const roms = choice?.places?.find((p) => p.role === 'roms');
      if (roms)
        seen.places = seen.places.map((p) => (p.role === 'roms' ? roms : p));
      return clone(seen);
    },
    async addDevice(request) {
      await host.tick();
      const seen = probe(request.path, request.profile_id);
      if (seen.refused === 'library')
        throw new BackendError('device-is-library');
      if (seen.looks_like_library && !request.other_folder)
        throw new BackendError('device-needs-answer');
      if (seen.same_as && !request.other_card && !request.is_copy)
        throw new BackendError('device-needs-answer');
      added.push(clone(request));
      const id = `dev-new-${nextId}`;
      nextId += 1;
      devices = [
        ...devices,
        card({
          id,
          nickname: request.nickname,
          icon: request.icon,
          profile_id: request.profile_id,
          path: request.path,
          last_read_at: null,
          connected_since: now,
          places: request.places,
          systems: request.systems.filter((s) => s.folder !== null),
          card_file: { ...NO_FILE, want: request.card_file ? 'on' : 'off' },
        }),
      ];
      rows.set(id, []);
      read(id, false, true);
      rows.set(id, makeRows(scenario, now, 320));
      return view();
    },
    updateDevice(id, patch) {
      try {
        const d = find(id);
        const bad = [
          ...(patch.places ?? []).map((p) => p.rel_path),
          ...(patch.systems ?? []).map((s) => s.folder ?? ''),
        ].find((p) => p.startsWith('/') || p.includes('..'));
        if (bad !== undefined)
          throw toBackendError({
            code: 'device-bad-folder',
            detail: { folder: bad },
          });
        const changed = patch.systems ?? [];
        set(id, {
          ...(patch.nickname !== undefined && { nickname: patch.nickname }),
          ...(patch.icon !== undefined && { icon: patch.icon }),
          ...(patch.profile_id !== undefined && {
            profile_id: patch.profile_id,
          }),
          ...(patch.places?.length && {
            places: d.places.map(
              (p) =>
                patch.places!.find(
                  (n) => n.role === p.role && n.emulator === p.emulator,
                ) ?? p,
            ),
          }),
          systems: [
            ...d.systems.filter(
              (s) => !changed.some((c) => c.system_id === s.system_id),
            ),
            ...changed.filter(
              (c) =>
                c.folder !== null || c.accepted !== null || c.emulator !== null,
            ),
          ],
          unknown_folders: d.unknown_folders.filter(
            (f) => !changed.some((c) => c.folder === f),
          ),
        });
        if (
          d.path &&
          (patch.profile_id !== undefined ||
            patch.places?.length ||
            changed.length > 0)
        )
          read(id, false);
        return Promise.resolve(view());
      } catch (e) {
        return Promise.reject(toBackendError(e));
      }
    },
    forgetDevice(id) {
      reading.delete(id);
      devices = devices.filter((d) => d.id !== id);
      rows.delete(id);
      return Promise.resolve(view());
    },
    deviceCardFile(id, action) {
      const file = find(id).card_file;
      switch (action) {
        case 'create':
          set(id, { card_file: { ...file, want: 'on', state: 'absent' } });
          read(id, false, true);
          break;
        case 'update':
          read(id, false, true);
          break;
        case 'delete':
          set(id, { card_file: NO_FILE });
          break;
        case 'off':
          set(id, { card_file: { ...file, want: 'off', problem: null } });
      }
      return Promise.resolve(view());
    },
    answerDevice(id, answer) {
      switch (answer) {
        case 'it-is':
          set(id, {
            question: null,
            state: 'connected',
            connected_since: now,
            answered: true,
          });
          read(id, false);
          break;
        case 'it-is-another':
        case 'it-was-not':
          set(id, {
            question: null,
            state: 'offline',
            path: null,
            connected_since: null,
            answered: false,
          });
          break;
        case 'confirm':
          set(id, {
            answered: false,
            card_file: { ...find(id).card_file, examples: [] },
          });
          break;
        case 'accept-missing':
          set(id, { problem: null });
          read(id, false);
      }
      return Promise.resolve(view());
    },
    readDevice(id, all) {
      try {
        if (!find(id).path) throw new BackendError('device-not-connected');
        read(id, all, true);
        return Promise.resolve();
      } catch (e) {
        return Promise.reject(toBackendError(e));
      }
    },
    stopDeviceRead(id) {
      reading.delete(id);
      return Promise.resolve();
    },
    async deviceComparison(id, q) {
      await host.tick();
      const { shown, mine, counts, systems } = matching(id, q);
      const doing = (what: DeviceTodo) =>
        mine.filter((r) => todoOf(r) === what).length;
      const found = shown.filter((r) => r.library !== null && !r.alone);
      const takeable = found.filter((r) => takes(q, r));
      return clone({
        rows: shown.slice(q.offset, q.offset + q.limit),
        total: shown.length,
        counts,
        systems: [...systems].sort(([a], [b]) => a.localeCompare(b)),
        to_copy: doing('to-copy'),
        to_update: doing('to-update'),
        lacking: doing('lacking'),
        to_decide: doing('to-decide'),
        held: doing('held'),
        ...sums(takeable),
        takeable: takeable.length,
        chosen: (rows.get(id) ?? []).filter((r) => WANTED.includes(r.goes))
          .length,
        followed: followed(id),
        with_each: ASKED.map((p): [string, DeviceTake] => [
          p,
          resolve(rulesOf(id), null, p).take,
        ]).filter(([, take]) => take !== 'no'),
        space: space(id),
        stamp: stampOf(found),
      } satisfies DeviceRows);
    },
    async pickDeviceGames(id, request) {
      await host.tick();
      const games = namedBy(id, request);
      const before = rows.get(id) ?? [];
      const named = (r: DeviceRow) => !!r.library && games.has(r.library.id);
      const after = before.map((r) => {
        if (!named(r)) return r;
        const goes = request.take
          ? 'picked'
          : collectionOf(id, r) !== null || rulesOf(id).all
            ? 'refused'
            : goesAtFirst(r.status);
        beside.delete(`${id}|${r.library!.id}`);
        return settle(id, { ...r, goes, held_since: null });
      });
      const seen = watching(id, request.seen, () => rows.set(id, after));
      const now = request.take ? after.filter(named) : [];
      const left = (r: DeviceRow) =>
        named(r) && r.will === 'held' && !WANTED.includes(r.goes);
      return {
        ...outcome(now),
        seen,
        freed: request.take ? 0 : before.filter(left).length,
        ...(!request.take && {
          refused: before.filter(
            (r) =>
              named(r) &&
              r.goes === 'system-no' &&
              (collectionOf(id, r) !== null || rulesOf(id).all),
          ).length,
          games: before.filter((r) => named(r) && WANTED.includes(r.goes))
            .length,
        }),
      };
    },
    async decideDeviceGames(id, request) {
      await host.tick();
      const games = namedBy(id, request);
      let done = 0;
      const said = (r: DeviceRow): DeviceRow => {
        if (request.decision === 'anyway') {
          if (!r.library?.incomplete || !games.has(r.library.id)) return r;
          done += 1;
          const library = { ...r.library, incomplete: false };
          return settle(id, { ...r, library, goes: 'picked' });
        }
        if (!r.library || !games.has(r.library.id) || r.both === null) return r;
        if (request.decision === 'keep-theirs') {
          done += 1;
          return settle(id, { ...r, goes: r.device ? 'as-is' : 'no' });
        }
        if (r.both !== 'yes') return r;
        done += 1;
        beside.add(`${id}|${r.library.id}`);
        return settle(id, { ...r, goes: 'picked' });
      };
      const seen = watching(id, request.seen, () =>
        rows.set(id, (rows.get(id) ?? []).map(said)),
      );
      return { done, left: games.size - done, seen };
    },
    async deviceChoice(id, of) {
      await host.tick();
      const games = namedBy(id, of);
      const all = (rows.get(id) ?? []).filter(
        (r) => r.library && games.has(r.library.id),
      );
      const mine = all.filter((r) => !isOff(id, r));
      const title = (r: DeviceRow) => r.library!.title;
      mine.sort((a, b) => title(a).localeCompare(title(b)));
      const { art_place } = space(id);
      const off = all.length - mine.length;
      return clone(choiceOf(rulesOf(id), mine, mayBring(id), art_place, off));
    },
    async deviceDraftSpace(id, draft) {
      await host.tick();
      const before = { rules: rulesOf(id), rows: rows.get(id) ?? [] };
      ruled.set(id, cloneRules(before.rules));
      take(id, draft);
      const then = space(id);
      ruled.set(id, before.rules);
      rows.set(id, before.rows);
      const mine = new Set(draft.games);
      const others = before.rows.filter(
        (r) =>
          r.library !== null &&
          !r.alone &&
          WANTED.includes(r.goes) &&
          !mine.has(r.library.id) &&
          wouldChange(
            before.rules,
            draft.all,
            r.library.id,
            mayBring(id)(r),
            r.device === null && then.art_place === 'card',
          ),
      );
      return { ...then, others: others.length };
    },
    async takeDeviceDraft(id, draft) {
      await host.tick();
      const kept_own = take(id, draft);
      const games = new Set(draft.games);
      const now = (rows.get(id) ?? []).filter(
        (r) => r.library && games.has(r.library.id),
      );
      return { ...outcome(now), kept_own };
    },
    async deviceAnswers(id) {
      await host.tick();
      return clone(answersOf(id));
    },
    async setDeviceRule(id, game, part, value) {
      await host.tick();
      const mine = game === null ? null : gameOf(id, game);
      setPart(rulesOf(id), mine, part, value, mine ? bringOf(id, mine) : []);
      settleAll(id);
    },
    async setDeviceSystemRule(id, system, part, value) {
      await host.tick();
      setSystemPart(rulesOf(id), system, part, value);
      settleAll(id);
    },
    async setDeviceSystemGoes(id, system, goes) {
      await host.tick();
      if (goes) rulesOf(id).off.delete(system);
      else rulesOf(id).off.add(system);
      settleAll(id);
    },
    async forgetDeviceSystem(id, system) {
      await host.tick();
      rulesOf(id).off.delete(system);
      rulesOf(id).systems.delete(system);
      settleAll(id);
    },
    async setDeviceItem(id, game, item, value) {
      await host.tick();
      const mine = gameOf(id, game);
      // Only one of the patches of a game goes.
      if (!item.startsWith('Mods/'))
        setItem(rulesOf(id), mine, item, value, bringOf(id, mine));
      else if (value) ticked.set(`${id}|${mine}`, item);
      else if (ticked.get(`${id}|${mine}`) === item)
        ticked.delete(`${id}|${mine}`);
      settleAll(id);
    },
    async gamesOnDevices() {
      await host.tick();
      const games = host.games();
      return {
        devices: devices.map((d) => {
          const read = d.last_read_at !== null;
          const cell = (game: string): OverviewCell => {
            const row = rowOf(d.id, game);
            return row ? cellOf(d, row) : 'not-there';
          };
          const of = (is: (c: OverviewCell) => boolean) =>
            read ? games.filter((g) => is(cell(g))) : [];
          return {
            id: d.id,
            nickname: d.nickname,
            icon: d.icon,
            read,
            on: of((c) => THERE.includes(c)),
            maybe: of((c) => MAYBE.includes(c)),
            skipped_links: [...d.skipped_links],
            unknown_folders: [...d.unknown_folders],
          };
        }),
      };
    },
    async devicesOverview(q, offset, limit) {
      await host.tick();
      const lines = allLines();
      const text = q.text.trim().toLowerCase();
      const only = q.only;
      const column =
        typeof only === 'object'
          ? devices.findIndex((d) => d.id === only.in)
          : -1;
      const named = lines.filter((l) => {
        if (!l.title.toLowerCase().includes(text)) return false;
        if (typeof only === 'object')
          return l.game === null
            ? l.cells[column] !== 'blank'
            : THERE.includes(l.cells[column]!);
        if (only === 'only-on-devices')
          return l.game === null && l.cells.some((c) => THERE.includes(c));
        if (only === 'nowhere')
          return (
            l.game !== null &&
            l.cells.some((c) => c !== 'never-read') &&
            !l.cells.some((c) => THERE.includes(c) || MAYBE.includes(c))
          );
        if (only === 'different') {
          const there = l.cells.filter((c) => THERE.includes(c));
          const lacks = there.length > 0 && l.cells.includes('not-there');
          // Of one paired by hand nobody knows whether it is another.
          const known = new Set(there.filter((c) => c !== 'by-user'));
          return l.game !== null && (lacks || known.size > 1);
        }
        return true;
      });
      const systems = new Map<string, number>();
      for (const l of named)
        systems.set(l.system_id, (systems.get(l.system_id) ?? 0) + 1);
      const shown = named.filter((l) => !q.system || l.system_id === q.system);
      return {
        token: 1,
        devices: devices.map((d, i) => ({
          id: d.id,
          nickname: d.nickname,
          icon: d.icon,
          last_read_at: d.last_read_at,
          maybe: lines.filter(
            (l) => l.game !== null && MAYBE.includes(l.cells[i]!),
          ).length,
          unsettled: lines.filter(
            (l) => l.game === null && MAYBE.includes(l.cells[i]!),
          ).length,
          skipped_links: [...d.skipped_links],
          unknown_folders: [...d.unknown_folders],
          off: d.systems
            .filter((s) => s.accepted === false)
            .map((s) => s.system_id),
        })),
        rows: shown.slice(offset, offset + limit),
        total: shown.length,
        systems: [...systems].sort(([a], [b]) => a.localeCompare(b)),
      };
    },
    async gameOnDevices(game) {
      await host.tick();
      return clone(devices.flatMap((d) => sheetOf(d, game) ?? []));
    },
    async forgetDeviceAnswers(id, game) {
      await host.tick();
      const mine = gameOf(id, game);
      rulesOf(id).games.delete(mine);
      rows.set(
        id,
        (rows.get(id) ?? []).map((r) =>
          r.library?.id === mine && r.goes === 'refused'
            ? settle(id, { ...r, goes: goesAtFirst(r.status) })
            : settle(id, r),
        ),
      );
    },
    async wholeLibrarySpace(id) {
      await host.tick();
      const before = rulesOf(id).all;
      const was = rows.get(id) ?? [];
      rulesOf(id).all = true;
      settleAll(id);
      const then = space(id);
      rulesOf(id).all = before;
      rows.set(id, was);
      return then;
    },
    async deviceTemplates(id) {
      await host.tick();
      const here = (rows.get(id) ?? []).flatMap((r) => r.library?.id ?? []);
      return clone(templates.offers(rulesOf(id), new Set(here)));
    },
    async applyDeviceTemplate(id, template, dropExceptions) {
      await host.tick();
      templates.apply(rulesOf(id), template, dropExceptions);
      settleAll(id);
    },
    async saveDeviceTemplate(id, name) {
      await host.tick();
      templates.save(rulesOf(id), name);
    },
    async deleteDeviceTemplate(template) {
      await host.tick();
      templates.delete(template);
    },
    async takeWholeLibrary(id, on) {
      await host.tick();
      rulesOf(id).all = on;
      settleAll(id);
    },
    async preferDeviceRa(id, on) {
      await host.tick();
      rulesOf(id).ra = on;
    },
    async followDeviceCollections(id, collections) {
      await host.tick();
      follows.set(id, [...collections]);
      settleAll(id);
    },
    checkDeviceGame(id, game) {
      const row = rows.get(id)?.find((r) => r.device?.id === game);
      const total = row?.device?.bytes ?? 0;
      void run(
        id,
        [0, 0.25, 0.5, 0.75, 1].map((p) => [
          'checking',
          null,
          Math.round(total * p),
          total,
        ]),
        () =>
          rows.set(
            id,
            (rows.get(id) ?? []).map((r) =>
              r === row
                ? {
                    ...r,
                    status: r.status === 'unchecked' ? 'same' : r.status,
                    proof: r.library ? 'full' : null,
                    whole: true,
                    read_at: now,
                  }
                : r,
            ),
          ),
      );
      return Promise.resolve();
    },
    pairDeviceGame(game, libraryGame) {
      for (const [id, list] of rows) {
        const row = list.find((r) => r.device?.id === game);
        if (!row) continue;
        const other = list.find((r) => r.library?.id === libraryGame);
        const rest = list.filter((r) => r !== row && r !== other);
        const alone = (r: DeviceRow): DeviceRow => ({
          ...r,
          status: 'only-library',
          proof: null,
          whole: false,
          device: null,
          by_user: false,
        });
        if (row.library && row.library.id !== libraryGame)
          rest.push(alone(row));
        rest.push({
          ...row,
          library: other?.library ?? null,
          status: other ? 'other-version' : 'only-device',
          proof: null,
          whole: false,
          by_user: true,
        });
        rows.set(id, rest);
      }
      return Promise.resolve();
    },
    onDevices(cb) {
      // Its own: the same function may listen twice, and stop once.
      const own = (v: DevicesView) => cb(v);
      onView.add(own);
      return Promise.resolve(() => void onView.delete(own));
    },
    onDeviceRead(cb) {
      const own = (e: DeviceReadEvent) => cb(e);
      onRead.add(own);
      return Promise.resolve(() => void onRead.delete(own));
    },
  };
}
