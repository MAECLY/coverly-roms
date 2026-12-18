/** What Inicio's library pieces share: paths, roots and devices. */
import type { LibraryHome, LibraryRoot, Volume } from '@/ipc/types';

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
  return path.replace(/^\/Users\/[^/]+(?=\/|$)/, '~');
}

/** The root imports go to: the main one when it can take them, else the
 * first connected, writable one. */
export function importRoot(home: LibraryHome): LibraryRoot | null {
  const ok = (r: LibraryRoot) => r.state === 'online' && r.writable;
  return home.roots.find((r) => r.main && ok(r)) ?? home.roots.find(ok) ?? null;
}

/** Whether `path` is `dir` or inside it. */
function within(path: string, dir: string): boolean {
  const base = dir.replace(/\/+$/, '');
  return path === base || path.startsWith(`${base}/`);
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
