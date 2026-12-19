import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import App from '@/App';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import {
  createMockBackend,
  MOCK_LIBRARY_HOME,
  type MockBackend,
} from '@/ipc/mock/mockBackend';
import { setOnboardingSkipped } from '@/lib/onboarding';
import { resetLibraryStore } from '@/stores/libraryStore';
import { resetMyLibraryStore } from '@/stores/myLibraryStore';
import { resetNavStore } from '@/stores/navStore';
import { resetSettingsStore } from '@/stores/settingsStore';

let backend: MockBackend;

async function block() {
  render(
    <I18nProvider locale="es">
      <App />
    </I18nProvider>,
  );
  return screen.findByRole('region', { name: 'Mi biblioteca' });
}

describe('create library form', () => {
  beforeEach(() => {
    backend = createMockBackend({
      delayMs: 0,
      now: FIXTURE_NOW,
      library: 'none',
    });
    setBackend(backend);
    resetLibraryStore();
    resetMyLibraryStore();
    resetSettingsStore();
    resetNavStore();
    // Tanda A's invitation is what «Ahora no» leaves (A.2 D50).
    setOnboardingSkipped(true);
  });
  afterEach(() => {
    setBackend(null);
    setOnboardingSkipped(false);
  });

  it('invitation_with_suggestion', async () => {
    const lib = await block();
    expect(await within(lib).findByText('Crea tu biblioteca')).toBeVisible();
    expect(
      within(lib).getByText('Sugerencia: ~/Documents/ROMS'),
    ).toBeInTheDocument();
    await userEvent.click(
      within(lib).getByRole('button', { name: 'Usar esta carpeta' }),
    );
    const form = within(lib).getByRole('form', { name: 'Crea tu biblioteca' });
    expect(within(form).getByText('~/Documents/ROMS')).toBeInTheDocument();
  });

  it('form_expands_in_place_not_modal', async () => {
    const lib = await block();
    await userEvent.click(
      await within(lib).findByRole('button', { name: 'Crear biblioteca…' }),
    );
    expect(
      within(lib).getByRole('form', { name: 'Crea tu biblioteca' }),
    ).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).toBeNull();
    await userEvent.click(
      within(lib).getByRole('button', { name: 'Cancelar' }),
    );
    expect(
      within(lib).getByRole('button', { name: 'Crear biblioteca…' }),
    ).toBeInTheDocument();
  });

  it('default_name_and_master_layout', async () => {
    const lib = await block();
    await userEvent.click(
      await within(lib).findByRole('button', { name: 'Crear biblioteca…' }),
    );
    expect(within(lib).getByLabelText('Nombre')).toHaveValue('Mi biblioteca');
    const layout = within(lib).getByRole('combobox', { name: 'Estructura' });
    expect(layout).toHaveDisplayValue('Estructura maestra de Coverly');
    expect(within(lib).getByText(/PS4\/Juego\/DLC/)).toBeInTheDocument();
    // No folder yet: nothing to create.
    expect(
      within(lib).getByRole('button', { name: 'Crear biblioteca' }),
    ).toBeDisabled();
  });

  it('first_root_marked_principal_and_removable', async () => {
    backend.pickFolder = () => Promise.resolve('/Volumes/TinyExt/Arcade');
    const lib = await block();
    await userEvent.click(
      await within(lib).findByRole('button', { name: 'Usar esta carpeta' }),
    );
    await userEvent.click(
      within(lib).getByRole('button', { name: 'Añadir ubicación…' }),
    );
    const rows = within(lib).getAllByRole('listitem');
    expect(within(rows[0]!).getByText('Principal')).toBeInTheDocument();
    expect(within(rows[1]!).queryByText('Principal')).toBeNull();
    await userEvent.click(
      within(rows[0]!).getByRole('button', { name: 'Quitar ROMS' }),
    );
    const left = within(lib).getAllByRole('listitem');
    expect(left).toHaveLength(1);
    expect(within(left[0]!).getByText('Principal')).toBeInTheDocument();
  });

  it('create_shows_root_invalid_reason', async () => {
    backend.pickFolder = () => Promise.resolve(`${MOCK_LIBRARY_HOME}/GBA`);
    const lib = await block();
    await userEvent.click(
      await within(lib).findByRole('button', { name: 'Usar esta carpeta' }),
    );
    await userEvent.click(
      within(lib).getByRole('button', { name: 'Añadir ubicación…' }),
    );
    await userEvent.click(
      within(lib).getByRole('button', { name: 'Crear biblioteca' }),
    );
    expect(await within(lib).findByRole('alert')).toHaveTextContent(
      'Esa carpeta está dentro de otra ubicación de la biblioteca (o la contiene).',
    );
  });

  it('submit_creates_and_shows_library', async () => {
    const lib = await block();
    await userEvent.click(
      await within(lib).findByRole('button', { name: 'Usar esta carpeta' }),
    );
    const name = within(lib).getByLabelText('Nombre');
    await userEvent.clear(name);
    await userEvent.type(name, 'ROMs de Ana');
    await userEvent.click(
      within(lib).getByRole('button', { name: 'Crear biblioteca' }),
    );
    expect(
      await within(lib).findByRole('heading', {
        level: 3,
        name: 'ROMs de Ana',
      }),
    ).toBeInTheDocument();
    await waitFor(() =>
      expect(
        within(lib).getByRole('button', { name: 'Abrir biblioteca' }),
      ).toBeEnabled(),
    );
  });
});
