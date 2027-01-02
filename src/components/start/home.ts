/** What Inicio's library pieces share: paths, roots and devices. */
import type { LibraryHome, LibraryRoot, Volume } from '@/ipc/types';
import { shownPath } from '@/lib/shownPath';

/** The master layout every new library starts with (D5). */
export const MASTER_LAYOUT = 'coverly-library';

/** The last folder of `path`: what a root is called when its volume has
 * no label. */
export function folderName(path: string): string {
  const parts = path.split(/[\\/]/).filter(Boolean);
  return parts[parts.length - 1] ?? path;
}

/** `/Users/ana/Documents/ROMS` → `~/Documents/ROMS`. */
export function shortPath(path: string): string {
  return shownPath(path).replace(/^\/Users\/[^/]+(?=\/|$)/, '~');
}

/** The root imports go to: the main one when it can take them, else the
 * first connected, writable one. */
export function importRoot(home: LibraryHome): LibraryRoot | null {
  const ok = (r: LibraryRoot) => r.state === 'online' && r.writable;
  return home.roots.find((r) => r.main && ok(r)) ?? home.roots.find(ok) ?? null;
}

/** Why no root can take an import (`importRoot` gave none), as an i18n
 * key under `start.library` and its values: a read-only folder, a drive
 * to connect (the main root's first), or two identical drives to pick. */
export function importBlocked(home: LibraryHome): {
  key:
    'importReadOnly' | 'importNeedsVolume' | 'importAmbiguous' | 'importNone';
  values: { name: string };
} {
  const roots = [...home.roots].sort((a, b) => Number(b.main) - Number(a.main));
  const name = (r: LibraryRoot) => r.label ?? folderName(r.path);
  const readOnly = roots.find((r) => r.state === 'online' && !r.writable);
  if (readOnly)
    return { key: 'importReadOnly', values: { name: name(readOnly) } };
  const ambiguous = roots.find((r) => r.state === 'ambiguous');
  if (ambiguous)
    return { key: 'importAmbiguous', values: { name: name(ambiguous) } };
  const away = roots.find(
    (r) => r.state === 'offline' || r.state === 'missing',
  );
  if (away) return { key: 'importNeedsVolume', values: { name: name(away) } };
  return { key: 'importNone', values: { name: '' } };
}

/** Whether `path` is `dir` or inside it. */
function within(path: string, dir: string): boolean {
  const plain = (p: string) => shownPath(p).replace(/\\/g, '/');
  const [at, base] = [plain(path), plain(dir).replace(/\/+$/, '')];
  return at === base || at.startsWith(`${base}/`);
}

/** A device holds a folder of the library: importing it would import the
 * library into itself (`library-inside-source`). The webview knows the
 * volume by path only, so a connected root (or a candidate of an
 * ambiguous one) under the volume's path decides. */
export function holdsLibrary(
  volume: Volume,
  home: LibraryHome | null,
): boolean {
  if (!home?.library) return false;
  return home.roots.some(
    (r) =>
      ((r.state === 'online' || r.state === 'ambiguous') &&
        within(r.path, volume.path)) ||
      (r.candidates ?? []).some((c) => within(c, volume.path)),
  );
}
