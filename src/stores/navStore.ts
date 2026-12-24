import { create } from 'zustand';

import type { TransferMode } from '@/ipc/types';

export type SettingsSection =
  | 'general'
  | 'library'
  | 'organize'
  | 'duplicates'
  | 'art'
  | 'matching'
  | 'sources'
  | 'integrations'
  | 'network'
  | 'safety'
  | 'advanced'
  | 'profiles'
  | 'about'
  | 'credits';
export const SETTINGS_SECTIONS: readonly SettingsSection[] = [
  'general',
  'library',
  'organize',
  'duplicates',
  'profiles',
  'art',
  'matching',
  'sources',
  'integrations',
  'network',
  'safety',
  'advanced',
  'about',
  'credits',
];

export type SettingsGroup = 'collection' | 'covers' | 'app';
/** Visual groups of the tab list (D3); future tabs (collections, devices,
 * saves, RetroAchievements) join 'collection'. */
export const SETTINGS_GROUPS: Readonly<
  Record<SettingsSection, SettingsGroup | null>
> = {
  general: null,
  library: 'collection',
  organize: 'collection',
  duplicates: 'collection',
  profiles: 'collection',
  art: 'covers',
  matching: 'covers',
  sources: 'covers',
  integrations: 'covers',
  network: 'app',
  safety: 'app',
  advanced: 'app',
  about: null,
  credits: null,
};

export type Screen =
  'main' | 'settings' | 'organize' | 'duplicates' | 'storage' | 'device';

/** How the organise screen starts: preset options (organising the loose
 * files of an open library keeps its layout, locked, and moves). */
export interface OrganizeLaunch {
  layout?: string;
  mode?: TransferMode;
  /** The library root is its ROMs folder: no `ROMS/` inside it. */
  flat?: boolean;
  /** Layout and target are the library's: they cannot change. */
  locked?: boolean;
  /** An import into the library (library spec §8.4): the target root,
   * shown under the title with the library's name. */
  import?: { rootId: string; libraryName: string; rootPath: string };
  /** Files dropped from the OS (library A.2 D52): the backend reads
   * their folder from this token instead of the source. */
  drop?: number;
}

export interface OpenSettingsOptions {
  /** DOM id of the control to land on (settingId(path) or a list anchor). */
  focus?: string;
}

interface NavState {
  screen: Screen;
  section: SettingsSection;
  /** The folder the organise screen was opened for. */
  organizeSource: string | null;
  organizeLaunch: OrganizeLaunch | null;
  /** The folder the duplicates screen was opened for, or
   * `WHOLE_LIBRARY`. */
  duplicatesRoot: string | null;
  /** The device whose comparison is shown. */
  deviceId: string | null;
  /** The screen «Organizar» or «Duplicados» was opened from. */
  taskFrom: 'main' | 'storage';
  /** The screen Settings was opened from: where Back returns. */
  settingsFrom: Exclude<Screen, 'settings'> | null;
  /** Advanced folds open in Settings (this session only). */
  openFolds: readonly string[];
  /** DOM id of the control Settings should land on when it opens. */
  focusSetting: string | null;
  openSettings(section?: SettingsSection, opts?: OpenSettingsOptions): void;
  closeSettings(): void;
  setSection(section: SettingsSection): void;
  setFold(id: string, open: boolean): void;
  clearFocusSetting(): void;
  openOrganize(source: string, launch?: OrganizeLaunch): void;
  closeOrganize(): void;
  openDuplicates(root: string): void;
  closeDuplicates(): void;
  /** «Almacenamiento», over the start screen or the open library. */
  openStorage(): void;
  closeStorage(): void;
  /** The comparison of a device, over the start screen. */
  openDevice(id: string): void;
  closeDevice(): void;
}

const INITIAL = {
  screen: 'main' as Screen,
  section: 'general' as SettingsSection,
  organizeSource: null as string | null,
  organizeLaunch: null as OrganizeLaunch | null,
  duplicatesRoot: null as string | null,
  deviceId: null as string | null,
  taskFrom: 'main' as 'main' | 'storage',
  settingsFrom: null as Exclude<Screen, 'settings'> | null,
  openFolds: [] as readonly string[],
  focusSetting: null as string | null,
};

/** `openDuplicates` over every connected location of the library (storage
 * spec S30) instead of one folder. Never a path. */
export const WHOLE_LIBRARY = 'library:';

const known = (s: SettingsSection | undefined): s is SettingsSection =>
  s !== undefined && SETTINGS_SECTIONS.includes(s);

/** Where a task opened on `screen` goes back to; one opened from another
 * task keeps where that one came from. */
const from = (screen: Screen, now: 'main' | 'storage'): 'main' | 'storage' =>
  screen === 'storage'
    ? 'storage'
    : screen === 'organize' || screen === 'duplicates'
      ? now
      : 'main';

export const useNavStore = create<NavState>()((set) => ({
  ...INITIAL,
  openSettings: (section, opts) =>
    set((s) => ({
      screen: 'settings',
      section: known(section) ? section : s.section,
      // From inside Settings (a search result, a cross-tab link) Back
      // still returns to the screen that opened Settings.
      settingsFrom: s.screen === 'settings' ? s.settingsFrom : s.screen,
      focusSetting: opts?.focus ?? null,
    })),
  closeSettings: () =>
    set((s) => {
      const from = s.settingsFrom;
      const back: Screen =
        (from === 'duplicates' && !s.duplicatesRoot) ||
        (from === 'organize' && !s.organizeSource)
          ? 'main'
          : (from ?? 'main');
      return { screen: back, settingsFrom: null, focusSetting: null };
    }),
  setSection: (section) => {
    if (known(section)) set({ section });
  },
  setFold: (id, open) =>
    set((s) => {
      const has = s.openFolds.includes(id);
      if (open === has) return s;
      return {
        openFolds: open
          ? [...s.openFolds, id]
          : s.openFolds.filter((f) => f !== id),
      };
    }),
  clearFocusSetting: () => set({ focusSetting: null }),
  openOrganize: (source, launch) =>
    set((s) => ({
      screen: 'organize',
      organizeSource: source,
      organizeLaunch: launch ?? null,
      taskFrom: from(s.screen, s.taskFrom),
    })),
  closeOrganize: () =>
    set((s) => ({
      screen: s.taskFrom,
      organizeSource: null,
      organizeLaunch: null,
      taskFrom: 'main',
    })),
  openDuplicates: (root) =>
    set((s) => ({
      screen: 'duplicates',
      duplicatesRoot: root,
      taskFrom: from(s.screen, s.taskFrom),
    })),
  closeDuplicates: () =>
    set((s) => ({
      screen: s.taskFrom,
      duplicatesRoot: null,
      taskFrom: 'main',
    })),
  openStorage: () => set({ screen: 'storage' }),
  closeStorage: () => set({ screen: 'main' }),
  openDevice: (id) => set({ screen: 'device', deviceId: id }),
  closeDevice: () => set({ screen: 'main', deviceId: null }),
}));

/** Tests: back to the start screen with nothing remembered. */
export function resetNavStore(): void {
  useNavStore.setState({ ...INITIAL });
}
