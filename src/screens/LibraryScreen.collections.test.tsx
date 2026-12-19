import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import App from '@/App';
import { Toaster } from '@/components/ui/toaster';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import {
  createMockBackend,
  MOCK_LIBRARY_HOME,
  type MockBackend,
} from '@/ipc/mock/mockBackend';
import { useCollectionsStore } from '@/stores/collectionsStore';
import { resetLibraryStore, useLibraryStore } from '@/stores/libraryStore';
import {
  resetMyLibraryStore,
  useMyLibraryStore,
} from '@/stores/myLibraryStore';
import { resetNavStore } from '@/stores/navStore';
import { resetSettingsStore } from '@/stores/settingsStore';
import { useSelectionStore } from '@/stores/selectionStore';
import { useViewStore } from '@/stores/viewStore';
import { stubLayout } from '@/test/layout';

let unstub: () => void = () => {};

let backend: MockBackend;

async function openLibrary() {
  render(
    <I18nProvider locale="es">
      <App />
      <Toaster />
    </I18nProvider>,
  );
  await useMyLibraryStore.getState().load();
  const root = useMyLibraryStore
    .getState()
    .home!.roots.find((r) => r.path === MOCK_LIBRARY_HOME)!;
  await useMyLibraryStore.getState().openRoot(root.id);
  await waitFor(() => expect(useLibraryStore.getState().status).toBe('ready'));
  await waitFor(() =>
    expect(useCollectionsStore.getState().library).not.toBeNull(),
  );
  await screen.findAllByRole('gridcell');
}

/** The first tiles on screen whose game is on a connected drive. */
function onlineTiles(): HTMLElement[] {
  const view = useLibraryStore.getState().view!;
  return screen.getAllByRole('gridcell').filter((el) => {
    const id = Number(el.getAttribute('data-entry-id'));
    const e = view.entries[id];
    return e && view.locations[e.location ?? 0]?.state === 'online';
  });
}

describe('collections in the library screen (tanda 3.3)', () => {
  beforeEach(() => {
    backend = createMockBackend({ delayMs: 0, now: FIXTURE_NOW });
    setBackend(backend);
    resetLibraryStore();
    resetMyLibraryStore();
    resetSettingsStore();
    resetNavStore();
    useSelectionStore.getState().select(null);
    unstub = stubLayout(1200, 800);
  });
  afterEach(() => {
    unstub();
    act(() => {
      useCollectionsStore.getState().reset();
      useViewStore.getState().setScope({ kind: 'all' });
    });
    resetNavStore();
    setBackend(null);
  });

  it('cmd_click_toggles_shift_click_extends and selection_bar_appears_at_two', async () => {
    await openLibrary();
    const tiles = onlineTiles();
    const id = (el: HTMLElement) => Number(el.getAttribute('data-entry-id'));
    fireEvent.click(tiles[0]!);
    expect(useSelectionStore.getState().selectedId).toBe(id(tiles[0]!));
    expect(screen.queryByRole('toolbar', { name: /seleccionados/ })).toBeNull();
    fireEvent.click(tiles[2]!, { metaKey: true });
    expect([...useSelectionStore.getState().selected]).toEqual([
      id(tiles[0]!),
      id(tiles[2]!),
    ]);
    expect(
      screen.getByRole('toolbar', { name: '2 seleccionados' }),
    ).toBeInTheDocument();
    expect(tiles[2]).toHaveAttribute('aria-selected', 'true');
    // ⌘-click again: out.
    fireEvent.click(tiles[2]!, { metaKey: true });
    expect(useSelectionStore.getState().selected.has(id(tiles[2]!))).toBe(
      false,
    );
    // Shift-click: from the anchor along the view.
    fireEvent.click(tiles[0]!);
    fireEvent.click(tiles[3]!, { shiftKey: true });
    expect(useSelectionStore.getState().selected.size).toBe(4);
    await userEvent.click(
      screen.getByRole('button', { name: 'Quitar selección' }),
    );
    expect(useSelectionStore.getState().selected.size).toBe(1);
  });

  it('game_menu_by_keyboard', async () => {
    await openLibrary();
    const tile = onlineTiles()[1]!;
    fireEvent.click(tile);
    const viewRoot = document.querySelector<HTMLElement>('[data-view-root]')!;
    viewRoot.focus();
    fireEvent.keyDown(viewRoot, { key: 'F10', shiftKey: true });
    const menu = await screen.findByRole('menu', {
      name: 'Acciones del juego',
    });
    expect(
      within(menu).getByRole('menuitem', { name: 'Añadir a colección…' }),
    ).toBeInTheDocument();
    expect(
      within(menu).getByRole('menuitem', { name: 'Ocultar' }),
    ).toBeInTheDocument();
    expect(
      within(menu).getByRole('menuitem', { name: 'Ver ficha' }),
    ).toBeInTheDocument();
  });

  it('star_toggles_favorite_with_undo_toast', async () => {
    await openLibrary();
    const tile = onlineTiles().find((el) =>
      within(el).queryByRole('button', { name: 'Añadir a Favoritos' }),
    )!;
    const entryId = Number(tile.getAttribute('data-entry-id'));
    const gameId = useLibraryStore.getState().view!.entries[entryId]!.game_id!;
    await userEvent.click(
      within(tile).getByRole('button', { name: 'Añadir a Favoritos' }),
    );
    const favorites = () =>
      useCollectionsStore
        .getState()
        .collections.find((c) => c.system_key === 'favorites')!.members!;
    await waitFor(() => expect(favorites()).toContain(gameId));
    expect(
      within(tile).getByRole('button', { name: 'Quitar de Favoritos' }),
    ).toHaveAttribute('aria-pressed', 'true');
    // The click selected nothing: the star is its own control.
    expect(useSelectionStore.getState().selectedId).not.toBe(entryId);
    await userEvent.click(
      await screen.findByRole('button', { name: 'Deshacer' }),
    );
    await waitFor(() => expect(favorites()).not.toContain(gameId));
  });

  it('offline_star_disabled', async () => {
    await openLibrary();
    const view = useLibraryStore.getState().view!;
    const index = view.locations.findIndex((l) => l.state !== 'online');
    act(() =>
      useViewStore.getState().setScope({ kind: 'location', location: index }),
    );
    const away = screen.getAllByRole('gridcell').find((el) => {
      const e = view.entries[Number(el.getAttribute('data-entry-id'))];
      return e && view.locations[e.location ?? 0]?.state !== 'online';
    })!;
    const star = within(away).getByRole('button', {
      name: 'Conecta TinyExt para cambiar sus colecciones',
    });
    expect(star).toHaveAttribute('aria-disabled', 'true');
    const before = useCollectionsStore.getState().version;
    await userEvent.click(star);
    expect(useCollectionsStore.getState().version).toBe(before);
  });
});

describe('the panel star (K18)', () => {
  beforeEach(() => {
    backend = createMockBackend({ delayMs: 0, now: FIXTURE_NOW });
    setBackend(backend);
    resetLibraryStore();
    resetMyLibraryStore();
    resetSettingsStore();
    resetNavStore();
    useSelectionStore.getState().select(null);
    unstub = stubLayout(1200, 800);
  });
  afterEach(() => {
    unstub();
    act(() => useCollectionsStore.getState().reset());
    resetNavStore();
    setBackend(null);
  });

  it('sits in the panel title row and toggles Favoritos', async () => {
    await openLibrary();
    const tile = onlineTiles()[0]!;
    fireEvent.click(tile);
    const name =
      useLibraryStore.getState().view!.entries[
        Number(tile.getAttribute('data-entry-id'))
      ]!.name;
    const panel = await screen.findByRole('complementary', { name });
    const star = within(panel).getByRole('button', { name: /Favoritos/ });
    const was = star.getAttribute('aria-pressed');
    await userEvent.click(star);
    await waitFor(() =>
      expect(
        within(panel).getByRole('button', { name: /Favoritos/ }),
      ).not.toHaveAttribute('aria-pressed', was!),
    );
  });
});
