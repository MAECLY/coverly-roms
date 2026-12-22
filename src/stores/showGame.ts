import type { GameStorage } from '@/ipc/types';

import { useFilterStore } from './filterStore';
import { useLibraryStore } from './libraryStore';
import { useNavStore } from './navStore';
import { useSelectionStore } from './selectionStore';
import { useStorageStore } from './storageStore';
import { useViewStore } from './viewStore';

/** «Mostrar en la biblioteca»: the library, every game, this one
 * selected. A library that was not open is opened. */
export async function showGame(
  game: Pick<GameStorage, 'id' | 'root_id' | 'rel_path'>,
): Promise<void> {
  const library = useLibraryStore.getState;
  useNavStore.getState().closeStorage();
  await useStorageStore.getState().leave();
  if (!library().view?.library) {
    library().close();
    await library().openRoot('', '');
  }
  const view = library().view;
  if (!view) return;
  useViewStore.getState().closeFullSheet();
  useViewStore.getState().setScope({ kind: 'all' });
  useFilterStore.getState().reset();
  const at = view.locations.findIndex((l) => l.id === game.root_id);
  const entry =
    view.entries.find((e) => e.game_id === game.id) ??
    view.entries.find(
      (e) => (e.location ?? 0) === at && e.rel_path === game.rel_path,
    );
  if (entry) useSelectionStore.getState().select(entry.id);
}
