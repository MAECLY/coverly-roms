import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import App from '@/App';
import { I18nProvider } from '@/i18n/I18nProvider';
import type { Backend } from '@/ipc/backend';
import { setBackend } from '@/ipc/backend';
import { BackendError } from '@/ipc/errors';
import { createMockBackend } from '@/ipc/mock/mockBackend';
import type { MockLibraryScenario } from '@/ipc/mock/mockLibraryDb';
import { LATER_KEY } from '@/lib/laterJobs';
import { resetCheckStore, useCheckStore } from '@/stores/checkStore';
import { resetLibraryStore, useLibraryStore } from '@/stores/libraryStore';
import { resetMyLibraryStore } from '@/stores/myLibraryStore';
import { resetNavStore, useNavStore } from '@/stores/navStore';
import { resetSettingsStore } from '@/stores/settingsStore';
import {
  resetStorageJobStore,
  useStorageJobStore,
} from '@/stores/storageJobStore';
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
    localStorage.removeItem(LATER_KEY);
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

  it('the_keyboard_scrolls_the_page_from_the_start', async () => {
    // PageDown, End and Space go to the focused element's scroller.
    await open();
    const body = document.querySelector<HTMLElement>('.storage-body')!;
    expect(body).toHaveFocus();
    expect(body.tabIndex).toBe(-1);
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

  it('the table has the page to scroll in when the figures were there', async () => {
    await open();
    await userEvent.click(screen.getByRole('button', { name: 'Volver' }));
    const seen: Element[] = [];
    vi.spyOn(ResizeObserver.prototype, 'observe').mockImplementation((el) => {
      seen.push(el);
    });
    act(() => useNavStore.getState().openStorage());
    await screen.findByRole('grid');
    expect(seen).toContain(document.querySelector('.storage-body'));
  });

  it('a refused change does not follow into the rules', async () => {
    await open();
    act(() =>
      useStorageStore.setState({
        error: new BackendError('location-offline', 'TinyExt'),
      }),
    );
    const rules = screen.getByRole('region', {
      name: 'Dónde van los juegos nuevos',
    });
    await userEvent.click(
      within(rules).getByRole('button', { name: 'Cambiar…' }),
    );
    const dialog = await screen.findByRole('dialog');
    expect(within(dialog).queryByRole('alert')).toBeNull();
  });

  it('removing says all that is forgotten and that it cannot be undone', async () => {
    await open();
    vi.spyOn(backend, 'locationCollectionCount').mockResolvedValue(2);
    const m = await menu('TinyExt');
    await userEvent.click(within(m).getByRole('menuitem', { name: 'Quitar…' }));
    const dialog = await screen.findByRole('alertdialog');
    for (const word of [
      'etiquetas',
      'valoraciones',
      'notas',
      'estado',
      'ediciones de ficha',
      'logros',
      'colecci',
      'No se puede deshacer',
      'copia de la biblioteca',
    ])
      expect(dialog).toHaveTextContent(word);
  });

  it('closing a dialog gives the focus back to what opened it', async () => {
    await open();
    for (const [item, role] of [
      ['Quitar…', 'alertdialog'],
      ['Verificar…', 'dialog'],
    ] as const) {
      const m = await menu('TinyExt');
      await userEvent.click(within(m).getByRole('menuitem', { name: item }));
      await screen.findByRole(role);
      await userEvent.keyboard('{Escape}');
      await waitFor(() =>
        expect(
          screen.getByRole('button', { name: 'Acciones de TinyExt' }),
        ).toHaveFocus(),
      );
    }
    const change = screen.getByRole('button', { name: 'Cambiar…' });
    await userEvent.click(change);
    await screen.findByRole('dialog');
    await userEvent.keyboard('{Escape}');
    await waitFor(() => expect(change).toHaveFocus());
  });

  it('a_paused_move_stays_in_sight_until_it_goes_on', async () => {
    await open('pause-on-move');
    const view = useStorageStore.getState().view!;
    const [from, to] = view.locations;
    const movable = view.games.filter((g) => g.root_id === from!.root.id);
    act(() =>
      useStorageJobStore.getState().openMove(
        movable.slice(0, 6).map((g) => g.id),
        to!.root.id,
      ),
    );
    const go = await screen.findByRole('button', {
      name: /^Mover \d+ juegos?$/,
    });
    await waitFor(() => expect(go).toBeEnabled());
    await userEvent.click(go);
    const dialog = await screen.findByRole('dialog', { name: 'En pausa' });
    expect(dialog).toHaveTextContent(/Juegos movidos a .+: \d de \d/);
    await userEvent.keyboard('{Escape}');
    // Its strip, with the way to go on.
    const strip = await screen.findByRole('button', { name: 'Reanudar' });
    expect(strip.closest('.storage-job')).toHaveTextContent('en pausa');
    // And after the app starts again, the screen says so.
    act(() => resetStorageJobStore());
    const notice = await screen.findByRole('region', {
      name: /Quedó a medias un movimiento/,
    });
    await userEvent.click(
      within(notice).getByRole('button', { name: 'Reanudar' }),
    );
    await screen.findByRole('dialog', { name: /movidos? a/ });
    await waitFor(() =>
      expect(
        screen.queryByRole('region', { name: /Quedó a medias/ }),
      ).toBeNull(),
    );
  });

  it('a halfway move can be left for later', async () => {
    await open();
    vi.spyOn(backend, 'jobHistory').mockResolvedValue([
      {
        job: 'j1',
        root: '/x',
        created_at: '2026-12-20T10:00:00Z',
        entries: 1,
        complete: false,
        undone: false,
        kind: 'organize',
        undoable: true,
        reclaimed: 1,
      },
    ]);
    await userEvent.click(screen.getByRole('button', { name: 'Volver' }));
    act(() => useNavStore.getState().openStorage());
    const notice = await screen.findByRole('region', { name: /a medias/ });
    await userEvent.click(
      within(notice).getByRole('button', { name: 'Ahora no' }),
    );
    expect(screen.queryByRole('region', { name: /a medias/ })).toBeNull();
  });
});
