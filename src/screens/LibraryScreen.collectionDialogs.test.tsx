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

function onlineTiles(): HTMLElement[] {
  const view = useLibraryStore.getState().view!;
  return screen.getAllByRole('gridcell').filter((el) => {
    const e = view.entries[Number(el.getAttribute('data-entry-id'))];
    return e && view.locations[e.location ?? 0]?.state === 'online';
  });
}

async function openPicker(tiles: HTMLElement[]) {
  fireEvent.click(tiles[0]!);
  for (const t of tiles.slice(1)) fireEvent.click(t, { metaKey: true });
  const root = document.querySelector<HTMLElement>('[data-view-root]')!;
  root.focus();
  fireEvent.keyDown(root, { key: 'F10', shiftKey: true });
  const menu = await screen.findByRole('menu', { name: 'Acciones del juego' });
  await userEvent.click(
    within(menu).getByRole('menuitem', { name: 'Añadir a colección…' }),
  );
  return screen.findByRole('combobox', { name: 'Buscar colección' });
}

const byName = (name: string) =>
  useCollectionsStore.getState().collections.find((c) => c.name === name);

describe('collection dialog and picker (tanda 3.3 §9.6)', () => {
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
      useCollectionsStore.getState().reset();
      useCollectionsUiStore.setState({ dialog: null, gridOpen: false });
    });
    resetNavStore();
    setBackend(null);
  });

  it('create_validates_and_shows_exists_inline', async () => {
    await openLibrary();
    act(() => useCollectionsUiStore.getState().open({ kind: 'create' }));
    const dialog = await screen.findByRole('dialog', {
      name: 'Nueva colección',
    });
    const name = within(dialog).getByRole('textbox', { name: 'Nombre' });
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Crear' }),
    );
    expect(name).toHaveAttribute('aria-invalid', 'true');
    await userEvent.type(name, 'rpg PENDIENTES');
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Crear' }),
    );
    expect(
      await within(dialog).findByText('Ya hay una colección con ese nombre.'),
    ).toBeInTheDocument();
    await userEvent.clear(name);
    await userEvent.type(name, 'Plataformas');
    await userEvent.click(
      within(dialog).getByRole('radio', { name: 'Sin color' }),
    );
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Crear' }),
    );
    await waitFor(() => expect(byName('Plataformas')).toBeDefined());
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(await screen.findByText('Creada «Plataformas»')).toBeInTheDocument();
  });

  it('picker_tristate_and_new_collection', async () => {
    await openLibrary();
    const tiles = onlineTiles().slice(0, 2);
    const ids = tiles.map(
      (el) =>
        useLibraryStore.getState().view!.entries[
          Number(el.getAttribute('data-entry-id'))
        ]!.game_id!,
    );
    // One of the two is already in «Para la Anbernic»: mixed.
    const change = await (
      await import('@/ipc/backend')
    )
      .getBackend()
      .then((b) => b.setCollectionMembers('c-anbernic', [ids[0]!], []));
    act(() => useCollectionsStore.getState().applyChange(change));
    const input = await openPicker(tiles);
    const list = screen.getByRole('listbox');
    expect(
      within(list).getByRole('option', { name: /Para la Anbernic/ }),
    ).toHaveAttribute('aria-checked', 'mixed');
    await userEvent.type(input, 'Lote nuevo');
    await userEvent.click(
      within(list).getByRole('option', {
        name: /Nueva colección «Lote nuevo»/,
      }),
    );
    await waitFor(() => expect(byName('Lote nuevo')).toBeDefined());
    expect(byName('Lote nuevo')!.members).toEqual(expect.arrayContaining(ids));
  });

  it('enter_toggles_highlighted', async () => {
    await openLibrary();
    const tile = onlineTiles()[3]!;
    const gid =
      useLibraryStore.getState().view!.entries[
        Number(tile.getAttribute('data-entry-id'))
      ]!.game_id!;
    const input = await openPicker([tile]);
    await userEvent.type(input, 'anbernic');
    const option = within(screen.getByRole('listbox')).getByRole('option', {
      name: /Para la Anbernic/,
    });
    expect(input).toHaveAttribute('aria-activedescendant', option.id);
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(() =>
      expect(byName('Para la Anbernic')!.members).toContain(gid),
    );
    await waitFor(() => expect(option).toHaveAttribute('aria-checked', 'true'));
  });
});
