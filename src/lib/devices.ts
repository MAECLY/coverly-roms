// «Dispositivos» (devices spec §11): pure pieces of the screens.
import type { TFunction } from '@/i18n/useT';
import type {
  DeviceCard,
  DevicePlace,
  DeviceReadEvent,
  DeviceRowSide,
} from '@/ipc/types';
import { shownPath } from '@/lib/shownPath';

import { counted } from './storage';

/** The icon of a device that is no console in particular. */
export const HANDHELD = 'handheld';

/** What a device can be drawn as: consoles that are held. */
export const DEVICE_ICONS: readonly string[] = [
  HANDHELD,
  'gb',
  'gbc',
  'gba',
  'nds',
  '3ds',
  'psp',
  'psvita',
  'switch',
  'gamegear',
  'lynx',
  'ngpc',
  'wonderswancolor',
];

export const ANDROID = 'anbernic-android';
export const LINUX = 'anbernic-stock';

/** The names the user knows them by; the others are translated. */
const NAMES: Readonly<Record<string, string>> = {
  batocera: 'Batocera',
  esde: 'ES-DE',
  garlicos: 'GarlicOS',
  knulli: 'Knulli',
  minui: 'MinUI',
  muos: 'muOS',
  onion: 'Onion',
  retroarch: 'RetroArch',
};
const TRANSLATED = [ANDROID, LINUX];

/** What can be chosen in «Usa». */
export const DEVICE_PROFILES: readonly string[] = [
  ANDROID,
  LINUX,
  ...Object.keys(NAMES),
];

/** What a device uses, by its id. `name` is what the backend calls it. */
export function profileName(t: TFunction, id: string, name?: string): string {
  if (TRANSLATED.includes(id)) return t(`devices.profile.${id}`);
  return NAMES[id] ?? name ?? id;
}

/** The name proposed for a device that has that frontend; `same` others
 * have it too. */
export function proposedName(
  t: TFunction,
  profile: string | null,
  same: number,
): string {
  const kind =
    profile === null
      ? 'other'
      : [ANDROID, LINUX, 'muos', 'garlicos'].includes(profile)
        ? 'anbernic'
        : profile === 'onion'
          ? 'miyoo'
          : 'other';
  const name = t(`devices.form.names.${kind}`);
  return same > 0 ? t('devices.form.cardN', { name, n: same + 1 }) : name;
}

const clean = (p: string) =>
  shownPath(p).replace(/\\/g, '/').replace(/\/+$/, '');

/** `path` from `root`, `''` for the root itself; null when it is not
 * inside. */
export function inside(root: string, path: string): string | null {
  const [base, full] = [clean(root), clean(path)];
  if (full === base) return '';
  return full.startsWith(`${base}/`) ? full.slice(base.length + 1) : null;
}

export const romsOf = (places: readonly DevicePlace[]) =>
  places.find((p) => p.role === 'roms');

/** `places` with that one in the place of the one of its role. */
export function withPlace(
  places: readonly DevicePlace[],
  place: DevicePlace,
): DevicePlace[] {
  const is = (p: DevicePlace) =>
    p.role === place.role && p.emulator === place.emulator;
  return places.some(is)
    ? places.map((p) => (is(p) ? place : p))
    : [...places, place];
}

/** What a read is doing, in words. */
export function readingText(
  t: TFunction,
  p: Pick<DeviceReadEvent, 'step' | 'system' | 'done' | 'total'>,
  locale: string,
  systemName: (id: string) => string,
  size: (bytes: number) => string,
): string {
  const n = (v: number) => new Intl.NumberFormat(locale).format(v);
  switch (p.step) {
    case 'games':
      return t('devices.reading.games', {
        system: p.system ? systemName(p.system) : '',
        done: n(Math.min(p.done + 1, p.total)),
        total: n(p.total),
      });
    case 'contents':
      return t('devices.reading.contents', {
        done: n(p.done),
        total: n(p.total),
      });
    case 'checking':
      return t('devices.reading.checking', {
        done: size(p.done),
        total: size(p.total),
      });
    default:
      return t(`devices.reading.${p.step}`);
  }
}

/** The folders of `device-incomplete`; with `links`, only the ones
 * that a link hides. */
export function unreadFolders(
  problem: DeviceCard['problem'],
  only: 'folders' | 'links' = 'folders',
): string[] {
  if (problem?.code !== 'device-incomplete') return [];
  const list = (problem.detail as Record<string, unknown> | undefined)?.[only];
  return Array.isArray(list)
    ? list.filter((f): f is string => typeof f === 'string')
    : [];
}

/** The first ones, and how many more: a line, not a list. */
export function someNames(
  t: TFunction,
  names: string[],
  locale: string,
  most = 5,
): string {
  const shown = names.slice(0, most).join(', ');
  const more = names.length - most;
  return more > 0
    ? counted(t, 'devices.namesAndMore', more, locale, { names: shown })
    : shown;
}

/** The counts of `device-many-missing`. */
export function missingGames(
  problem: DeviceCard['problem'],
): { missing: number; before: number } | null {
  if (problem?.code !== 'device-many-missing') return null;
  const d = problem.detail as { missing?: unknown; before?: unknown };
  return typeof d?.missing === 'number' && typeof d.before === 'number'
    ? { missing: d.missing, before: d.before }
    : null;
}

/** It is as in its last read: it was not read since it was connected. */
export const isAsLast = (d: DeviceCard): boolean =>
  d.state === 'connected' &&
  d.last_read_at !== null &&
  d.connected_since !== null &&
  d.last_read_at < d.connected_since;

export const gamesText = (t: TFunction, n: number, locale: string) =>
  counted(t, 'devices.games', n, locale);

/** `chd`, or `chd, 3 archivos`. */
export function formatOf(
  t: TFunction,
  side: DeviceRowSide,
  locale: string,
): string {
  const format = side.format || t('devices.folder');
  return side.files > 1
    ? `${format}, ${counted(t, 'devices.files', side.files, locale)}`
    : format;
}
