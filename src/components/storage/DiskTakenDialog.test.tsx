import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import App from '@/App';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { createMockBackend, type MockBackend } from '@/ipc/mock/mockBackend';
import type { MockLibraryScenario } from '@/ipc/mock/mockLibraryDb';
import { setOnboardingSkipped } from '@/lib/onboarding';
import { resetLibraryStore } from '@/stores/libraryStore';
import {
  resetMyLibraryStore,
  useMyLibraryStore,
} from '@/stores/myLibraryStore';
import { resetNavStore, useNavStore } from '@/stores/navStore';
import { resetSettingsStore } from '@/stores/settingsStore';
import { resetStorageStore } from '@/stores/storageStore';

import { DiskTakenDialog } from './DiskTakenDialog';

let backend: MockBackend;

async function add(library: MockLibraryScenario, path: string) {
  backend = createMockBackend({ delayMs: 0, storage: null, library });
  backend.pickFolder = () => Promise.resolve(path);
  setBackend(backend);
  render(
    <I18nProvider locale="es">
      <App />
    </I18nProvider>,
  );
  await userEvent.click(
    await screen.findByRole('button', { name: 'Añadir ubicación…' }),
  );
  return screen.findByRole('dialog', {
    name: 'Ese disco ya tiene una ubicación',
  });
}

describe('one location per disk', () => {
  beforeEach(() => {
    resetLibraryStore();
    resetMyLibraryStore();
    resetSettingsStore();
    resetNavStore();
    resetStorageStore();
  });
  afterEach(() => {
    vi.restoreAllMocks();
    setBackend(null);
    setOnboardingSkipped(false);
  });

  it('add_on_used_disk_offers_import', async () => {
    const dialog = await add('two-locations', '/Volumes/TinyExt/Descargas');
    expect(dialog).toHaveTextContent('/Volumes/TinyExt/Arcade');
    expect(dialog).toHaveTextContent(/los juegos de Descargas/);
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Importar a TinyExt' }),
    );
    const nav = useNavStore.getState();
    expect(nav.screen).toBe('organize');
    expect(nav.organizeSource).toBe('/Volumes/TinyExt/Descargas');
    expect(nav.organizeLaunch).toMatchObject({
      flat: true,
      locked: true,
      import: { rootId: 'root-arcade', rootPath: '/Volumes/TinyExt/Arcade' },
    });
  });

  it('works from the storage screen, and the import comes back to it', async () => {
    useNavStore.getState().openStorage();
    const dialog = await add('two-locations', '/Volumes/TinyExt/Descargas');
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Importar a TinyExt' }),
    );
    expect(useNavStore.getState().screen).toBe('organize');
    useNavStore.getState().closeOrganize();
    expect(useNavStore.getState().screen).toBe('storage');
  });

  it('offline_location_on_that_disk_offers_update_path_instead', async () => {
    const dialog = await add('two-roots', '/Volumes/TinyExt/Juegos');
    expect(
      within(dialog).queryByRole('button', { name: /^Importar/ }),
    ).toBeNull();
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Actualizar ruta…' }),
    );
    expect(
      await screen.findByRole('alertdialog', { name: /ruta/i }),
    ).toBeInTheDocument();
  });

  it('a read-only location says so and offers nothing', async () => {
    render(
      <I18nProvider locale="es">
        <DiskTakenDialog
          name="TinyExt"
          location="/Volumes/TinyExt/Arcade"
          folder="/Volumes/TinyExt/X"
          onImport={null}
          onUpdatePath={null}
          onClose={() => undefined}
        />
      </I18nProvider>,
    );
    const dialog = screen.getByRole('dialog');
    expect(dialog).toHaveTextContent(/solo lectura/);
    expect(within(dialog).getAllByRole('button')).toHaveLength(2);
  });

  it('cancel_changes_nothing', async () => {
    const dialog = await add('two-locations', '/Volumes/TinyExt/Descargas');
    const before = useMyLibraryStore.getState().home;
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Cancelar' }),
    );
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(useMyLibraryStore.getState().home).toEqual(before);
    expect(useMyLibraryStore.getState().error).toBeNull();
    expect(useNavStore.getState().screen).toBe('main');
  });

  it('onboarding_second_folder_of_a_disk_explains_import', async () => {
    setOnboardingSkipped(true);
    backend = createMockBackend({ delayMs: 0, storage: null, library: 'none' });
    const paths = ['/Volumes/A/Uno', '/Volumes/A/Dos'];
    backend.pickFolder = () => Promise.resolve(paths.shift() ?? null);
    setBackend(backend);
    render(
      <I18nProvider locale="es">
        <App />
      </I18nProvider>,
    );
    await userEvent.click(
      await screen.findByRole('button', { name: 'Crear biblioteca…' }),
    );
    const form = screen.getByRole('form', { name: 'Crea tu biblioteca' });
    const pick = () =>
      userEvent.click(within(form).getByRole('button', { name: /^Añadir/ }));
    await pick();
    await within(form).findByText('Uno');
    await pick();
    await within(form).findByText('Dos');
    await userEvent.click(
      within(form).getByRole('button', { name: 'Crear biblioteca' }),
    );
    expect(await within(form).findByRole('alert')).toHaveTextContent(
      /una ubicación por disco.*podrás importar/,
    );
  });
});
