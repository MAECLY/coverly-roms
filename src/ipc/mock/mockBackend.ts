/**
 * Browser stand-in for the Tauri backend (`pnpm dev` in Chrome, tests):
 * deterministic fixture libraries, fake progress, SVG art, fake identity.
 */
import type { Backend } from '../backend';
import { dropIsNotALibrary } from '../dropTarget';
import { BackendError } from '../errors';
import { createMockCollections } from './mockCollections';
import { createMockLibraryD } from './mockLibraryD';
import { createMockPlayer } from './mockPlayer';
import { MOCK_DOWNLOADS } from './mockOrganize';
import type {
  CandidateView,
  DropRest,
  OrganizeRequest,
  ChildMedia,
  ChildView,
  EmulatorId,
  EntriesUpdated,
  EntryView,
  FoundTool,
  LibraryView,
  Media,
  ProfileInfo,
  RecentLibrary,
  ScanProgress,
} from '../types';
import type { AddDevice } from '../deviceTypes';
import { LEGACY_MEDIA } from '../types';
import {
  addonDetails,
  addonViewsHuge,
  addonViewsLibrary,
  MOCK_ADDONS,
  MOCK_ADDONS_HUGE,
  MOCK_REVISIONS_KEY,
} from './addonViewsFixture';
import { extrasLibrary, MOCK_EXTRAS } from './extrasFixture';
import { MOCK_PCARCADE, pcArcadeLibrary } from './pcArcadeFixture';
import { FIXTURE_SYSTEMS, generateLibrary } from './fixture';
import { createMockDedupe, type MockDedupeScenario } from './mockDedupe';
import {
  createMockExtras,
  readMockExtrasPick,
  type MockExtrasPick,
} from './mockExtras';
import { createMockSheet } from './mockSheet';
import { createMockImages, readMockImages, seedImages } from './mockImages';
import {
  createMockJobs,
  mockTitle,
  type MockExport,
  type MockSourcesScenario,
} from './mockJobs';
import {
  createMockLibraryDb,
  MOCK_LIBRARY_FIXTURE,
  MOCK_LIBRARY_HOME,
  readMockLibrary,
  type MockLibraryScenario,
} from './mockLibraryDb';
import { createMockMisplaced } from './mockMisplaced';
import {
  createMockOrganize,
  MOCK_DEVICE,
  ORGANIZE_SYSTEMS,
  readMockPick,
  type MockExtractRate,
  type MockOrganizeTouch,
} from './mockOrganize';
import {
  createMockSettings,
  organizeNotices,
  readMockIntegrations,
  readMockKeychain,
  readMockPlatform,
  readMockServices,
  readMockSources,
  type MockIntegrationsScenario,
  type MockKeychainScenario,
} from './mockSettings';
import type { MockServicesScenario } from './mockServices';
import {
  createMockUpdates,
  readMockUpdateScenario,
  type MockUpdateScenario,
} from './mockUpdates';
import { createMockStorage, ruleLegs } from './mockStorage';
import {
  createMockDevices,
  readMockDevices,
  type MockDevicesScenario,
} from './mockDevices';
import { mockShapeImage } from './mockGallery';
import { escapeXml } from './svg';
import { RETROARCH_SYSTEMS } from '../../lib/emulators';

export { escapeXml } from './svg';
export { readMockExtract } from './mockOrganize';
export type { MockExport } from './mockJobs';
export type { MockDedupeScenario } from './mockDedupe';
export type { MockLibraryScenario } from './mockLibraryDb';
export {
  MOCK_DEVICE,
  MOCK_FRESH_LOCATION,
  MOCK_LIBRARY_ARCADE,
  MOCK_LIBRARY_HOME,
} from './mockLibraryDb';
export type { MockExtrasPick } from './mockExtras';
export { MOCK_EXTRAS } from './extrasFixture';
export { MOCK_PCARCADE, MOCK_PCARCADE_PILE } from './pcArcadeFixture';
export {
  MOCK_ADDONS,
  MOCK_ADDONS_HUGE,
  MOCK_REVISIONS_KEY,
} from './addonViewsFixture';
export {
  MOCK_DOWNLOADS,
  MOCK_MIXED,
  MOCK_PICK_KEY,
  MOCK_SAMPLE,
} from './mockOrganize';

export const MOCK_LIBRARIES = [
  { path: '/mock/Fixture SD (12k)', count: 12_000, seed: 12 },
  { path: '/mock/Small library', count: 240, seed: 7 },
  { path: '/mock/Empty library', count: 0, seed: 1 },
] as const;
export const MOCK_EJECTED = '/Volumes/EJECTED';

export interface MockOptions {
  /** Delay per scanned system, in ms (0 in tests). */
  delayMs?: number;
  /** Unix seconds that fixture dates are relative to. */
  now?: number;
  /** The first apply of each job pauses (rate limit) after this many items; null = never (default 25). */
  pauseAfter?: number | null;
  /** What "From file…" picks (default: an image). */
  pick?: 'image' | 'cancel' | 'not-image';
  /** Where settings, custom profiles and credential presence persist
   * (default: `window.localStorage` when usable; null = memory only). */
  storage?: Storage | null;
  /** The first organise apply of each job pauses (disk full) after this
   * many items; null = never (default). */
  organizePauseAfter?: number | null;
  /** How fast the organise mock extracts: `'fast'` (default, tests) or
   * MB/s (the browser passes `?mockExtract=`, default 25). */
  extractRate?: MockExtractRate;
  /** What the updater answers (default: `?mockUpdate=`, then localStorage
   * `coverly.mock.update`, then `up-to-date`). */
  update?: MockUpdateScenario;
  /** What "Open folder…" picks (default: `?mockPick=`, then localStorage
   * `coverly.mock.pick`, then the first fixture library). */
  folder?: string;
  /** The external archive tools Settings → Organise lists as found
   * (default none). */
  externalTools?: readonly FoundTool[];
  /** The devices scenario (default: `?mockDevices=`, else none added). */
  devices?: MockDevicesScenario;
  /** The integrations scenario (default: `?mockIntegrations=`, else the
   * official build: no ScreenScraper). */
  integrations?: MockIntegrationsScenario | null;
  /** How the fake libretro behaves (default: `?mockSources=`, else well). */
  sources?: MockSourcesScenario | null;
  /** What was seen of the services (default: `?mockServices=`, else
   * nothing yet). */
  services?: MockServicesScenario | null;
  /** A refusing keychain (default: `?mockKeychain=, else none). */
  keychain?: MockKeychainScenario | null;
  /** What `appInfo().platform` says (default: `?mockPlatform=`, else
   * `macos`). */
  platform?: string;
  /** The duplicates plans' library volume has a Trash (default true). */
  dedupeTrashAvailable?: boolean;
  /** The first duplicates apply of each job pauses (disk full) after this
   * many extras; null = never (default). */
  dedupePauseAfter?: number | null;
  /** What the Extras «Añadir archivos» picker answers (default:
   * `?mockExtrasPick=`, else two audio files). */
  extrasPick?: MockExtrasPick;
  /** The library database (default: `?mockLibrary=`, else `two-roots`). */
  library?: MockLibraryScenario;
}

export interface MockBackend extends Backend {
  /** Entry ids passed to `revealEntry`, for tests. */
  readonly revealed: number[];
  /** Files "saved" by the exports, for tests. */
  readonly exports: MockExport[];
  /** Folders and links "opened" (`folder:logs`, `link:repo`), for tests. */
  readonly opened: string[];
  /** Updater calls (`check:startup`, `check:manual`, `download`, `install`,
   * `restart`), for tests. */
  readonly updateLog: string[];
  /** Requests that added a device, for tests. */
  readonly devicesAdded: AddDevice[];
  /** Adds or removes files of an organise pile between scans (dev, tests). */
  organizeTouch(path: string, change: MockOrganizeTouch): void;
  /** Paths passed to `revealPath`, for tests. */
  readonly revealedPaths: string[];
  /** `dedupeArt` calls as `plan:group:member|g:media`, for tests. */
  readonly artCalls: string[];
  /** What the next duplicates plans and applies do (dev, tests). */
  dedupeScenario(patch: Partial<MockDedupeScenario>): void;
  /** Simulates an OS drop over the window (`extras://drop`, part D);
   * answers its token. `position` is in CSS pixels. */
  emitDrop(drop: {
    names: string[];
    position: { x: number; y: number };
  }): number;
  /** Simulates an OS drag over the window (CSS pixels); `null` leaves. */
  emitDragOver(point: { x: number; y: number } | null): void;
  /** Extras paths revealed in the file manager, for tests. */
  readonly extrasRevealed: string[];
  /** Extras paths handed to another app, for tests. */
  readonly extrasOpened: string[];
}

export function mockArtSvg(e: EntryView, media: Media): string {
  const hue = (e.id * 47) % 360;
  const [w, h] = media === 'cover' ? [250, 360] : [320, 240];
  const label = escapeXml(
    e.name.length > 40 ? `${e.name.slice(0, 39)}…` : e.name,
  );
  return (
    `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">` +
    `<rect width="100%" height="100%" fill="hsl(${hue} 55% 42%)"/>` +
    `<text x="50%" y="50%" fill="#fff" font-family="system-ui" font-size="16" text-anchor="middle">${label}</text>` +
    `<text x="50%" y="${h - 16}" fill="#fff" opacity=".7" font-family="system-ui" font-size="12" text-anchor="middle">${media}</text>` +
    `</svg>`
  );
}

/** A child's icon (square) or banner (wide) read from its package. */
export function mockChildArtSvg(
  e: EntryView,
  child: ChildView,
  slot: ChildMedia,
): string {
  const hue = (e.id * 47 + child.index * 71) % 360;
  const [w, h] = slot === 'icon' ? [256, 256] : [320, 120];
  const label = escapeXml(
    child.name.length > 32 ? `${child.name.slice(0, 31)}…` : child.name,
  );
  return (
    `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">` +
    `<rect width="100%" height="100%" fill="hsl(${hue} 45% 38%)"/>` +
    `<text x="50%" y="50%" fill="#fff" font-family="system-ui" font-size="13" text-anchor="middle">${label}</text>` +
    `</svg>`
  );
}

/** RetroArch for every retro system: RetroArch and the handheld
 * firmwares' default emulators (`profiles/builtin.rs`). */
const RETRO_EMULATORS: Record<string, EmulatorId> = Object.fromEntries(
  RETROARCH_SYSTEMS.map((s): [string, EmulatorId] => [s, 'retroarch']),
);

/** ES-DE and Batocera: a dedicated emulator per modern or disc system,
 * RetroArch for the other retro systems (mods spec D16, Q9). */
const FRONTEND_EMULATORS: Record<string, EmulatorId> = {
  ...RETRO_EMULATORS,
  ps4: 'shadps4',
  ps3: 'rpcs3',
  '3ds': 'azahar',
  wiiu: 'cemu',
  psvita: 'vita3k',
  switch: 'ryujinx',
  psx: 'duckstation',
  ps2: 'pcsx2',
  gamecube: 'dolphin',
  wii: 'dolphin',
  psp: 'ppsspp',
  xbox360: 'xenia',
  dreamcast: 'flycast',
};

const handheld = (
  id: string,
  name: string,
  romsRoot: string,
  folderNames?: Record<string, string>,
  hosts: Record<string, string> = {},
): ProfileInfo => ({
  profile: {
    id,
    ...(folderNames && { folder_names: folderNames }),
    name,
    roms_root: romsRoot,
    art_dirs: ['Imgs'],
    gamelist: false,
    host_folders: { ngpc: 'ngp', ...hosts, wonderswancolor: 'wonderswan' },
    emulators: RETRO_EMULATORS,
    slots: {
      cover: {
        template: '{system_dir}/{rel_dir}/Imgs/{stem}.png',
        format: 'png',
        max_width: 250,
        max_height: 360,
      },
    },
  },
  builtin: true,
  mirror_subdirs: true,
});

const png = (template: string) => ({
  template,
  format: 'png' as const,
  max_width: null,
  max_height: null,
});

/** A new slot's own box (`Media::default_box`, art slots spec D3). */
const BOXES = {
  'cover-wide': [920, 430],
  'cover-square': [1024, 1024],
  background: [1920, 1080],
  logo: [800, 400],
  icon: [256, 256],
  marquee: [1280, 400],
  'box-back': [1024, 1024],
  'box-spine': [256, 1024],
  'box-3d': [1024, 1024],
  physical: [1024, 1024],
  bezel: [1920, 1080],
} as const;
const boxed = (media: keyof typeof BOXES, template: string) => ({
  template,
  format: 'png' as const,
  max_width: BOXES[media][0],
  max_height: BOXES[media][1],
});

/** `SYSTEM_FOLDERS` of `profiles/builtin.rs`: the folder each frontend
 * names for the systems of batch 1 (spec §6.1); Absent cells are left out. */
const EARLY_CONSOLES = {
  channelf: 'channelf',
  colecovision: 'colecovision',
  intellivision: 'intellivision',
  odyssey2: 'odyssey2',
  scv: 'scv',
  vectrex: 'vectrex',
};
/** Sega, NEC and Nintendo add-ons (Task 6) named alike on ES-DE,
 * Batocera and muOS. */
const ADD_ONS = {
  n64dd: 'n64dd',
  satellaview: 'satellaview',
  sufami: 'sufami',
  supergrafx: 'supergrafx',
};
/** Handhelds (Task 7) named alike on ES-DE, Batocera and muOS (muOS has
 * no Game.com folder). */
const HANDHELDS = { megaduck: 'megaduck', supervision: 'supervision' };
/** Computers I (Task 8) named alike on ES-DE, Batocera and muOS. */
const COMPUTERS_I = {
  amstradcpc: 'amstradcpc',
  coco: 'coco',
  zx81: 'zx81',
};
/** Computers II (Task 9) named alike on ES-DE, Batocera and muOS. */
const COMPUTERS_II = { pc98: 'pc98', x1: 'x1', x68000: 'x68000' };
/** Computers III (Task 10) named alike on ES-DE and Batocera. */
const COMPUTERS_III = {
  apple2: 'apple2',
  msx2: 'msx2',
  msxturbor: 'msxturbor',
};
/** Fantasy consoles (Task 11) named alike on ES-DE, Batocera and muOS. */
const FANTASY = {
  arduboy: 'arduboy',
  lowresnx: 'lowresnx',
  tic80: 'tic80',
  uzebox: 'uzebox',
  vircon32: 'vircon32',
  wasm4: 'wasm4',
};
/** Extra arcade (plan Task 13): ES-DE and Batocera only (spec D16). */
const EXTRA_ARCADE = {
  model2: 'model2',
  model3: 'model3',
  naomi2: 'naomi2',
  triforce: 'triforce',
};
const ONION_FOLDERS = {
  channelf: 'FAIRCHILD',
  colecovision: 'COLECO',
  intellivision: 'INTELLIVISION',
  odyssey2: 'ODYSSEY',
  vectrex: 'VECTREX',
  satellaview: 'SATELLAVIEW',
  sg1000: 'SEGASGONE',
  sufami: 'SUFAMI',
  supergrafx: 'SGFX',
  megaduck: 'MEGADUCK',
  supervision: 'SUPERVISION',
  amstradcpc: 'CPC',
  zxspectrum: 'ZXS',
  tic80: 'TIC',
};
const MINUI_FOLDERS = {
  amstradcpc: 'CPC',
  c128: 'C128',
  pet: 'PET',
  plus4: 'PLUS4',
  colecovision: 'COLECO',
  sg1000: 'SG1000',
  doom: 'PRBOOM',
};
/** D23 hosts: a sub-system kept in its parent's folder. */
const ANBERNIC_STOCK_HOSTS = {
  atarixe: 'a800',
  msx2: 'msx',
  satellaview: 'snes',
  supergrafx: 'pcengine',
};
const ONION_HOSTS = { msx2: 'msx' };
const MINUI_HOSTS = { msx2: 'msx', satellaview: 'snes' };
const MUOS_FOLDERS = {
  '3do': '3do',
  cdi: 'cdi',
  pcfx: 'pcfx',
  ...EARLY_CONSOLES,
  jaguar: 'jaguar',
  ...ADD_ONS,
  pico: 'segapico',
  sg1000: 'sg1000',
  ...HANDHELDS,
  ...COMPUTERS_I,
  dragon: 'dragon',
  thomson: 'thomson',
  zxspectrum: 'spectrum',
  ...COMPUTERS_II,
  pc88: 'pc8000',
  c128: 'c128',
  msx2: 'msx2',
  pet: 'pet',
  plus4: 'plus4',
  ...FANTASY,
  cavestory: 'cavestory',
  doom: 'doom',
  quake: 'quake',
  wolf3d: 'wolfenstein3d',
  // Systems batch 2 (spec §6).
  '3ds': '3ds',
};
/** `MUOS_CATALOGUE` of `profiles/frontends.rs`. */
const MUOS_ART_FOLDERS = {
  '3do': 'The 3DO Company - 3DO',
  '3ds': 'Nintendo 3DS',
  a2600: 'Atari 2600',
  a5200: 'Atari 5200',
  a7800: 'Atari 7800',
  a800: 'Atari 800',
  amiga: 'Commodore Amiga',
  amstradcpc: 'Amstrad',
  arduboy: 'Arduboy',
  atarist: 'Atari ST-STE-TT-Falcon',
  atomiswave: 'Sega Atomiswave Naomi',
  c128: 'Commodore C128',
  c64: 'Commodore C64',
  cavestory: 'Cave Story',
  cdi: 'Philips CDi',
  channelf: 'Fairchild Channel F',
  coco: 'Dragon and Tandy',
  colecovision: 'ColecoVision',
  cps1: 'Arcade',
  cps2: 'Arcade',
  cps3: 'Arcade',
  doom: 'Doom',
  dos: 'PC DOS',
  dragon: 'Dragon and Tandy',
  dreamcast: 'Sega Dreamcast',
  easyrpg: 'RPG Maker 2000 - 2003',
  fbneo: 'Arcade',
  fds: 'Nintendo Famicom Disk System',
  gamegear: 'Sega Game Gear',
  gb: 'Nintendo Game Boy',
  gba: 'Nintendo Game Boy Advance',
  gbc: 'Nintendo Game Boy Color',
  gw: 'Handheld Electronic - Game and Watch',
  hbmame: 'Arcade',
  intellivision: 'Mattel Intellivision',
  jaguar: 'Atari Jaguar',
  lowresnx: 'LowRes NX',
  lynx: 'Atari Lynx',
  mame: 'Arcade',
  mastersystem: 'Sega Master System',
  megadrive: 'Sega Mega Drive - Genesis',
  megaduck: 'Mega Duck - Cougar Boy',
  msx: 'Microsoft MSX',
  msx2: 'Microsoft MSX',
  n64: 'Nintendo N64',
  n64dd: 'Nintendo N64',
  naomi: 'Sega Atomiswave Naomi',
  nds: 'Nintendo DS',
  neocd: 'SNK Neo Geo CD',
  neogeo: 'SNK Neo Geo',
  nes: 'Nintendo NES - Famicom',
  ngp: 'SNK Neo Geo Pocket - Color',
  ngpc: 'SNK Neo Geo Pocket - Color',
  odyssey2: 'Magnavox Odyssey - VideoPac',
  openbor: 'OpenBOR',
  pc88: 'NEC PC-8000 - PC-8800 Series',
  pc98: 'NEC PC98',
  pcengine: 'NEC PC Engine',
  pcenginecd: 'NEC PC Engine CD',
  pcfx: 'NEC PC-FX',
  pet: 'Commodore PET',
  pico: 'Sega Pico',
  pico8: 'PICO-8',
  plus4: 'Commodore Plus-4',
  pokemini: 'Nintendo Pokemon Mini',
  psp: 'Sony PlayStation Portable',
  psx: 'Sony PlayStation',
  quake: 'Quake',
  satellaview: 'Nintendo SNES - SFC',
  saturn: 'Sega Saturn',
  scummvm: 'ScummVM',
  scv: 'Epoch Super Cassette Vision',
  sega32x: 'Sega 32X',
  segacd: 'Sega Mega CD - Sega CD',
  sg1000: 'Sega SG-1000',
  snes: 'Nintendo SNES - SFC',
  sufami: 'Nintendo SNES - SFC',
  supergrafx: 'NEC PC Engine SuperGrafx',
  supervision: 'Watara Supervision',
  thomson: 'Thomson MO-TO',
  tic80: 'TIC-80',
  uzebox: 'Uzebox',
  varcade: 'Arcade',
  vectrex: 'GCE Vectrex',
  vic20: 'Commodore VIC-20',
  vircon32: 'Vircon32',
  virtualboy: 'Nintendo Virtual Boy',
  wasm4: 'WASM-4',
  wolf3d: 'Wolfenstein 3D',
  wonderswan: 'Bandai WonderSwan Color',
  wonderswancolor: 'Bandai WonderSwan Color',
  x1: 'Sharp X1',
  x68000: 'Sharp X68000',
  zx81: 'Sinclair ZX 81',
  zxspectrum: 'Sinclair ZX Spectrum',
};

const ESDE_FOLDERS = {
  // Not named as Coverly's id (devices spec V18).
  a2600: 'atari2600',
  a5200: 'atari5200',
  a7800: 'atari7800',
  a800: 'atari800',
  gw: 'gameandwatch',
  lynx: 'atarilynx',
  neocd: 'neogeocd',
  '3do': '3do',
  amigacd32: 'amigacd32',
  cdi: 'cdimono1',
  cdtv: 'cdtv',
  fmtowns: 'fmtowns',
  jaguarcd: 'atarijaguarcd',
  pcfx: 'pcfx',
  ps2: 'ps2',
  ...EARLY_CONSOLES,
  arcadia: 'arcadia',
  jaguar: 'atarijaguar',
  ...ADD_ONS,
  sg1000: 'sg-1000',
  ...HANDHELDS,
  gamecom: 'gamecom',
  ...COMPUTERS_I,
  bbcmicro: 'bbcmicro',
  dragon: 'dragon32',
  thomson: 'moto',
  ti99: 'ti99',
  zxspectrum: 'zxspectrum',
  ...COMPUTERS_II,
  pc88: 'pc88',
  ...COMPUTERS_III,
  atarixe: 'atarixe',
  plus4: 'plus4',
  ...FANTASY,
  doom: 'doom',
  lutro: 'lutro',
  quake: 'quake',
  solarus: 'solarus',
  ...EXTRA_ARCADE,
  // PC arcade (spec 2026-10-26-pc-arcade P14): ES-DE only.
  typex: 'type-x',
  // Systems batch 2 (spec §6).
  gamecube: 'gc',
  wii: 'wii',
  '3ds': 'n3ds',
  wiiu: 'wiiu',
  switch: 'switch',
  psvita: 'psvita',
  ps3: 'ps3',
  xbox: 'xbox',
  xbox360: 'xbox360',
  // Systems batch 3 (spec §6).
  ps4: 'ps4',
  xboxone: 'xboxone',
};
/** What Batocera and Knulli name alike. */
const BATOCERA_FAMILY = {
  a2600: 'atari2600',
  a5200: 'atari5200',
  a7800: 'atari7800',
  a800: 'atari800',
  amiga: 'amiga500',
  gw: 'gameandwatch',
  msx: 'msx1',
  neocd: 'neogeocd',
  vic20: 'c20',
  wonderswan: 'wswan',
  wonderswancolor: 'wswanc',
  '3do': '3do',
  amigacd32: 'amigacd32',
  cdi: 'cdi',
  cdtv: 'amigacdtv',
  fmtowns: 'fmtowns',
  jaguarcd: 'jaguarcd',
  pcfx: 'pcfx',
  ps2: 'ps2',
  ...EARLY_CONSOLES,
  arcadia: 'arcadia',
  jaguar: 'jaguar',
  ...ADD_ONS,
  pico: 'pico',
  sg1000: 'sg1000',
  ...HANDHELDS,
  gamecom: 'gamecom',
  ...COMPUTERS_I,
  thomson: 'thomson',
  ti99: 'ti99',
  zxspectrum: 'zxspectrum',
  ...COMPUTERS_II,
  pc88: 'pc88',
  ...COMPUTERS_III,
  atarixe: 'xegs',
  c128: 'c128',
  pet: 'pet',
  plus4: 'cplus4',
  ...FANTASY,
  cavestory: 'cavestory',
  doom: 'prboom',
  flashback: 'reminiscence',
  lutro: 'lutro',
  mrboom: 'mrboom',
  quake: 'quake',
  solarus: 'solarus',
  wolf3d: 'ecwolf',
  xrick: 'xrick',
  ...EXTRA_ARCADE,
  // PC arcade (spec 2026-10-26-pc-arcade P14): Batocera and Knulli only.
  cave3rd: 'cave3rd',
  // Systems batch 2 (spec §6).
  gamecube: 'gamecube',
  wii: 'wii',
  '3ds': '3ds',
  wiiu: 'wiiu',
  psvita: 'psvita',
  ps3: 'ps3',
  xbox: 'xbox',
  xbox360: 'xbox360',
  // Systems batch 3 (spec §6).
  ps4: 'ps4',
};
const BATOCERA_FOLDERS = {
  ...BATOCERA_FAMILY,
  bbcmicro: 'bbcmicro',
  dragon: 'dragon64',
  segacd: 'megacd',
};
const KNULLI_FOLDERS = {
  ...BATOCERA_FAMILY,
  bbcmicro: 'bbc',
  odyssey2: 'o2em',
  switch: 'switch',
};

/** Batocera and Knulli: art beside the games, and a `gamelist.xml`. */
function batoceraLike(
  id: string,
  name: string,
  folder_names: Record<string, string>,
): ProfileInfo {
  return {
    profile: {
      id,
      emulators: FRONTEND_EMULATORS,
      folder_game_suffix: { ps3: '.ps3', ps4: '.ps4' },
      dlc_folder: { ps4: 'DLC/{title_id}' },
      disc_layout: { kind: 'flat', m3u_for_multi: true },
      folder_names,
      host_folders: { cps1: 'fbneo', cps2: 'fbneo', cps3: 'fbneo' },
      name,
      roms_root: 'roms',
      art_dirs: ['images', 'videos', 'manuals', 'magazines'],
      gamelist: true,
      system_folder: 'id',
      slots: {
        cover: png('{system_dir}/images/{stem}-image.png'),
        screenshot: png('{system_dir}/images/{stem}-screenshot.png'),
        title: png('{system_dir}/images/{stem}-titleshot.png'),
        logo: boxed('logo', '{system_dir}/images/{stem}-marquee.png'),
        background: boxed(
          'background',
          '{system_dir}/images/{stem}-fanart.png',
        ),
        'box-back': boxed('box-back', '{system_dir}/images/{stem}-boxback.png'),
        physical: boxed('physical', '{system_dir}/images/{stem}-cartridge.png'),
        bezel: boxed('bezel', '{system_dir}/images/{stem}-bezel.png'),
      },
    },
    builtin: true,
    mirror_subdirs: false,
  };
}

/** The built-in profiles of `profiles/builtin.rs`, as `list_profiles` sends
 * them (pinned to the Rust ones by the contract sample). */
export const MOCK_BUILTIN_PROFILES: readonly ProfileInfo[] = [
  handheld(
    'anbernic-stock',
    'Anbernic stock',
    'ROMS',
    undefined,
    ANBERNIC_STOCK_HOSTS,
  ),
  handheld('garlicos', 'GarlicOS', 'Roms', ONION_FOLDERS, ONION_HOSTS),
  handheld('onion', 'Onion OS', 'Roms', ONION_FOLDERS, ONION_HOSTS),
  {
    profile: {
      id: 'muos',
      emulators: RETRO_EMULATORS,
      folder_names: MUOS_FOLDERS,
      art_folders: MUOS_ART_FOLDERS,
      name: 'muOS',
      roms_root: 'ROMS',
      art_dirs: [],
      gamelist: false,
      system_folder: 'id',
      slots: {
        cover: {
          ...png('{root}/MUOS/info/catalogue/{system_folder}/box/{stem}.png'),
          max_width: 250,
          max_height: 360,
        },
        screenshot: png(
          '{root}/MUOS/info/catalogue/{system_folder}/preview/{stem}.png',
        ),
        background: boxed(
          'background',
          '{root}/MUOS/info/catalogue/{system_folder}/splash/{stem}.png',
        ),
      },
    },
    builtin: true,
    mirror_subdirs: false,
  },
  {
    profile: {
      id: 'minui',
      emulators: RETRO_EMULATORS,
      accepts_containers: ['zip'],
      disc_layout: { kind: 'game-folder', m3u_for_multi: true },
      folder_names: MINUI_FOLDERS,
      host_folders: MINUI_HOSTS,
      name: 'MinUI / NextUI',
      roms_root: 'Roms',
      art_dirs: ['.media', '.res'],
      gamelist: false,
      slots: { cover: png('{system_dir}/{rel_dir}/.media/{stem}.png') },
    },
    builtin: true,
    mirror_subdirs: true,
  },
  {
    profile: {
      id: 'esde',
      emulators: FRONTEND_EMULATORS,
      folder_game_suffix: { ps3: '.ps3' },
      folder_stem_keeps_suffix: true,
      disc_layout: { kind: 'game-folder', m3u_for_multi: true },
      folder_names: ESDE_FOLDERS,
      name: 'ES-DE',
      roms_root: 'ROMs',
      art_dirs: [],
      gamelist: false,
      system_folder: 'id',
      slots: {
        cover: png(
          '{root}/downloaded_media/{system_folder}/covers/{rel_dir}/{stem}.png',
        ),
        screenshot: png(
          '{root}/downloaded_media/{system_folder}/screenshots/{rel_dir}/{stem}.png',
        ),
        title: png(
          '{root}/downloaded_media/{system_folder}/titlescreens/{rel_dir}/{stem}.png',
        ),
        logo: boxed(
          'logo',
          '{root}/downloaded_media/{system_folder}/marquees/{rel_dir}/{stem}.png',
        ),
        background: boxed(
          'background',
          '{root}/downloaded_media/{system_folder}/fanart/{rel_dir}/{stem}.png',
        ),
        'box-back': boxed(
          'box-back',
          '{root}/downloaded_media/{system_folder}/backcovers/{rel_dir}/{stem}.png',
        ),
        'box-3d': boxed(
          'box-3d',
          '{root}/downloaded_media/{system_folder}/3dboxes/{rel_dir}/{stem}.png',
        ),
        physical: boxed(
          'physical',
          '{root}/downloaded_media/{system_folder}/physicalmedia/{rel_dir}/{stem}.png',
        ),
      },
    },
    builtin: true,
    mirror_subdirs: true,
  },
  batoceraLike('batocera', 'Batocera / EmulationStation', BATOCERA_FOLDERS),
  batoceraLike('knulli', 'Knulli', KNULLI_FOLDERS),
  {
    profile: {
      id: 'retroarch',
      emulators: RETRO_EMULATORS,
      disc_layout: { kind: 'flat', m3u_for_multi: true },
      name: 'RetroArch',
      roms_root: '',
      art_dirs: ['thumbnails'],
      gamelist: false,
      system_folder: 'id',
      slots: {
        cover: png(
          '{root}/thumbnails/{libretro}/Named_Boxarts/{libretro_stem}.png',
        ),
        screenshot: png(
          '{root}/thumbnails/{libretro}/Named_Snaps/{libretro_stem}.png',
        ),
        title: png(
          '{root}/thumbnails/{libretro}/Named_Titles/{libretro_stem}.png',
        ),
        logo: boxed(
          'logo',
          '{root}/thumbnails/{libretro}/Named_Logos/{libretro_stem}.png',
        ),
      },
    },
    builtin: true,
    mirror_subdirs: false,
  },
  {
    // Game folders spec D2: the library's master layout, never detected.
    profile: {
      id: 'coverly-library',
      name: 'Coverly',
      roms_root: 'ROMS',
      art_dirs: ['.media'],
      gamelist: false,
      disc_layout: { kind: 'game-folder', m3u_for_multi: true },
      game_folders: true,
      slots: {
        cover: png('{system_dir}/{rel_dir}/.media/{stem}.png'),
        screenshot: png('{system_dir}/{rel_dir}/.media/{stem}-screenshot.png'),
        title: png('{system_dir}/{rel_dir}/.media/{stem}-title.png'),
        'cover-wide': boxed(
          'cover-wide',
          '{system_dir}/{rel_dir}/.media/{stem}-wide.png',
        ),
        'cover-square': boxed(
          'cover-square',
          '{system_dir}/{rel_dir}/.media/{stem}-square.png',
        ),
        background: boxed(
          'background',
          '{system_dir}/{rel_dir}/.media/{stem}-background.png',
        ),
        logo: boxed('logo', '{system_dir}/{rel_dir}/.media/{stem}-logo.png'),
        icon: boxed('icon', '{system_dir}/{rel_dir}/.media/{stem}-icon.png'),
        marquee: boxed(
          'marquee',
          '{system_dir}/{rel_dir}/.media/{stem}-marquee.png',
        ),
        'box-back': boxed(
          'box-back',
          '{system_dir}/{rel_dir}/.media/{stem}-box-back.png',
        ),
        'box-spine': boxed(
          'box-spine',
          '{system_dir}/{rel_dir}/.media/{stem}-box-spine.png',
        ),
        'box-3d': boxed(
          'box-3d',
          '{system_dir}/{rel_dir}/.media/{stem}-box-3d.png',
        ),
        physical: boxed(
          'physical',
          '{system_dir}/{rel_dir}/.media/{stem}-physical.png',
        ),
        bezel: boxed('bezel', '{system_dir}/{rel_dir}/.media/{stem}-bezel.png'),
      },
    },
    builtin: true,
    mirror_subdirs: true,
  },
];

/** `window.localStorage` when the page may use it, else null. */
function defaultStorage(): Storage | null {
  try {
    return typeof window !== 'undefined' && window.localStorage
      ? window.localStorage
      : null;
  } catch {
    return null;
  }
}

const DAY = 86_400;

export function createMockBackend(opts: MockOptions = {}): MockBackend {
  const delayMs = opts.delayMs ?? 30;
  const now = opts.now ?? Math.floor(Date.now() / 1000);
  const sleep = (ms: number) =>
    ms > 0 ? new Promise<void>((r) => setTimeout(r, ms)) : Promise.resolve();
  const listeners = new Set<(p: ScanProgress) => void>();
  const revealed: number[] = [];
  let generation = 0;
  let current: LibraryView | null = null;
  const storage = opts.storage === undefined ? defaultStorage() : opts.storage;
  const settings = createMockSettings({
    storage,
    builtins: [...MOCK_BUILTIN_PROFILES],
    ...(opts.externalTools ? { externalTools: opts.externalTools } : {}),
    catalogMs: delayMs > 0 ? 2000 : 0,
    integrations:
      opts.integrations === undefined
        ? readMockIntegrations()
        : opts.integrations,
    keychain: opts.keychain === undefined ? readMockKeychain() : opts.keychain,
    services: opts.services === undefined ? readMockServices() : opts.services,
    libretroDown:
      (opts.sources === undefined ? readMockSources() : opts.sources) ===
      'down',
    // The live clock in the browser, so «hace 2 min» moves; tests pin it.
    ...(opts.now !== undefined && { now: opts.now }),
  });
  const jobs = createMockJobs(
    {
      current: () => current,
      patch(updates) {
        if (!current) return;
        const byId = new Map(updates.map((u) => [u.id, u.art]));
        current = {
          ...current,
          entries: current.entries.map((e) => {
            const art = byId.get(e.id);
            return art ? { ...e, art } : e;
          }),
        };
      },
      tick: () => new Promise<void>((r) => setTimeout(r, delayMs)),
      now,
      sgdbReady: () => settings.isSourceReady('steamgriddb'),
      sgdbRefused: () => settings.isSourceRefused('steamgriddb'),
      sgdbMissing: () => settings.isSourceMissingKey('steamgriddb'),
      sourcesOn: () =>
        settings
          .current()
          .sources.order.filter((e) => e.enabled)
          .map((e) => e.id),
      sgdbAnimated: () => settings.current().sources.steamgriddb.animated,
      noteTroubles: (troubles, answered) =>
        settings.noteTroubles(troubles, answered),
      organizing: () =>
        organize.isApplying() || dedupe.isDedupeApplying() || moves.isMoving(),
      artPicked: (generation, id, media, c) =>
        sheet.keep(entryOf(generation, id), media, c),
      locationOnline: (id) => {
        const state = libraryDb.locationState(id);
        return state === undefined || state === 'online';
      },
    },
    {
      pauseAfter: opts.pauseAfter === undefined ? 25 : opts.pauseAfter,
      pick: opts.pick ?? 'image',
      sources: opts.sources === undefined ? readMockSources() : opts.sources,
    },
  );
  const organize = createMockOrganize(
    {
      settings: () => settings.current().organize,
      dedupe: () => settings.current().dedupe,
      profiles: () => settings.listProfiles(),
      fillHistory: () => jobs.jobHistory(),
      undoFill: (job) => jobs.undoJournal(job),
      fillBusy: () =>
        jobs.isBusy() || dedupe.isDedupeApplying() || moves.isMoving(),
      tick: () => new Promise<void>((r) => setTimeout(r, delayMs)),
      now,
      exports: jobs.exports,
      locationRules: () => moves.rules(),
      integrationNotices: (offline, hasSwitch) =>
        organizeNotices(settings.integrationViews(), offline, hasSwitch),
    },
    {
      pauseAfter: opts.organizePauseAfter ?? null,
      extractRate: opts.extractRate ?? 'fast',
      sortedLayout: MOCK_BUILTIN_PROFILES.find(
        (p) => p.profile.id === 'anbernic-stock',
      ),
      layouts: MOCK_BUILTIN_PROFILES,
    },
  );
  const dedupe = createMockDedupe(
    {
      settings: () => settings.current().dedupe,
      otherBusy: () =>
        jobs.isBusy() || organize.isApplying() || moves.isMoving(),
      tick: () => new Promise<void>((r) => setTimeout(r, delayMs)),
      now,
      exports: jobs.exports,
      revealRoots: () => [
        ...(current ? [current.root] : []),
        ...organize.knownFolders(),
        ...libraryDb.roots().map((r) => r.path),
      ],
      locations: () =>
        libraryDb
          .roots()
          .filter((r) => r.state === 'online')
          .map((r) => ({ id: r.id, label: r.label ?? r.path, path: r.path })),
    },
    {
      trashAvailable: opts.dedupeTrashAvailable ?? true,
      pauseAfter: opts.dedupePauseAfter ?? null,
    },
  );
  const updateLog: string[] = [];
  const updates = createMockUpdates({
    scenario: opts.update ?? readMockUpdateScenario(),
    platform: opts.platform ?? readMockPlatform(),
    tick: () => sleep(delayMs),
    log: updateLog,
    jobBusy: () => jobs.isBusy(),
  });
  let recents: RecentLibrary[] = [
    ...MOCK_LIBRARIES.map((l, i) => ({
      path: l.path,
      name: l.path.split('/').pop() ?? l.path,
      profile_id: 'esde',
      roms: l.count,
      opened_at: now - i * DAY,
      available: true,
    })),
    {
      path: MOCK_EJECTED,
      name: 'EJECTED',
      profile_id: 'anbernic-stock',
      roms: 7473,
      opened_at: now - 9 * DAY,
      available: false,
    },
  ];

  /** Revision defaults chosen per library root (part C D7), kept in
   * `MOCK_REVISIONS_KEY` so a choice survives a reload, as Rust keeps them
   * in the settings. */
  const loadRevisionChoices = (): Map<string, Record<string, string>> => {
    try {
      const raw = storage?.getItem(MOCK_REVISIONS_KEY);
      const parsed: unknown = raw ? JSON.parse(raw) : null;
      if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
        return new Map(
          Object.entries(parsed as Record<string, Record<string, string>>),
        );
      }
    } catch {
      /* unreadable or blocked storage: memory only */
    }
    return new Map();
  };
  const revisionChoices = loadRevisionChoices();
  const saveRevisionChoices = () => {
    try {
      storage?.setItem(
        MOCK_REVISIONS_KEY,
        JSON.stringify(Object.fromEntries(revisionChoices)),
      );
    } catch {
      /* memory only */
    }
  };
  let childArtJobs = 0;
  /** The last «Buscar arte» of a child (one search at a time, as Rust). */
  let childSearch: {
    gen: number;
    id: number;
    childIndex: number;
    candidates: CandidateView[];
  } | null = null;

  const entryOf = (gen: number, id: number): EntryView => {
    if (!current) throw new BackendError('no-library');
    if (current.generation !== gen) throw new BackendError('stale-library');
    const e = current.entries[id];
    if (!e) throw new BackendError('unknown-entry', String(id));
    return e;
  };

  // Tanda B: game sheets (`?mockSheet=`, `mockSheet.ts`).
  const sheet = createMockSheet({
    entryOf,
    tick: () => new Promise<void>((r) => setTimeout(r, delayMs)),
    now,
    opened: settings.opened,
  });

  /** Listeners of `library-entries-updated` the Extras writes notify (the
   * fill jobs notify theirs). */
  const extrasUpdated = new Set<(e: EntriesUpdated) => void>();
  const extras = createMockExtras(
    {
      current: () => current,
      entryOf,
      tick: () => new Promise<void>((r) => setTimeout(r, delayMs)),
      now,
      counted(gen, id, n) {
        if (!current || current.generation !== gen) return;
        const e = current.entries[id];
        if (!e) return;
        const addons = {
          ...(e.addons ?? { mods: 0, cheats: 0, extras: 0, saves: 0 }),
          extras: n,
        };
        current = {
          ...current,
          entries: current.entries.map((x) =>
            x.id === id ? { ...x, addons } : x,
          ),
        };
        const update: EntriesUpdated = {
          generation: gen,
          entries: [{ id, art: e.art, addons }],
        };
        extrasUpdated.forEach((cb) => cb(update));
      },
    },
    { pick: opts.extrasPick ?? readMockExtrasPick() },
  );
  const libraryDb = createMockLibraryDb(
    {
      now,
      open: (path) => self.openLibrary(path),
      closeSession() {
        generation += 1;
        current = null;
        return generation;
      },
      // Like Rust's session: the open library is the merged view of every
      // location, its states following the monitor.
      install(view) {
        if (view.generation === generation) current = view;
      },
      locationsChanged(gen, locations) {
        if (current && current.generation === gen)
          current = { ...current, locations };
      },
    },
    opts.library ?? readMockLibrary(),
  );

  const misplaced = createMockMisplaced({
    scenario: opts.library ?? readMockLibrary(),
    current: () => current,
    setLocations(locations) {
      if (current) current = { ...current, locations };
    },
    tick: () => new Promise<void>((r) => setTimeout(r, delayMs)),
    busy: () => jobs.isBusy() || organize.isApplying(),
  });

  // «Almacenamiento»: its moves are organise jobs, like Rust's.
  const moves = createMockStorage({
    scenario: opts.library ?? readMockLibrary(),
    now,
    tick: () => new Promise<void>((r) => setTimeout(r, delayMs)),
    roots: libraryDb.roots,
    setMain: libraryDb.setMainRoot,
    removeRoot: libraryDb.dropRoot,
    busy: () =>
      jobs.isBusy() || organize.isApplying() || dedupe.isDedupeApplying(),
  });

  const devices = createMockDevices(
    {
      now,
      tick: () => new Promise<void>((r) => setTimeout(r, delayMs)),
      roots: libraryDb.roots,
      games: () =>
        current?.library ? current.entries.flatMap((e) => e.game_id ?? []) : [],
    },
    opts.devices ?? readMockDevices(),
  );

  const collections = createMockCollections({
    view: () => (current?.library ? current : null),
    exists: () => libraryDb.roots().length > 0,
  });
  const player = createMockPlayer({
    view: () => (current?.library ? current : null),
  });
  const libraryD = createMockLibraryD({
    view: () => (current?.library ? current : null),
    async account() {
      const s = await settings.credentialStatus();
      return (
        s.set['retroachievements-user'] && s.set['retroachievements-api-key']
      );
    },
    async achievementSettings() {
      const a = (await settings.getSettings()).settings.sources.achievements;
      return { enabled: a.retroachievements, showBadges: a.show_badges };
    },
    setCredential: (key, value) => settings.setCredential(key, value),
    recordConnected: () => settings.testIntegration('retroachievements'),
    home: () => libraryDb.libraryHome(),
    devices: async () => (await devices.listDevices()).devices.length,
  });

  /** Like Rust's `resolve_drop` (library A.2 D52): a dropped-files import
   * reads the first folder of the drop and counts the rest. Names that
   * are not paths come from the downloads pile. */
  const dropsSeen = new Map<number, { source: string; rest?: DropRest }>();
  function resolveDrop(request: OrganizeRequest): {
    req: OrganizeRequest;
    rest?: DropRest;
  } {
    if (request.drop == null) return { req: request };
    let seen = dropsSeen.get(request.drop);
    if (!seen) {
      const names = extras.takeDropNames(request.drop);
      if (!names || names.length === 0)
        throw new BackendError('bad-request', 'the dropped files are gone');
      const parent = (n: string) =>
        n.startsWith('/') ? n.slice(0, n.lastIndexOf('/')) : MOCK_DOWNLOADS;
      const folders = [...new Set(names.map(parent))];
      const others = names.filter((n) => parent(n) !== folders[0]);
      seen = {
        source: folders[0]!,
        ...(others.length > 0
          ? { rest: { count: others.length, folder: folders[1]! } }
          : {}),
      };
      dropsSeen.set(request.drop, seen);
    }
    const { drop: _drop, ...rest } = request;
    return {
      req: { ...rest, source: seen.source },
      ...(seen.rest ? { rest: seen.rest } : {}),
    };
  }

  const images = createMockImages({
    view: (gen) => {
      if (!current || current.generation !== gen)
        throw new BackendError('stale-library');
      return current;
    },
    now: () => now,
    readArt: (gen, id, media) => self.readArt(gen, id, media),
    remove: (gen, id, media) => jobs.removeEntryArt(gen, id, media),
    undo: (gen) => jobs.undoLastJob(gen),
  });

  const self: MockBackend = {
    ...images,
    ...jobs,
    ...settings,
    ...updates,
    ...organize,
    ...dedupe,
    async jobHistory() {
      // Fill, organise and duplicates journals, newest first (ISO stamps
      // sort as text).
      const all = [
        ...(await jobs.jobHistory()),
        ...organize.history(),
        ...moves.history(),
        ...devices.copyHistory(),
        ...dedupe.dedupeHistory(),
        ...extras.extrasHistory(),
        ...misplaced.history(),
        ...libraryDb.structureJobs().map((x) => ({
          job: x.job,
          root: x.root,
          created_at: new Date(x.created_at * 1000)
            .toISOString()
            .replace(/\.\d{3}Z$/, 'Z'),
          entries: x.entries,
          complete: true,
          undone: x.undone,
          kind: 'structure' as const,
          undoable: true,
        })),
      ];
      return all.sort((a, b) => b.created_at.localeCompare(a.created_at));
    },
    // Like Rust, `organize_undo` undoes duplicates journals too.
    organizeUndo: (job, includeLater) =>
      devices.undoBrought(job) ??
      (misplaced.owns(job)
        ? Promise.resolve().then(() => misplaced.undo(job))
        : extras.ownsExtrasJob(job)
          ? Promise.resolve().then(() => extras.undoExtrasJob(job))
          : dedupe.ownsDedupeJob(job)
            ? dedupe.dedupeUndo(job, includeLater)
            : moves.owns(job)
              ? Promise.resolve().then(() => moves.undo(job))
              : organize.organizeUndo(job, includeLater).then((v) => {
                  // Like Rust: an undone import's row and root follow.
                  for (const r of v.report) libraryDb.undone(r.job);
                  return v;
                })),
    // Like Rust (library spec D23): an import plans with the library's
    // preset, and its apply claims the import first.
    async organizePlan(request, decisions) {
      const { req: dropped, rest } = resolveDrop(request);
      const req = libraryDb.importRequest(dropped);
      const view = await organize.organizePlan(req, decisions);
      libraryDb.notePlan(view.plan_id, dropped);
      const legs = req.import ? ruleLegs(view.plan) : [];
      return {
        ...view,
        ...(rest && { drop_rest: rest }),
        ...(legs.length > 0 && { rule_legs: legs }),
      };
    },
    async organizeApply(planId, decisions, confirm) {
      libraryDb.claimImport(planId);
      return organize.organizeApply(planId, decisions, confirm);
    },
    organizeResume: (job) =>
      moves.owns(job) ? moves.resume(job) : organize.organizeResume(job),
    async organizeCancelApply() {
      moves.cancel();
      await organize.organizeCancelApply();
    },
    async onOrganizeProgress(cb) {
      const off = [
        await organize.onOrganizeProgress(cb),
        await moves.onOrganizeProgress(cb),
      ];
      return () => off.forEach((f) => f());
    },
    async onOrganizeChanged(cb) {
      const off = [
        await organize.onOrganizeChanged(cb),
        await moves.onOrganizeChanged(cb),
      ];
      return () => off.forEach((f) => f());
    },
    async removeLibraryLocation(id, forgetGames) {
      await moves.removeLibraryLocation(id, forgetGames);
      return libraryDb.libraryHome();
    },
    moveMisplacedCovers: misplaced.moveMisplacedCovers,
    cancelMisplacedCovers: misplaced.cancelMisplacedCovers,
    onCoversProgress: misplaced.onCoversProgress,
    refreshArtPlaces: misplaced.refreshArtPlaces,
    libraryStorage: moves.libraryStorage,
    setMainLocation: moves.setMainLocation,
    setLocationRule: moves.setLocationRule,
    clearLocationRule: moves.clearLocationRule,
    dismissDiskNotice: moves.dismissDiskNotice,
    locationProblems: moves.locationProblems,
    planMove: moves.planMove,
    applyMove: moves.applyMove,
    reclaimSuggestions: moves.reclaimSuggestions,
    applyReclaim: moves.applyReclaim,
    devicesAdded: devices.added,
    listDevices: devices.listDevices,
    probeDevice: devices.probeDevice,
    addDevice: devices.addDevice,
    updateDevice: devices.updateDevice,
    forgetDevice: devices.forgetDevice,
    deviceCardFile: devices.deviceCardFile,
    answerDevice: devices.answerDevice,
    readDevice: devices.readDevice,
    stopDeviceRead: devices.stopDeviceRead,
    deviceComparison: devices.deviceComparison,
    checkDeviceGame: devices.checkDeviceGame,
    pairDeviceGame: devices.pairDeviceGame,
    pickDeviceGames: devices.pickDeviceGames,
    decideDeviceGames: devices.decideDeviceGames,
    deviceChoice: devices.deviceChoice,
    deviceDraftSpace: devices.deviceDraftSpace,
    takeDeviceDraft: devices.takeDeviceDraft,
    deviceAnswers: devices.deviceAnswers,
    setDeviceItem: devices.setDeviceItem,
    gamesOnDevices: devices.gamesOnDevices,
    devicesOverview: devices.devicesOverview,
    gameOnDevices: devices.gameOnDevices,
    setDeviceRule: devices.setDeviceRule,
    setDeviceSystemRule: devices.setDeviceSystemRule,
    setDeviceSystemGoes: devices.setDeviceSystemGoes,
    forgetDeviceSystem: devices.forgetDeviceSystem,
    forgetDeviceAnswers: devices.forgetDeviceAnswers,
    wholeLibrarySpace: devices.wholeLibrarySpace,
    takeWholeLibrary: devices.takeWholeLibrary,
    deviceTemplates: devices.deviceTemplates,
    applyDeviceTemplate: devices.applyDeviceTemplate,
    saveDeviceTemplate: devices.saveDeviceTemplate,
    deleteDeviceTemplate: devices.deleteDeviceTemplate,
    followDeviceCollections: devices.followDeviceCollections,
    onDevices: devices.onDevices,
    onDeviceRead: devices.onDeviceRead,
    planDeviceSync: devices.planDeviceSync,
    applyDeviceSync: devices.applyDeviceSync,
    planDeviceRemoval: devices.planDeviceRemoval,
    applyDeviceRemoval: devices.applyDeviceRemoval,
    planDeviceChange: devices.planDeviceChange,
    applyDeviceChange: devices.applyDeviceChange,
    planDeviceImport: devices.planDeviceImport,
    applyDeviceImport: devices.applyDeviceImport,
    planDeviceBoth: devices.planDeviceBoth,
    applyDeviceBoth: devices.applyDeviceBoth,
    keptFiles: devices.keptFiles,
    emptyKeptFiles: devices.emptyKeptFiles,
    preferDeviceRa: devices.preferDeviceRa,
    closeDeviceSync: devices.closeDeviceSync,
    stopDeviceSync: devices.stopDeviceSync,
    resumeDeviceSync: devices.resumeDeviceSync,
    undoDeviceSync: devices.undoDeviceSync,
    closeDeviceJob: devices.closeDeviceJob,
    deviceCopy: devices.deviceCopy,
    ejectDevice: devices.ejectDevice,
    setDeviceFolder: devices.setDeviceFolder,
    onDeviceCopy: devices.onDeviceCopy,
    libraryHome: libraryDb.libraryHome,
    createLibrary: libraryDb.createLibrary,
    addLibraryRoot: libraryDb.addLibraryRoot,
    removeLibraryRoot: libraryDb.removeLibraryRoot,
    locateLibraryRoot: libraryDb.locateLibraryRoot,
    pickLibraryRoot: libraryDb.pickLibraryRoot,
    openLibraryRoot: libraryDb.openLibraryRoot,
    openMyLibrary: libraryDb.openMyLibrary,
    refreshLocation: libraryDb.refreshLocation,
    onLibraryLocations: libraryDb.onLibraryLocations,
    probeLibraryFolder: libraryDb.probeLibraryFolder,
    createLibraryStructure: libraryDb.createLibraryStructure,
    addLibraryLocation: libraryDb.addLibraryLocation,
    updateLocationPath: libraryDb.updateLocationPath,
    checkLocationPath: libraryDb.checkLocationPath,
    undoLibraryStructure: libraryDb.undoLibraryStructure,
    defaultFreshLocation: libraryDb.defaultFreshLocation,
    libraryBackups: libraryDb.libraryBackups,
    restoreLibraryBackup: libraryDb.restoreLibraryBackup,
    async onEntriesUpdated(cb) {
      const off = await jobs.onEntriesUpdated(cb);
      extrasUpdated.add(cb);
      return () => {
        off();
        extrasUpdated.delete(cb);
      };
    },
    listSystems: () =>
      Promise.resolve(
        // Like Rust, the whole catalogue: the organise piles' systems too.
        [...FIXTURE_SYSTEMS, ...ORGANIZE_SYSTEMS]
          .map((s) => ({
            id: s.id,
            name: s.name,
            family: s.family,
            no_emulator: 'no_emulator' in s && s.no_emulator === true,
            pc_only: 'pc_only' in s && s.pc_only === true,
          }))
          .sort((a, b) =>
            a.name.localeCompare(b.name, 'en', { sensitivity: 'base' }),
          ),
      ),
    updateLog,
    kind: 'mock',
    revealed,
    // The browser's own full screen stands in for the window's.
    async windowFullscreen() {
      return document.fullscreenElement != null;
    },
    async setWindowFullscreen(on) {
      if (on) await document.documentElement.requestFullscreen();
      else if (document.fullscreenElement) await document.exitFullscreen();
    },
    async openLibrary(path) {
      const gen = (generation += 1);
      const emit = (p: Omit<ScanProgress, 'generation'>) =>
        listeners.forEach((cb) => cb({ generation: gen, ...p }));
      // Like the real backend: announce the generation before any work.
      emit({ done: 0, total: 0, folder: '', roms: 0 });
      const lib =
        MOCK_LIBRARIES.find((l) => l.path === path) ??
        (path === MOCK_LIBRARY_HOME
          ? { path, ...MOCK_LIBRARY_FIXTURE }
          : undefined);
      // A pile organised by the mock opens with its layout; a loose one is `no-profile`.
      const scanned = lib
        ? generateLibrary({
            seed: lib.seed,
            count: lib.count,
            root: lib.path,
            generation: gen,
            now,
          })
        : path === MOCK_ADDONS
          ? addonViewsLibrary(gen, now)
          : path === MOCK_ADDONS_HUGE
            ? addonViewsHuge(gen, now)
            : path === MOCK_EXTRAS
              ? extrasLibrary(gen, now, extras.extrasCount)
              : path === MOCK_PCARCADE
                ? pcArcadeLibrary(gen, now)
                : organize.library(path, gen);
      if (!scanned) throw new BackendError('not-found', path);
      // Like Rust: the revision defaults saved for this root.
      const chosen = revisionChoices.get(scanned.root);
      const view: LibraryView = seedImages(
        misplaced.dress(
          chosen && Object.keys(chosen).length > 0
            ? { ...scanned, revision_defaults: { ...chosen } }
            : scanned,
        ),
        readMockImages(),
      );
      let roms = 0;
      for (const [i, s] of view.systems.entries()) {
        await sleep(delayMs);
        roms += s.roms;
        emit({
          done: i + 1,
          total: view.systems.length,
          folder: s.folder,
          roms,
        });
      }
      if (gen !== generation) throw new BackendError('superseded');
      current = view;
      recents = [
        {
          path,
          name: view.name,
          profile_id: view.profile.id,
          roms: view.entries.length,
          opened_at: now,
          available: true,
        },
        ...recents.filter((r) => r.path !== path),
      ];
      return view;
    },
    onScanProgress(cb) {
      listeners.add(cb);
      return Promise.resolve(() => {
        listeners.delete(cb);
      });
    },
    recentLibraries: () => Promise.resolve([...recents]),
    forgetRecentLibrary(path) {
      recents = recents.filter((r) => r.path !== path);
      return Promise.resolve([...recents]);
    },
    mountedVolumes: () =>
      Promise.resolve([
        { path: '/mock/Small library', name: 'Small library' },
        { path: MOCK_DEVICE, name: 'ANBERNIC' },
      ]),
    librarySettings: () =>
      Promise.resolve({
        ignored_dirs: settings.current().library.ignored_dirs,
      }),
    async setLibrarySettings(s) {
      // Like Rust: saved (normalised) through the settings update.
      const out = await settings.updateSettings({
        library: { ignored_dirs: s.ignored_dirs },
      });
      const first = out.errors[0];
      if (first)
        throw new BackendError('bad-request', `${first.field} is not valid`);
      return { ignored_dirs: out.settings.library.ignored_dirs };
    },
    async readArt(gen, id, media, still) {
      const e = entryOf(gen, id);
      const mark = e.art[media];
      if (mark !== 'present' && mark !== 'kept') {
        throw new BackendError('art-missing', media);
      }
      if (!(LEGACY_MEDIA as readonly Media[]).includes(media)) {
        return mockShapeImage(
          e.name,
          media,
          (e.id * 47) % 360,
          !still &&
            settings.current().sources.steamgriddb.animated &&
            mark === 'kept',
        );
      }

      return {
        bytes: new TextEncoder().encode(mockArtSvg(e, media)),
        mime: 'image/svg+xml',
      };
    },
    async identifyEntry(gen, id) {
      const e = entryOf(gen, id);
      await sleep(delayMs);
      const manual = jobs.manualIdentity(gen, id);
      if (manual !== null) {
        return {
          canonical: manual,
          method: 'manual',
          confidence: 1,
          title: mockTitle(manual),
          regions: [],
          offline: false,
        };
      }
      const title = e.name.replace(/\s*\([^)]*\)/g, '').trim();
      return e.id % 3 === 0
        ? {
            canonical: `${title} (USA)`,
            method: 'hash',
            confidence: 1,
            title,
            regions: ['usa'],
            offline: false,
          }
        : {
            canonical: null,
            method: 'name',
            confidence: 0,
            title,
            regions: e.regions,
            offline: e.id % 3 === 2,
          };
    },
    async revealEntry(gen, id) {
      entryOf(gen, id);
      revealed.push(id);
    },
    // Part C: the panel's commands, with Rust's checks and shapes; the
    // add-ons mock library (`?mockPick=addons`) gives them header facts.
    async gameDetails(gen, id, request) {
      const e = entryOf(gen, id);
      await sleep(delayMs);
      return addonDetails(e, request);
    },
    async setDefaultRevision(gen, id) {
      const e = entryOf(gen, id);
      const group = e.version_group;
      const members = group
        ? current!.entries.filter((x) => x.version_group === group).length
        : 0;
      if (!group || members < 2) {
        throw new BackendError(
          'bad-request',
          `entry ${id} is not one of several revisions`,
        );
      }
      // Kept per library root, as Rust keys the settings; the view sent
      // with the library is left as it was. Like Rust, this library's
      // choices whose group no longer has several members, or whose path
      // is no longer one of them, are pruned.
      const root = current!.root;
      const live = ([g, rel]: [string, string]) => {
        const members = current!.entries.filter(
          (x) => !x.orphan && x.version_group === g,
        );
        return members.length > 1 && members.some((x) => x.rel_path === rel);
      };
      const choices = Object.fromEntries(
        Object.entries({
          ...current!.revision_defaults,
          ...revisionChoices.get(root),
          [group]: e.rel_path,
        }).filter(live),
      );
      revisionChoices.set(root, choices);
      saveRevisionChoices();
      return { ...choices };
    },
    // «Leer el arte incluido»: an empty icon slot gets the package's icon;
    // a taken one is «exists»; Switch packages are encrypted, so nothing.
    async readChildArt(gen, id) {
      const e = entryOf(gen, id);
      const system = current!.systems[e.system]?.system_id;
      const skipped: { index: number; why: 'exists' | 'no-art-in-clear' }[] =
        [];
      let written = 0;
      const children = (e.children ?? []).map((c): ChildView => {
        if (system === 'switch') {
          skipped.push({ index: c.index, why: 'no-art-in-clear' });
          return c;
        }
        if (c.art.icon) {
          skipped.push({ index: c.index, why: 'exists' });
          return c;
        }
        written += 1;
        return { ...c, art: { ...c.art, icon: true, icon_origin: 'package' } };
      });
      if (written === 0) return { written, skipped, children };
      childArtJobs += 1;
      current = {
        ...current!,
        entries: current!.entries.map((x) =>
          x.id === id ? { ...x, children } : x,
        ),
      };
      return {
        job: `mock-child-art-${childArtJobs}`,
        written,
        skipped,
        children,
      };
    },
    // «Buscar arte» on a child: a ScreenScraper and a SteamGridDB result
    // per title; the pick writes the icon with its service as origin.
    async searchChildArt(gen, id, childIndex, query) {
      const e = entryOf(gen, id);
      if (!e.children?.some((c) => c.index === childIndex)) {
        throw new BackendError('unknown-child', String(childIndex));
      }
      const q = query.trim();
      if (!q || [...q].length > 120 || /\p{Cc}/u.test(q)) {
        throw new BackendError(
          'bad-request',
          'type a title of 1 to 120 characters',
        );
      }
      const candidates: CandidateView[] = (
        [
          ['screenscraper', 'title-exact', 95],
          ['steamgriddb', 'fuzzy', 82],
        ] as const
      ).map(([source, kind, score], index) => ({
        index,
        source,
        name: q,
        regions: [],
        kind,
        score,
        confidence: score / 100,
        votes: null,
        origin: null,
        reason: null,
      }));
      childSearch = { gen, id, childIndex, candidates };
      return candidates.map((c) => ({ ...c }));
    },
    async childSearchArt(gen, id, childIndex, candidate) {
      const e = entryOf(gen, id);
      const s = childSearch;
      const c =
        s && s.gen === gen && s.id === id && s.childIndex === childIndex
          ? s.candidates[candidate]
          : undefined;
      const child = e.children?.find((x) => x.index === childIndex);
      if (!c || !child) throw new BackendError('bad-request', 'search first');
      return {
        bytes: new TextEncoder().encode(
          mockChildArtSvg(
            e,
            { ...child, index: child.index + candidate + 3 },
            'icon',
          ),
        ),
        mime: 'image/svg+xml',
      };
    },
    async setChildArtFromSearch(gen, id, childIndex, slot, candidate) {
      const e = entryOf(gen, id);
      if (!e.children?.some((c) => c.index === childIndex)) {
        throw new BackendError('unknown-child', String(childIndex));
      }
      const s = childSearch;
      const c =
        s && s.gen === gen && s.id === id && s.childIndex === childIndex
          ? s.candidates[candidate]
          : undefined;
      if (!c) throw new BackendError('bad-request', 'search first');
      const origin = c.source as 'screenscraper' | 'steamgriddb';
      const children = (e.children ?? []).map((x): ChildView =>
        x.index === childIndex
          ? {
              ...x,
              art: { ...x.art, [slot]: true, [`${slot}_origin`]: origin },
            }
          : x,
      );
      current = {
        ...current!,
        entries: current!.entries.map((x) =>
          x.id === id ? { ...x, children } : x,
        ),
      };
      return children;
    },
    async readChildArtBytes(gen, id, childIndex, slot) {
      const e = entryOf(gen, id);
      const child = e.children?.find((c) => c.index === childIndex);
      if (!child) throw new BackendError('unknown-child', String(childIndex));
      if (!child.art[slot]) throw new BackendError('art-missing', slot);
      return {
        bytes: new TextEncoder().encode(mockChildArtSvg(e, child, slot)),
        mime: 'image/svg+xml',
      };
    },
    gameSheet: sheet.gameSheet,
    refreshGameSheet: sheet.refreshGameSheet,
    setGameField: sheet.setGameField,
    revertGameField: sheet.revertGameField,
    setGameExtId: sheet.setGameExtId,
    revertGameExtId: sheet.revertGameExtId,
    openExtId: sheet.openExtId,
    openArtOrigin: sheet.openArtOrigin,
    async readKeptArt(gen, id, media) {
      const e = entryOf(gen, id);
      if (!sheet.keptOf(e).includes(media)) {
        throw new BackendError('not-found', `no kept ${media}`);
      }
      return (LEGACY_MEDIA as readonly Media[]).includes(media)
        ? {
            bytes: new TextEncoder().encode(mockArtSvg(e, media)),
            mime: 'image/svg+xml',
          }
        : mockShapeImage(e.name, media, (e.id * 47) % 360, false);
    },
    // Part D: a game's Extras/ (`?mockPick=extras`, `mockExtras.ts`).
    extrasList: extras.extrasList,
    extrasRename: extras.extrasRename,
    extrasMove: extras.extrasMove,
    extrasTrash: extras.extrasTrash,
    extrasSetTags: extras.extrasSetTags,
    extrasForget: extras.extrasForget,
    extrasCategoryCreate: extras.extrasCategoryCreate,
    extrasCategoryRename: extras.extrasCategoryRename,
    extrasCategoryRemove: extras.extrasCategoryRemove,
    extrasUndo: extras.extrasUndo,
    extrasAddPick: extras.extrasAddPick,
    extrasAddPlan: extras.extrasAddPlan,
    extrasAddCommit: extras.extrasAddCommit,
    extrasAddDropped: extras.extrasAddDropped,
    extrasAddCancel: extras.extrasAddCancel,
    extrasMedia: extras.extrasMedia,
    extrasReadText: extras.extrasReadText,
    extrasReveal: extras.extrasReveal,
    extrasOpenExternal: extras.extrasOpenExternal,
    onExtrasDrop: extras.onExtrasDrop,
    onExtrasDragOver: extras.onExtrasDragOver,
    onExtrasProgress: extras.onExtrasProgress,
    onExtrasAdded: extras.onExtrasAdded,
    emitDrop: extras.emitDrop,
    emitDragOver: extras.emitDragOver,
    extrasRevealed: extras.extrasRevealed,
    extrasOpened: extras.extrasOpened,
    // Tanda 3.3: collections and the Vitrina (`?mockCollections=`).
    ...collections,
    // Tanda C: tags, variants and player state (`?mockPlay=`), with their
    // facts merged into the collections' ones.
    libraryTags: player.libraryTags,
    createTag: player.createTag,
    renameTag: player.renameTag,
    deleteTag: player.deleteTag,
    tagGames: player.tagGames,
    undoTagChange: player.undoTagChange,
    gamePlayer: player.gamePlayer,
    setPlayerField: player.setPlayerField,
    gameVariants: player.gameVariants,
    setGameVariants: player.setGameVariants,
    previewPlayImport: player.previewPlayImport,
    applyPlayImport: player.applyPlayImport,
    undoPlayImport: player.undoPlayImport,
    raConnect: libraryD.raConnect,
    gameAchievements: libraryD.gameAchievements,
    refreshAchievements: libraryD.refreshAchievements,
    achievementBadge: libraryD.achievementBadge,
    onAchievementsChanged: libraryD.onAchievementsChanged,
    startLibraryCheck: libraryD.startLibraryCheck,
    cancelLibraryCheck: libraryD.cancelLibraryCheck,
    onLibraryCheck: libraryD.onLibraryCheck,
    gameIntegrity: libraryD.gameIntegrity,
    libraryExportSize: libraryD.libraryExportSize,
    exportLibrary: libraryD.exportLibrary,
    inspectLibraryImport: libraryD.inspectLibraryImport,
    applyLibraryImport: libraryD.applyLibraryImport,
    undoLibraryImport: libraryD.undoLibraryImport,
    async libraryGameFacts() {
      const base = await collections.libraryGameFacts();
      const out = { ...base };
      for (const extra of [player.facts(), libraryD.facts()])
        for (const [g, f] of Object.entries(extra))
          out[g] = { ...(out[g] ?? {}), ...f };
      return out;
    },
    pickFile: (extensions) =>
      Promise.resolve(
        opts.folder ??
          `/Users/demo/Desktop/content_favorites.${extensions?.[0] ?? 'lpl'}`,
      ),
    pickFolder: () =>
      Promise.resolve(opts.folder ?? readMockPick() ?? MOCK_LIBRARIES[0].path),
    onFolderDrop(cb) {
      const over = (ev: Event) => ev.preventDefault();
      const drop = (ev: Event) => {
        ev.preventDefault();
        const drag = ev as DragEvent;
        const point = { x: drag.clientX ?? 0, y: drag.clientY ?? 0 };
        if (dropIsNotALibrary(point)) return;
        const dt = drag.dataTransfer;
        const name = dt?.files[0]?.name || dt?.getData('text/plain') || '';
        if (name) cb(name.startsWith('/') ? name : `/mock/${name}`, point);
      };
      window.addEventListener('dragover', over);
      window.addEventListener('drop', drop);
      return Promise.resolve(() => {
        window.removeEventListener('dragover', over);
        window.removeEventListener('drop', drop);
      });
    },
  };
  void organize.onOrganizeChanged((v) => libraryDb.applyEnded(v));
  // E2E and screenshots plug and unplug drives like the monitor would.
  if (typeof window !== 'undefined') {
    const w = window as unknown as {
      __coverlyMock?: Record<string, unknown>;
    };
    w.__coverlyMock = {
      ...w.__coverlyMock,
      setLocation: (
        label: string,
        state: 'online' | 'offline',
        path?: string,
      ) => libraryDb.setLocation(label, state, path),
      // OS drags and drops, as Rust reports them (library A.2 D52).
      dragOver: (point: { x: number; y: number } | null) =>
        extras.emitDragOver(point),
      drop: (names: string[], position = { x: 400, y: 300 }) =>
        extras.emitDrop({ names, position }),
    };
  }
  return self;
}
