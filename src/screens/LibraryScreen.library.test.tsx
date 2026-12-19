import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import App from '@/App';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import {
  createMockBackend,
  MOCK_DEVICE,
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
