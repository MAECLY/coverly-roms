import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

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
import { resetStorageJobStore } from '@/stores/storageJobStore';
import { useCollectionsStore } from '@/stores/collectionsStore';
import { useCollectionsUiStore } from '@/stores/collectionsUiStore';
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
    resetStorageJobStore();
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

  it('game_menu_moves_to_another_location', async () => {
    await openLibrary();
    const tile = onlineTiles()[1]!;
    fireEvent.click(tile);
    const viewRoot = document.querySelector<HTMLElement>('[data-view-root]')!;
    viewRoot.focus();
    fireEvent.keyDown(viewRoot, { key: 'F10', shiftKey: true });
    const menu = await screen.findByRole('menu');
    await userEvent.click(
      within(menu).getByRole('menuitem', {
        name: 'Mover a otra ubicación…',
      }),
    );
    expect(await screen.findByRole('dialog')).toHaveTextContent(/^Mover /);
  });

  it('folder_mode_has_no_move_action', async () => {
    render(
      <I18nProvider locale="es">
        <App />
      </I18nProvider>,
    );
    await act(() => useLibraryStore.getState().open('/mock/Small library'));
    const [tile] = await screen.findAllByRole('gridcell');
    fireEvent.click(tile!);
    fireEvent.contextMenu(tile!);
    expect(
      screen.queryByRole('menuitem', { name: 'Mover a otra ubicación…' }),
    ).toBeNull();
    expect(screen.queryByRole('button', { name: 'Almacenamiento' })).toBeNull();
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

describe('group by collection and «Mostrar ocultos» (K12, K7)', () => {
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
      useViewStore.getState().setPrefs({ groupBy: 'none', view: 'covers' });
      useCollectionsStore.getState().reset();
    });
    resetNavStore();
    setBackend(null);
  });

  it('entry_in_two_sections_navigates_and_selects', async () => {
    await openLibrary();
    // Put one Favorito in RPG pendientes too.
    const fav = useCollectionsStore
      .getState()
      .collections.find((c) => c.system_key === 'favorites')!.members![0]!;
    await act(async () => {
      const change = await backend.setCollectionMembers('c-rpg', [fav], []);
      useCollectionsStore.getState().applyChange(change);
    });
    for (const view of ['covers', 'details', 'shelves'] as const) {
      act(() =>
        useViewStore.getState().setPrefs({ groupBy: 'collection', view }),
      );
      const entryId = useLibraryStore
        .getState()
        .view!.entries.find((e) => e.game_id === fav)!.id;
      const copies = await waitFor(() => {
        const found = [
          ...document.querySelectorAll<HTMLElement>(
            `[data-entry-id="${entryId}"]`,
          ),
        ];
        expect(found.length).toBe(2);
        return found;
      });
      expect(copies[0]!.id).not.toBe(copies[1]!.id);
      fireEvent.click(copies[1]!);
      expect(useSelectionStore.getState().selectedId).toBe(entryId);
      const root = document.querySelector<HTMLElement>('[data-view-root]')!;
      if (view !== 'details')
        expect(root.getAttribute('aria-activedescendant')).toBe(copies[1]!.id);
      else expect(copies[1]).toHaveAttribute('aria-selected', 'true');
    }
  });

  it('show_hidden_switch_is_session_only', async () => {
    await openLibrary();
    const total = () =>
      document.querySelectorAll('[role=gridcell][data-hidden]').length;
    expect(total()).toBe(0);
    await userEvent.click(
      screen.getByRole('button', { name: 'Opciones de vista' }),
    );
    await userEvent.click(
      screen.getByRole('switch', { name: 'Mostrar ocultos' }),
    );
    expect(useCollectionsStore.getState().showHidden).toBe(true);
    // A new library session starts with hidden games hidden again.
    act(() => useCollectionsStore.getState().reset());
    expect(useCollectionsStore.getState().showHidden).toBe(false);
  });
});

describe('collections sidebar (tanda 3.3 §9.2)', () => {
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
      useViewStore.getState().setScope({ kind: 'all' });
      useCollectionsStore.getState().reset();
      useCollectionsUiStore.setState({ dialog: null, gridOpen: false });
    });
    resetNavStore();
    setBackend(null);
  });

  async function openTab() {
    await openLibrary();
    const nav = screen.getByRole('navigation', { name: 'Vistas' });
    const tab = within(nav).queryByRole('tab', { name: 'Colecciones' });
    if (tab) await userEvent.click(tab);
    else {
      await userEvent.click(
        within(nav).getByRole('button', { name: 'Más vistas' }),
      );
      await userEvent.click(
        await screen.findByRole('menuitem', { name: 'Colecciones' }),
      );
    }
    return nav;
  }

  it('lists_system_then_own_collections_and_scopes_the_view', async () => {
    const nav = await openTab();
    const panel = within(nav).getByRole('tabpanel');
    const names = within(panel)
      .getAllByRole('button')
      .map((b) => b.textContent ?? '');
    const fav = names.findIndex((n) => n.startsWith('Favoritos'));
    const hid = names.findIndex((n) => n.startsWith('Ocultos'));
    const rpg = names.findIndex((n) => n.startsWith('RPG pendientes'));
    expect(fav).toBeGreaterThanOrEqual(0);
    expect(fav).toBeLessThan(hid);
    expect(hid).toBeLessThan(rpg);
    await userEvent.click(
      within(panel).getByRole('button', { name: /^Favoritos/ }),
    );
    expect(useViewStore.getState().scope).toEqual({
      kind: 'collection',
      id: useCollectionsStore
        .getState()
        .collections.find((c) => c.system_key === 'favorites')!.id,
    });
    await waitFor(() =>
      expect(screen.getAllByRole('gridcell')).toHaveLength(3),
    );
  });

  it('pinned_collections_show_above_the_tabs', async () => {
    await openLibrary();
    const pinned = screen.getByRole('region', { name: 'Fijadas' });
    expect(
      within(pinned).getByRole('button', { name: /^RPG pendientes/ }),
    ).toBeInTheDocument();
  });

  it('row_menu_pins_and_offers_new_collection_dialog', async () => {
    const nav = await openTab();
    const panel = within(nav).getByRole('tabpanel');
    await userEvent.click(
      within(panel).getByRole('button', {
        name: 'Acciones de Para la Anbernic',
      }),
    );
    await userEvent.click(
      await screen.findByRole('menuitem', { name: 'Fijar' }),
    );
    await waitFor(() =>
      expect(
        within(screen.getByRole('region', { name: 'Fijadas' })).getByRole(
          'button',
          { name: /^Para la Anbernic/ },
        ),
      ).toBeInTheDocument(),
    );
    await userEvent.click(
      within(panel).getByRole('button', { name: 'Nueva colección' }),
    );
    expect(await screen.findByRole('dialog')).toBeInTheDocument();
  });

  it('drag_games_onto_a_collection_adds_them_and_smart_refuses', async () => {
    const nav = await openTab();
    const panel = within(nav).getByRole('tabpanel');
    const tile = onlineTiles()[5]!;
    const entryId = Number(tile.getAttribute('data-entry-id'));
    const anbernic = panel.querySelector(
      '[data-collection-drop="c-anbernic"]',
    )!;
    const smart = panel.querySelector(
      '[data-collection-drop="c-snes-nocover"]',
    )!;
    expect(smart).toHaveAttribute('data-accepts', 'false');
    const original = document.elementFromPoint;
    const drop = async (target: Element) => {
      document.elementFromPoint = () => target;
      fireEvent.pointerDown(tile, { button: 0, clientX: 10, clientY: 10 });
      fireEvent.pointerMove(window, { clientX: 40, clientY: 40 });
      fireEvent.pointerUp(window, { clientX: 40, clientY: 40 });
    };
    try {
      const before = useCollectionsStore
        .getState()
        .collections.find((c) => c.id === 'c-snes-nocover')!;
      await drop(smart.querySelector('button')!);
      await drop(anbernic.querySelector('button')!);
      const gid = useLibraryStore.getState().view!.entries[entryId]!.game_id!;
      await waitFor(() =>
        expect(
          useCollectionsStore
            .getState()
            .collections.find((c) => c.id === 'c-anbernic')!.members,
        ).toContain(gid),
      );
      expect(
        useCollectionsStore
          .getState()
          .collections.find((c) => c.id === 'c-snes-nocover'),
      ).toEqual(before);
      expect(
        await screen.findByText(/Añadido 1 juego a Para la Anbernic/),
      ).toBeInTheDocument();
    } finally {
      document.elementFromPoint = original;
    }
  });

  it('escape_cancels_a_drag', async () => {
    const nav = await openTab();
    const panel = within(nav).getByRole('tabpanel');
    const tile = onlineTiles()[6]!;
    const anbernic = panel.querySelector(
      '[data-collection-drop="c-anbernic"]',
    )!;
    const original = document.elementFromPoint;
    document.elementFromPoint = () => anbernic;
    const spy = vi.spyOn(backend, 'setCollectionMembers');
    try {
      fireEvent.pointerDown(tile, { button: 0, clientX: 10, clientY: 10 });
      fireEvent.pointerMove(window, { clientX: 40, clientY: 40 });
      expect(document.querySelector('.drag-label')).toHaveTextContent(
        '1 juego',
      );
      fireEvent.keyDown(window, { key: 'Escape' });
      fireEvent.pointerUp(window, { clientX: 40, clientY: 40 });
      expect(document.querySelector('.drag-label')).toBeNull();
      expect(spy).not.toHaveBeenCalled();
    } finally {
      document.elementFromPoint = original;
    }
  });
});
