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
import { getBackend, setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, MOCK_LIBRARY_HOME } from '@/ipc/mock/mockBackend';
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

const coll = (id: string) =>
  useCollectionsStore.getState().collections.find((c) => c.id === id)!;

describe('collections grid and header (tanda 3.3 §9.3, §9.4)', () => {
  beforeEach(() => {
    setBackend(createMockBackend({ delayMs: 0, now: FIXTURE_NOW }));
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

  async function openGrid() {
    act(() => useCollectionsUiStore.getState().setGridOpen(true));
    return screen.findByRole('region', { name: 'Colecciones' });
  }

  it('grid_mosaic_or_chosen_cover', async () => {
    await openLibrary();
    // RPG pendientes gets a chosen cover.
    const rpg = coll('c-rpg');
    const backend = await getBackend();
    const change = await backend.updateCollection('c-rpg', {
      cover_game_id: rpg.members![1]!,
    });
    act(() => useCollectionsStore.getState().applyChange(change));
    const grid = await openGrid();
    expect(document.activeElement).toBe(
      within(grid).getByRole('heading', { name: 'Colecciones' }),
    );
    const tile = (id: string) =>
      grid.querySelector<HTMLElement>(`[data-collection-drop="${id}"]`)!;
    expect(tile('c-anbernic').querySelector('[data-mosaic]')).not.toBeNull();
    expect(tile('c-rpg').querySelector('[data-mosaic]')).toBeNull();
    expect(tile('c-rpg').querySelector('[data-empty]')).toBeNull();
    // Ocultos is not a tile.
    const hidden = useCollectionsStore
      .getState()
      .collections.find((c) => c.system_key === 'hidden')!;
    expect(tile(hidden.id)).toBeNull();
    await userEvent.click(
      within(tile('c-anbernic')).getByRole('button', {
        name: /^Para la Anbernic/,
      }),
    );
    expect(useViewStore.getState().scope).toEqual({
      kind: 'collection',
      id: 'c-anbernic',
    });
    expect(screen.queryByRole('region', { name: 'Colecciones' })).toBeNull();
  });

  it('empty_manual_and_zero_smart_copy', async () => {
    await openLibrary();
    const backend = await getBackend();
    let change = await backend.createCollection({
      name: 'Vacía',
      kind: 'manual',
    });
    act(() => useCollectionsStore.getState().applyChange(change));
    change = await backend.createCollection({
      name: 'Nada',
      kind: 'smart',
      rule: { v: 1, all: [{ field: 'ext', in: ['zzz'] }] },
    });
    act(() => useCollectionsStore.getState().applyChange(change));
    const grid = await openGrid();
    expect(within(grid).getByText('Arrastra juegos aquí')).toBeInTheDocument();
    expect(
      within(grid).getByText('Ningún juego cumple las reglas'),
    ).toBeInTheDocument();
    fireEvent.keyDown(
      within(grid).getByRole('heading', { name: 'Colecciones' }),
      {
        key: 'Escape',
      },
    );
    expect(useCollectionsUiStore.getState().gridOpen).toBe(false);
  });

  it('header_sort_saves_to_collection', async () => {
    await openLibrary();
    act(() =>
      useViewStore
        .getState()
        .setScope({ kind: 'collection', id: 'c-anbernic' }),
    );
    const header = await screen.findByRole('heading', {
      level: 2,
      name: /Para la Anbernic/,
    });
    const bar = header.closest('header')!;
    await userEvent.selectOptions(
      within(bar).getByRole('combobox', { name: 'Ordenar por' }),
      'year',
    );
    await waitFor(() => expect(coll('c-anbernic').sort.field).toBe('year'));
    // Leaving brings the sort from before back.
    act(() => useViewStore.getState().setScope({ kind: 'all' }));
    await waitFor(() =>
      expect(useViewStore.getState().sort.key).not.toBe('year'),
    );
    // Coming back puts the collection's own sort in the view.
    act(() =>
      useViewStore
        .getState()
        .setScope({ kind: 'collection', id: 'c-anbernic' }),
    );
    await waitFor(() => expect(useViewStore.getState().sort.key).toBe('year'));
  });

  it('manual_disabled_for_smart_with_tip', async () => {
    await openLibrary();
    act(() =>
      useViewStore
        .getState()
        .setScope({ kind: 'collection', id: 'c-snes-nocover' }),
    );
    const header = (
      await screen.findByRole('heading', { level: 2, name: /SNES sin portada/ })
    ).closest('header')!;
    const select = within(header).getByRole('combobox', {
      name: 'Ordenar por',
    });
    expect(
      within(select).getByRole('option', { name: 'Manual' }),
    ).toBeDisabled();
    expect(select).toHaveAccessibleDescription(
      'Convierte la colección en manual para ordenarla a mano',
    );
    expect(within(header).getByText(/Sistema es/)).toBeInTheDocument();
    expect(
      within(header).getByRole('button', { name: 'Editar reglas' }),
    ).toBeInTheDocument();
  });

  it('alt_arrow_reorders_manual', async () => {
    await openLibrary();
    act(() => {
      useViewStore.getState().setScope({ kind: 'collection', id: 'c-rpg' });
    });
    await screen.findByRole('heading', { level: 2, name: /RPG pendientes/ });
    await waitFor(() =>
      expect(useViewStore.getState().sort.key).toBe('manual'),
    );
    const before = coll('c-rpg').members!;
    const cells = await screen.findAllByRole('gridcell');
    fireEvent.click(cells[1]!);
    const root = document.querySelector<HTMLElement>('[data-view-root]')!;
    root.focus();
    fireEvent.keyDown(root, { key: 'ArrowLeft', altKey: true });
    await waitFor(() =>
      expect(coll('c-rpg').members!.slice(0, 2)).toEqual([
        before[1],
        before[0],
      ]),
    );
  });

  it('convert_to_manual_uses_visible_members', async () => {
    await openLibrary();
    const smart = coll('c-snes-nocover');
    act(() =>
      useViewStore
        .getState()
        .setScope({ kind: 'collection', id: 'c-snes-nocover' }),
    );
    const header = (
      await screen.findByRole('heading', { level: 2, name: /SNES sin portada/ })
    ).closest('header')!;
    const shown = Number(
      within(header)
        .getByText(/juegos?$/)
        .textContent!.replace(/\D/g, ''),
    );
    await userEvent.click(
      within(header).getByRole('button', {
        name: 'Acciones de SNES sin portada',
      }),
    );
    await userEvent.click(
      await screen.findByRole('menuitem', { name: 'Convertir en manual' }),
    );
    await waitFor(() => expect(coll(smart.id).kind).toBe('manual'));
    expect(coll(smart.id).members).toHaveLength(shown);
  });
});
