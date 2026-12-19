import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import App from '@/App';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import {
  createMockBackend,
  MOCK_DEVICE,
  MOCK_FRESH_LOCATION,
  MOCK_LIBRARY_ARCADE,
  MOCK_LIBRARY_HOME,
  type MockBackend,
} from '@/ipc/mock/mockBackend';
import { resetLibraryStore, useLibraryStore } from '@/stores/libraryStore';
import {
  resetMyLibraryStore,
  useMyLibraryStore,
} from '@/stores/myLibraryStore';
import { resetNavStore, useNavStore } from '@/stores/navStore';
import { resetSettingsStore } from '@/stores/settingsStore';
import { viewOffline } from '@/lib/locations';
import { useSelectionStore } from '@/stores/selectionStore';
import { useViewStore } from '@/stores/viewStore';

let backend: MockBackend;

async function openRoot(path: string) {
  render(
    <I18nProvider locale="es">
      <App />
    </I18nProvider>,
  );
  await useMyLibraryStore.getState().load();
  const root = useMyLibraryStore
    .getState()
    .home!.roots.find((r) => r.path === path)!;
  await useMyLibraryStore.getState().openRoot(root.id);
  await waitFor(() => expect(useLibraryStore.getState().status).toBe('ready'));
}

describe('the library screen of a library root', () => {
  beforeEach(() => {
    backend = createMockBackend({ delayMs: 0, now: FIXTURE_NOW });
    setBackend(backend);
    resetLibraryStore();
    resetMyLibraryStore();
    resetSettingsStore();
    resetNavStore();
  });
  afterEach(() => {
    resetNavStore();
    setBackend(null);
  });

  it('offline_banner_names_the_location_away', async () => {
    await openRoot(MOCK_LIBRARY_HOME);
    expect(
      await screen.findByText(
        /^TinyExt no está conectada\. Ves lo que había en la última lectura \(.+\)\.$/,
      ),
    ).toBeInTheDocument();
    expect(
      screen.getByRole('heading', { level: 1, name: 'Mi biblioteca' }),
    ).toBeInTheDocument();
    // The count, and the drives away as their own chip (never truncated).
    expect(screen.getByText('2 ubicaciones')).toBeInTheDocument();
    expect(screen.getByText('1 sin conectar')).toBeInTheDocument();
    expect(
      screen.getByTitle('2 ubicaciones, 1 sin conectar'),
    ).toBeInTheDocument();
  });

  it('file_actions_disabled_when_every_location_is_away', async () => {
    backend = createMockBackend({
      delayMs: 0,
      now: FIXTURE_NOW,
      library: 'all-offline',
    });
    setBackend(backend);
    await openRoot(MOCK_LIBRARY_ARCADE);
    const fill = await screen.findByRole('button', {
      name: 'Rellenar arte que falta',
    });
    expect(fill).toHaveAttribute('aria-disabled', 'true');
    act(() => fill.focus());
    expect(await screen.findByRole('tooltip')).toHaveTextContent(
      'Conecta Macintosh HD para hacerlo.',
    );
    await userEvent.click(fill);
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('no_root_switcher_and_games_of_both_locations', async () => {
    await openRoot(MOCK_LIBRARY_HOME);
    expect(
      screen.queryByRole('combobox', { name: 'Carpeta de la biblioteca' }),
    ).toBeNull();
    const view = useLibraryStore.getState().view!;
    expect(view.locations.map((l) => l.label)).toEqual([
      'Macintosh HD',
      'TinyExt',
    ]);
    expect(view.entries.some((e) => e.location === 1)).toBe(true);
    expect(viewOffline(view)).toBeNull();
  });

  it('a_drive_coming_back_is_read_again', async () => {
    await openRoot(MOCK_LIBRARY_HOME);
    const before = useLibraryStore.getState().view!.generation;
    const mock = (
      window as unknown as {
        __coverlyMock: {
          setLocation(l: string, s: 'online' | 'offline'): void;
        };
      }
    ).__coverlyMock;
    act(() => mock.setLocation('TinyExt', 'online'));
    await waitFor(() =>
      expect(useLibraryStore.getState().view!.generation).toBeGreaterThan(
        before,
      ),
    );
  });

  it('an_away_games_panel_names_its_drive_and_is_read_only', async () => {
    await openRoot(MOCK_LIBRARY_HOME);
    const view = useLibraryStore.getState().view!;
    const away = view.entries.find((e) => e.location === 1)!;
    act(() => {
      useSelectionStore.getState().select(away.id);
      useViewStore.getState().openDrawer();
    });
    const drawer = await screen.findByRole('complementary');
    expect(drawer).toHaveTextContent(
      'TinyExt no está conectada. Conéctala para cambiar el arte',
    );
    expect(drawer).toHaveTextContent('Ubicación');
    expect(
      screen.getByRole('button', { name: /Mostrar en|Abrir en|Finder/ }),
    ).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Identificar' })).toBeDisabled();
  });

  it('import_in_actions_menu', async () => {
    backend.pickFolder = () => Promise.resolve(MOCK_DEVICE);
    await openRoot(MOCK_LIBRARY_HOME);
    await userEvent.click(
      await screen.findByRole('button', { name: 'Importar…' }),
    );
    await waitFor(() => expect(useNavStore.getState().screen).toBe('organize'));
    expect(useNavStore.getState().organizeSource).toBe(MOCK_DEVICE);
    expect(useNavStore.getState().organizeLaunch?.import?.rootId).toBe(
      'root-main',
    );
  });
});

describe('empty systems and the drop (library A.2 D52)', () => {
  beforeEach(() => {
    backend = createMockBackend({
      delayMs: 0,
      now: FIXTURE_NOW,
      library: 'fresh',
    });
    setBackend(backend);
    resetLibraryStore();
    resetMyLibraryStore();
    resetSettingsStore();
    resetNavStore();
  });
  afterEach(() => {
    resetNavStore();
    useViewStore.setState({ overlay: 'none' });
    setBackend(null);
  });

  it('empty_library_offers_import_and_drop', async () => {
    await openRoot(MOCK_FRESH_LOCATION);
    expect(
      await screen.findByRole('heading', {
        name: 'Todavía no hay juegos en tu biblioteca',
      }),
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        'Arrastra aquí tus archivos o usa «Importar…». Se copian a tu biblioteca; los originales no se tocan.',
      ),
    ).toBeInTheDocument();
    expect(
      within(screen.getByTestId('empty-system')).getByRole('button', {
        name: 'Importar…',
      }),
    ).toBeInTheDocument();
  });

  it('zero_game_systems_listed_in_library_mode_and_open_their_empty_state', async () => {
    await openRoot(MOCK_FRESH_LOCATION);
    await userEvent.click(await screen.findByRole('tab', { name: 'Sistemas' }));
    const snes = await screen.findByRole('button', { name: /Super Nintendo/ });
    expect(snes).toHaveClass('text-cr-text-secondary');
    expect(snes).toHaveTextContent('0');
    await userEvent.click(snes);
    expect(
      await screen.findByRole('heading', {
        name: 'Todavía no hay juegos de Super Nintendo',
      }),
    ).toBeInTheDocument();
  });

  it('drag_over_shows_drop_to_import', async () => {
    await openRoot(MOCK_FRESH_LOCATION);
    await screen.findByTestId('empty-system');
    act(() => backend.emitDragOver({ x: 400, y: 300 }));
    expect(screen.getByTestId('empty-system')).toHaveAttribute(
      'data-over',
      'true',
    );
    expect(screen.getAllByText('Suelta para importar').length).toBeGreaterThan(
      0,
    );
    const empty = screen.getByTestId('empty-system');
    expect(
      within(empty).queryByRole('button', { name: 'Importar…' }),
    ).toBeNull();
    act(() => backend.emitDragOver(null));
    expect(
      within(empty).getByRole('button', { name: 'Importar…' }),
    ).toBeInTheDocument();
  });

  it('drop_starts_import_in_copy_mode_into_the_main_location', async () => {
    await openRoot(MOCK_FRESH_LOCATION);
    await screen.findByTestId('empty-system');
    let token = 0;
    act(() => {
      token = backend.emitDrop({
        names: ['Wario Land 4 (USA).gba', '/Users/demo/Desktop/Otro.sfc'],
        position: { x: 400, y: 300 },
      });
    });
    await waitFor(() => expect(useNavStore.getState().screen).toBe('organize'));
    const launch = useNavStore.getState().organizeLaunch!;
    expect(launch).toMatchObject({
      mode: 'copy',
      locked: true,
      drop: token,
      import: { rootPath: MOCK_FRESH_LOCATION },
    });
    // The second folder of the drop is left for another import.
    expect(
      await screen.findByText(
        'Importa 1 más desde /Users/demo/Desktop: esos archivos estaban en otra carpeta y no entran en esta importación.',
      ),
    ).toBeInTheDocument();
  });

  it('drop_ignored_while_a_panel_is_open', async () => {
    await openRoot(MOCK_FRESH_LOCATION);
    await screen.findByTestId('empty-system');
    act(() => useViewStore.setState({ overlay: 'jobs' }));
    act(() => {
      backend.emitDrop({
        names: ['Wario Land 4 (USA).gba'],
        position: { x: 400, y: 300 },
      });
    });
    expect(useNavStore.getState().screen).not.toBe('organize');
    expect(useNavStore.getState().organizeLaunch).toBeNull();
  });
});
