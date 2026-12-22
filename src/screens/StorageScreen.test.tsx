import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import App from '@/App';
import { I18nProvider } from '@/i18n/I18nProvider';
import type { Backend } from '@/ipc/backend';
import { setBackend } from '@/ipc/backend';
import { createMockBackend } from '@/ipc/mock/mockBackend';
import type { MockLibraryScenario } from '@/ipc/mock/mockLibraryDb';
import { resetCheckStore, useCheckStore } from '@/stores/checkStore';
import { resetLibraryStore, useLibraryStore } from '@/stores/libraryStore';
import { resetMyLibraryStore } from '@/stores/myLibraryStore';
import { resetNavStore, useNavStore } from '@/stores/navStore';
import { resetSettingsStore } from '@/stores/settingsStore';
import { resetStorageJobStore } from '@/stores/storageJobStore';
import { resetStorageStore, useStorageStore } from '@/stores/storageStore';

let backend: Backend;

async function open(library: MockLibraryScenario = 'two-locations') {
  backend = createMockBackend({
    delayMs: 0,
    now: 1_766_052_000,
    storage: null,
    library,
  });
  setBackend(backend);
  useNavStore.getState().openStorage();
  render(
    <I18nProvider locale="es">
      <App />
    </I18nProvider>,
  );
  await waitFor(() =>
    expect(useStorageStore.getState().status).not.toMatch(/idle|loading/),
  );
}

const place = (name: string) => screen.getByRole('listitem', { name });
async function menu(name: string) {
  await userEvent.click(
    within(place(name)).getByRole('button', { name: `Acciones de ${name}` }),
  );
  return screen.findByRole('menu');
}

describe('StorageScreen', () => {
  beforeEach(() => {
    resetLibraryStore();
    resetMyLibraryStore();
    resetSettingsStore();
    resetNavStore();
    resetStorageStore();
    resetStorageJobStore();
    resetCheckStore();
  });
  afterEach(() => {
    vi.restoreAllMocks();
    setBackend(null);
  });

  it('each_location_shows_three_figures', async () => {
    await open();
    for (const name of ['Macintosh HD', 'TinyExt']) {
      const row = place(name);
      expect(within(row).getByText('Tus juegos')).toBeInTheDocument();
      expect(within(row).getByText('Otros archivos')).toBeInTheDocument();
      expect(within(row).getByText('Libre')).toBeInTheDocument();
      expect(within(row).getByRole('img')).toBeInTheDocument();
    }
    expect(within(place('Macintosh HD')).getByText('Principal')).toBeVisible();
  });

  it('offline_shows_last_seen_and_no_write_actions', async () => {
    await open('two-roots');
    const row = place('TinyExt');
    expect(within(row).getByText('No conectada')).toBeInTheDocument();
    expect(within(row).getByText(/visto el/)).toBeInTheDocument();
    const m = await menu('TinyExt');
    expect(
      within(m).getByRole('menuitem', { name: 'Verificar…' }),
    ).toHaveAttribute('aria-disabled', 'true');
    expect(
      within(m).getByRole('menuitem', { name: 'Actualizar ruta…' }),
    ).toBeInTheDocument();
  });

  it('unmeasured_says_scan_to_break_down', async () => {
    await open('unmeasured');
    expect(screen.getAllByText(/sin desglosar/).length).toBeGreaterThan(0);
  });

  it('remove_dialog_names_games_and_says_files_stay', async () => {
    await open();
    const { games } = useStorageStore
      .getState()
      .view!.locations.find((l) => l.label === 'TinyExt')!;
    const m = await menu('TinyExt');
    await userEvent.click(within(m).getByRole('menuitem', { name: 'Quitar…' }));
    const dialog = await screen.findByRole('alertdialog');
    expect(dialog).toHaveTextContent('No se borra ningún archivo');
    expect(dialog).toHaveTextContent(`${games} juegos`);
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Quitar ubicación' }),
    );
    await waitFor(() =>
      expect(screen.queryByRole('listitem', { name: 'TinyExt' })).toBeNull(),
    );
  });

  it('verify_lists_missing_and_changed', async () => {
    await open();
    const m = await menu('TinyExt');
    await userEvent.click(
      within(m).getByRole('menuitem', { name: 'Verificar…' }),
    );
    const dialog = await screen.findByRole('dialog');
    expect(
      await within(dialog).findByRole('region', { name: 'Falta 1 archivo' }),
    ).toHaveTextContent('Extras/Map.png');
    expect(
      within(dialog).getByRole('region', { name: 'Ha cambiado 1 archivo' }),
    ).toHaveTextContent('data01.pak');
    const start = vi
      .spyOn(useCheckStore.getState(), 'start')
      .mockResolvedValue(undefined);
    await userEvent.click(
      within(dialog).getByRole('button', {
        name: 'Comprobar también el contenido',
      }),
    );
    expect(start.mock.calls[0]![0]).toEqual({
      kind: 'location',
      id: 'root-arcade',
    });
  });

  it('a location with nothing wrong says so', async () => {
    await open();
    const m = await menu('Macintosh HD');
    await userEvent.click(
      within(m).getByRole('menuitem', { name: 'Verificar…' }),
    );
    expect(
      await screen.findByText('Todo está en su sitio.'),
    ).toBeInTheDocument();
  });

  it('notice_offers_move_and_can_be_dismissed', async () => {
    await open('one-disk-two-locations');
    const notice = screen.getByRole('region', { name: /mismo disco/ });
    const [main, other] = useStorageStore.getState().view!.locations;
    await userEvent.click(
      within(notice).getByRole('button', {
        name: `Pasar los juegos a ${main!.label}`,
      }),
    );
    const dialog = await screen.findByRole('dialog', {
      name: `Mover ${other!.games} juegos`,
    });
    expect(
      within(dialog).getByRole('radio', { name: new RegExp('ROMS') }),
    ).toBeChecked();
    expect(await within(dialog).findByText(/mismo disco/)).toBeInTheDocument();
    await userEvent.keyboard('{Escape}');
    await userEvent.click(
      within(screen.getByRole('region', { name: /mismo disco/ })).getByRole(
        'button',
        { name: 'Dejarlo así' },
      ),
    );
    await waitFor(() =>
      expect(screen.queryByRole('region', { name: /mismo disco/ })).toBeNull(),
    );
  });

  it('an emptied location of the pair can be removed from the notice', async () => {
    await open('one-disk-two-locations');
    const [main, other] = useStorageStore.getState().view!.locations;
    act(() =>
      useStorageStore.setState((s) => ({
        view: {
          ...s.view!,
          games: s.view!.games.filter((g) => g.root_id === main!.root.id),
        },
      })),
    );
    await userEvent.click(
      screen.getByRole('button', { name: `Quitar ${other!.label}` }),
    );
    expect(await screen.findByRole('alertdialog')).toHaveTextContent(
      'No se borra ningún archivo',
    );
  });

  it('makes a location the main one', async () => {
    await open();
    const m = await menu('TinyExt');
    await userEvent.click(
      within(m).getByRole('menuitem', { name: 'Hacer principal' }),
    );
    expect(
      await within(place('TinyExt')).findByText('Principal'),
    ).toBeInTheDocument();
  });

  it('back_returns_to_where_it_opened', async () => {
    await open();
    await userEvent.click(screen.getByRole('button', { name: 'Volver' }));
    expect(useNavStore.getState().screen).toBe('main');
    // From the open library, the library again.
    await act(() => useLibraryStore.getState().openRoot('', ''));
    act(() => useNavStore.getState().openStorage());
    await userEvent.click(
      await screen.findByRole('button', { name: 'Volver' }),
    );
    expect(useLibraryStore.getState().status).toBe('ready');
    expect(useNavStore.getState().screen).toBe('main');
  });

  it('organise and duplicates opened from here come back here', () => {
    const nav = useNavStore.getState;
    nav().openStorage();
    nav().openDuplicates('/x');
    nav().openSettings();
    nav().closeSettings();
    expect(nav().screen).toBe('duplicates');
    nav().closeDuplicates();
    expect(nav().screen).toBe('storage');
    nav().closeStorage();
    nav().openOrganize('/x');
    nav().closeOrganize();
    expect(nav().screen).toBe('main');
  });

  it('without a library it says where to start', async () => {
    await open('none');
    await userEvent.click(screen.getByRole('button', { name: 'Ir a Inicio' }));
    expect(useNavStore.getState().screen).toBe('main');
  });

  it('is reached from Inicio', async () => {
    await open();
    await userEvent.click(screen.getByRole('button', { name: 'Volver' }));
    await userEvent.click(
      await screen.findByRole('button', { name: 'Almacenamiento' }),
    );
    expect(useNavStore.getState().screen).toBe('storage');
  });
});
