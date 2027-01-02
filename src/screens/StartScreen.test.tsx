import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  onTestFinished,
  vi,
} from 'vitest';

import App from '@/App';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import {
  createMockBackend,
  MOCK_DEVICE,
  MOCK_DOWNLOADS,
  MOCK_LIBRARY_HOME,
  type MockBackend,
} from '@/ipc/mock/mockBackend';
import type { Volume } from '@/ipc/types';
import { setOnboardingSkipped } from '@/lib/onboarding';
import { Root } from '@/Root';
import { resetDevicesStore } from '@/stores/devicesStore';
import { resetLibraryStore } from '@/stores/libraryStore';
import { resetMyLibraryStore } from '@/stores/myLibraryStore';
import { resetNavStore, useNavStore } from '@/stores/navStore';
import { resetSettingsStore } from '@/stores/settingsStore';

let backend: MockBackend;

function renderApp(locale: 'en' | 'es' = 'en') {
  return render(
    <I18nProvider locale={locale}>
      <App />
    </I18nProvider>,
  );
}

/** What is connected: the list of the drives, and the devices' own. */
function drives(list: () => Volume[]) {
  backend.mountedVolumes = () => Promise.resolve(list());
  backend.listDevices = () =>
    Promise.resolve({ devices: [], volumes: [], looks: 0 });
}

describe('Start screen', () => {
  beforeEach(() => {
    backend = createMockBackend({ delayMs: 0, now: FIXTURE_NOW });
    setBackend(backend);
    resetDevicesStore();
    resetLibraryStore();
    resetMyLibraryStore();
    resetSettingsStore();
    resetNavStore();
  });
  afterEach(() => {
    resetNavStore();
    setBackend(null);
  });

  it('lists recent folders with their ROM counts', async () => {
    renderApp();
    const small = await screen.findByRole('button', { name: /^Small library/ });
    expect(within(small).getByText('240 ROMs')).toBeInTheDocument();
  });

  it('formats recent ROM counts for the locale', async () => {
    renderApp('es');
    const fixture = await screen.findByRole('button', {
      name: /^Fixture SD \(12k\)/,
    });
    expect(within(fixture).getByText('12.000 ROMs')).toBeInTheDocument();
  });

  it('ejected_recent_is_disabled', async () => {
    renderApp();
    const ejected = await screen.findByRole('button', { name: /^EJECTED/ });
    expect(ejected).toBeDisabled();
    expect(within(ejected).getByText('Not connected')).toBeInTheDocument();
  });

  it('lists a drive of Windows once, and not one that is a device', async () => {
    const sample = createMockBackend({
      delayMs: 0,
      now: FIXTURE_NOW,
      devices: 'file-there',
    });
    const list = await sample.listDevices();
    backend.mountedVolumes = () =>
      Promise.resolve([
        { path: 'V:\\', name: 'CARD' },
        { path: 'D:\\', name: 'STICK' },
      ]);
    backend.listDevices = () =>
      Promise.resolve({
        ...list,
        devices: [{ ...list.devices[0]!, path: '\\\\?\\V:\\' }],
        volumes: [
          {
            path: '\\\\?\\D:\\',
            label: 'STICK',
            total: null,
            profile_id: null,
            boot: false,
            games_first: false,
          },
        ],
      });
    renderApp();
    expect(await screen.findAllByText('STICK')).toHaveLength(1);
    expect(screen.queryByText('CARD')).not.toBeInTheDocument();
  });

  it('opens a recent library', async () => {
    renderApp();
    await userEvent.click(
      await screen.findByRole('button', { name: /^Small library/ }),
    );
    expect(
      await screen.findByRole('heading', { level: 1, name: 'Small library' }),
    ).toBeInTheDocument();
  });

  it('opens the folder picked in the dialog', async () => {
    renderApp();
    await userEvent.click(screen.getByRole('button', { name: 'Open folder…' }));
    expect(
      await screen.findByRole('heading', {
        level: 1,
        name: 'Fixture SD (12k)',
      }),
    ).toBeInTheDocument();
  });

  it('opens a dropped folder', async () => {
    renderApp();
    await screen.findByRole('button', { name: /^Small library/ });
    const drop = new Event('drop', { cancelable: true });
    Object.defineProperty(drop, 'dataTransfer', {
      value: { files: [], getData: () => 'Small library' },
    });
    window.dispatchEvent(drop);
    expect(
      await screen.findByRole('heading', { level: 1, name: 'Small library' }),
    ).toBeInTheDocument();
  });

  it('shows_a_translated_error_when_opening_fails', async () => {
    backend.pickFolder = () => Promise.resolve('/mock/Broken');
    renderApp('es');
    await userEvent.click(
      screen.getByRole('button', { name: 'Abrir carpeta…' }),
    );
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Esta carpeta no existe: /mock/Broken',
    );
  });

  it('forgets a recent library', async () => {
    renderApp();
    await userEvent.click(
      await screen.findByRole('button', { name: 'Forget Empty library' }),
    );
    await waitFor(() =>
      expect(
        screen.queryByRole('button', { name: /^Empty library/ }),
      ).not.toBeInTheDocument(),
    );
  });

  it('names the icon-only forget button in a tooltip on keyboard focus', async () => {
    renderApp();
    const forget = await screen.findByRole('button', {
      name: 'Forget Empty library',
    });
    act(() => forget.focus());
    expect(await screen.findByRole('tooltip')).toHaveTextContent(
      'Forget Empty library',
    );
  });

  it('opens the Settings screen', async () => {
    renderApp();
    await userEvent.click(screen.getByRole('button', { name: 'Settings' }));
    expect(
      screen.getByRole('tabpanel', { name: 'General' }),
    ).toBeInTheDocument();
  });

  it('reports_a_failing_folder_picker', async () => {
    backend.pickFolder = () => Promise.reject(new Error('dialog denied'));
    renderApp();
    await userEvent.click(screen.getByRole('button', { name: 'Open folder…' }));
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: 'Open folder…' }),
    ).not.toBeDisabled();
  });

  it('lists connected drives and opens one', async () => {
    render(<Root />);
    const section = await screen.findByRole('region', {
      name: 'Devices',
    });
    await userEvent.click(
      await within(section).findByRole('button', {
        name: 'Open Small library',
      }),
    );
    expect(
      await screen.findByRole('heading', { level: 1, name: 'Small library' }),
    ).toBeInTheDocument();
  });

  it('says so when no drive is connected', async () => {
    drives(() => []);
    renderApp('es');
    const section = await screen.findByRole('region', {
      name: 'Dispositivos',
    });
    expect(
      await within(section).findByText(
        'Conecta la tarjeta de tu consola y compárala con tu biblioteca.',
      ),
    ).toBeInTheDocument();
  });

  it('reloads the drives when the window regains focus', async () => {
    let connected: Volume[] = [];
    drives(() => connected);
    renderApp();
    const section = await screen.findByRole('region', {
      name: 'Devices',
    });
    await within(section).findByText(/^Connect your console/);
    connected = [{ path: '/mock/Small library', name: 'Card' }];
    window.dispatchEvent(new Event('focus'));
    expect(
      await within(section).findByRole('button', { name: 'Open Card' }),
    ).toBeInTheDocument();
  });

  it('offers to organise a plain pile on no-profile', async () => {
    backend.pickFolder = () => Promise.resolve(MOCK_DOWNLOADS);
    const probe = vi.spyOn(backend, 'probeFolder');
    renderApp();
    await userEvent.click(screen.getByRole('button', { name: 'Open folder…' }));
    expect(
      await screen.findByRole('heading', {
        name: "This folder doesn't follow a known layout",
      }),
    ).toBeInTheDocument();
    expect(probe).toHaveBeenCalledWith(MOCK_DOWNLOADS);
    expect(probe).toHaveBeenCalledTimes(1);
    expect(
      screen.getByText(/It holds 20 files that look like ROMs/),
    ).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: 'Organise this folder…' }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: 'Choose another folder' }),
    ).toBeInTheDocument();
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });

  it('keeps the error text when nothing looks like a ROM', async () => {
    backend.pickFolder = () => Promise.resolve(MOCK_DOWNLOADS);
    backend.probeFolder = () =>
      Promise.resolve({
        rom_like: 0,
        partial_downloads: 0,
        cloud_only: 0,
        sorted_folders: [],
        writable: true,
        broad_root: false,
        truncated: false,
      });
    renderApp('es');
    await userEvent.click(
      screen.getByRole('button', { name: 'Abrir carpeta…' }),
    );
    expect(await screen.findByRole('alert')).toHaveTextContent(MOCK_DOWNLOADS);
    expect(
      screen.queryByRole('button', { name: 'Organizar esta carpeta…' }),
    ).not.toBeInTheDocument();
  });

  it('keeps the error text when the probe fails', async () => {
    backend.pickFolder = () => Promise.resolve(MOCK_DOWNLOADS);
    backend.probeFolder = () => Promise.reject(new Error('denied'));
    renderApp();
    expect(
      await screen.findByRole('button', { name: 'Open folder…' }),
    ).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Open folder…' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'No known layout was found',
    );
  });

  it('opens a folder sorted by system with the selected layout', async () => {
    backend.pickFolder = () => Promise.resolve(MOCK_DOWNLOADS);
    backend.probeFolder = () =>
      Promise.resolve({
        rom_like: 0,
        partial_downloads: 0,
        cloud_only: 0,
        sorted_folders: ['GB', 'GBA'],
        writable: true,
        broad_root: false,
        truncated: false,
      });
    const openLibrary = vi.spyOn(backend, 'openLibrary');
    renderApp();
    await userEvent.click(screen.getByRole('button', { name: 'Open folder…' }));
    const button = await screen.findByRole('button', {
      name: 'Open as organised by system',
    });
    await screen.findByRole('option', { name: 'muOS' });
    await userEvent.selectOptions(screen.getByLabelText('Layout'), 'muos');
    await userEvent.click(button);
    await waitFor(() =>
      expect(openLibrary).toHaveBeenLastCalledWith(MOCK_DOWNLOADS, 'muos'),
    );
  });

  it('organise button opens the organise screen with the source', async () => {
    backend.pickFolder = () => Promise.resolve(MOCK_DOWNLOADS);
    renderApp();
    await userEvent.click(screen.getByRole('button', { name: 'Open folder…' }));
    await userEvent.click(
      await screen.findByRole('button', { name: 'Organise this folder…' }),
    );
    expect(
      await screen.findByRole('heading', {
        level: 1,
        name: 'Organise by system',
      }),
    ).toBeInTheDocument();
    expect(useNavStore.getState().organizeSource).toBe(MOCK_DOWNLOADS);
  });

  it('choose another folder opens the picker again', async () => {
    const picks = [MOCK_DOWNLOADS, '/mock/Small library'];
    backend.pickFolder = () => Promise.resolve(picks.shift() ?? null);
    renderApp();
    await userEvent.click(screen.getByRole('button', { name: 'Open folder…' }));
    await userEvent.click(
      await screen.findByRole('button', { name: 'Choose another folder' }),
    );
    expect(
      await screen.findByRole('heading', { level: 1, name: 'Small library' }),
    ).toBeInTheDocument();
  });

  it('switches the language', async () => {
    render(<Root />);
    const select = screen.getByRole('combobox', { name: 'Language' });
    await waitFor(() => expect(select).not.toBeDisabled());
    expect(select).toHaveTextContent('System language');
    await userEvent.click(select);
    await userEvent.click(screen.getByRole('option', { name: 'Español' }));
    expect(
      await screen.findByRole('combobox', { name: 'Idioma' }),
    ).toHaveTextContent('Español');
    expect(
      await screen.findByRole('button', { name: 'Abrir carpeta…' }),
    ).toBeInTheDocument();
    expect((await backend.getSettings()).settings.general.language).toBe('es');
  });

  describe('my library', () => {
    function useLibrary(library: 'none' | 'two-roots' | 'corrupt' | 'newer') {
      backend = createMockBackend({ delayMs: 0, now: FIXTURE_NOW, library });
      setBackend(backend);
    }

    it('shows_my_library_with_roots_and_states', async () => {
      renderApp('es');
      const block = await screen.findByRole('region', {
        name: 'Mi biblioteca',
      });
      expect(
        await within(block).findByRole('heading', {
          level: 3,
          name: 'Mi biblioteca',
        }),
      ).toBeInTheDocument();
      expect(within(block).getByText('Principal')).toBeInTheDocument();
      expect(within(block).getByText('No conectada')).toBeInTheDocument();
      expect(within(block).getByText('~/Documents/ROMS')).toBeInTheDocument();
      expect(
        within(block).getByRole('list', { name: 'Sistemas de la biblioteca' }),
      ).toBeInTheDocument();
      expect(
        within(block).getByRole('button', { name: 'Abrir biblioteca' }),
      ).toBeEnabled();
    });

    it('opens the library on its main root', async () => {
      renderApp();
      await userEvent.click(
        await screen.findByRole('button', { name: 'Open library' }),
      );
      expect(
        await screen.findByRole('heading', { level: 1, name: 'Mi biblioteca' }),
      ).toBeInTheDocument();
    });

    it('devices_list_with_import_and_open', async () => {
      renderApp();
      const section = await screen.findByRole('region', { name: 'Devices' });
      const device = (await within(section).findByText('ANBERNIC')).closest(
        'li',
      )!;
      await screen.findByRole('heading', { name: 'My library' });
      await userEvent.click(
        await within(device).findByRole('button', {
          name: 'Import to library',
        }),
      );
      const nav = useNavStore.getState();
      expect(nav.screen).toBe('organize');
      expect(nav.organizeSource).toBe(MOCK_DEVICE);
      expect(nav.organizeLaunch?.import?.rootPath).toBe(MOCK_LIBRARY_HOME);
      expect(nav.organizeLaunch?.mode).toBe('copy');
      expect(nav.organizeLaunch?.locked).toBe(true);
    });

    it('device_holding_a_root_has_no_import', async () => {
      drives(() => [{ path: '/Users/demo', name: 'Macintosh HD' }]);
      renderApp();
      const section = await screen.findByRole('region', { name: 'Devices' });
      expect(
        await within(section).findByText('Holds locations of your library'),
      ).toBeInTheDocument();
      expect(
        within(section).queryByRole('button', { name: 'Import to library' }),
      ).toBeNull();
      expect(
        within(section).getByRole('button', { name: 'Open Macintosh HD' }),
      ).toBeEnabled();
    });

    it('recent_folders_renamed_and_forgettable', async () => {
      renderApp('es');
      const recent = await screen.findByRole('region', {
        name: 'Carpetas recientes',
      });
      await userEvent.click(
        await within(recent).findByRole('button', {
          name: 'Olvidar Empty library',
        }),
      );
      await waitFor(() =>
        expect(
          within(recent).queryByRole('button', { name: /^Empty library/ }),
        ).toBeNull(),
      );
    });

    it('open_folder_still_works', async () => {
      useLibrary('none');
      renderApp();
      const other = await screen.findByRole('region', {
        name: 'Other folders',
      });
      await userEvent.click(
        within(other).getByRole('button', { name: 'Open folder…' }),
      );
      expect(
        await screen.findByRole('heading', {
          level: 1,
          name: 'Fixture SD (12k)',
        }),
      ).toBeInTheDocument();
    });

    it('corrupt_database_shows_restore_and_open_folder', async () => {
      useLibrary('corrupt');
      renderApp();
      const block = await screen.findByRole('region', { name: 'My library' });
      expect(
        await within(block).findByText(/The library database can't be read/),
      ).toBeInTheDocument();
      await userEvent.click(
        within(block).getByRole('button', { name: 'Restore copy' }),
      );
      expect(
        await within(block).findByRole('button', { name: 'Open library' }),
      ).toBeInTheDocument();
      expect(
        screen.getByRole('button', { name: 'Open folder…' }),
      ).toBeEnabled();
    });

    it('a library of a newer Coverly offers to go back to its copy', async () => {
      useLibrary('newer');
      renderApp('es');
      const block = await screen.findByRole('region', {
        name: 'Mi biblioteca',
      });
      expect(
        await within(block).findByText(
          /Actualiza la app, o vuelve a la copia del .*\d{1,2}:\d{2}/,
        ),
      ).toBeInTheDocument();
      await userEvent.click(
        within(block).getByRole('button', { name: 'Restaurar copia' }),
      );
      expect(
        await within(block).findByRole('button', { name: 'Abrir biblioteca' }),
      ).toBeInTheDocument();
    });

    it('invites to create a library and uses the suggestion', async () => {
      // Tanda A's invitation is what «Ahora no» leaves (A.2 D50).
      setOnboardingSkipped(true);
      onTestFinished(() => setOnboardingSkipped(false));
      useLibrary('none');
      renderApp('es');
      const block = await screen.findByRole('region', {
        name: 'Mi biblioteca',
      });
      expect(
        await within(block).findByText('Crea tu biblioteca'),
      ).toBeInTheDocument();
      expect(
        within(block).getByText('Sugerencia: ~/Documents/ROMS'),
      ).toBeInTheDocument();
      await userEvent.click(
        within(block).getByRole('button', { name: 'Usar esta carpeta' }),
      );
      await userEvent.click(
        within(block).getByRole('button', { name: 'Crear biblioteca' }),
      );
      expect(
        await within(block).findByRole('button', { name: 'Abrir biblioteca' }),
      ).toBeInTheDocument();
    });
  });
});
