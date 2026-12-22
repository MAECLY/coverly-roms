import type { LibraryHome } from '@/ipc/types';

import { useNavStore } from './navStore';

/** «Organizar» with the library's import preset (D23): `source` into the
 * location `root`. */
export function openImport(
  source: string,
  root: { id: string; path: string },
  library: NonNullable<LibraryHome['library']>,
): void {
  useNavStore.getState().openOrganize(source, {
    layout: library.layout,
    mode: 'copy',
    flat: true,
    locked: true,
    import: { rootId: root.id, libraryName: library.name, rootPath: root.path },
  });
}
