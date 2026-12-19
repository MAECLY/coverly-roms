import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import {
  createMockBackend,
  MOCK_DEVICE,
  MOCK_LIBRARY_HOME,
  type MockBackend,
} from '@/ipc/mock/mockBackend';
import { resetLibraryStore, useLibraryStore } from '@/stores/libraryStore';
import { resetMyLibraryStore } from '@/stores/myLibraryStore';
import { resetNavStore, useNavStore } from '@/stores/navStore';
import { useOrganizeStore } from '@/stores/organizeStore';

import { OrganizeScreen } from './OrganizeScreen';

let backend: MockBackend;

function renderImport() {
  useNavStore.getState().openOrganize(MOCK_DEVICE, {
    layout: 'coverly-library',
    mode: 'copy',
    locked: true,
    import: {
      rootId: 'root-main',
      libraryName: 'Mi biblioteca',
      rootPath: MOCK_LIBRARY_HOME,
    },
  });
  return render(
    <I18nProvider locale="es">
      <OrganizeScreen />
    </I18nProvider>,
  );
}

const ready = () =>
  waitFor(() => expect(useOrganizeStore.getState().status).toBe('ready'));

describe('Organizar as an import', () => {
  beforeEach(() => {
    backend = createMockBackend({
      delayMs: 0,
      now: FIXTURE_NOW,
      storage: null,
      pauseAfter: null,
    });
    setBackend(backend);
    resetLibraryStore();
    resetMyLibraryStore();
    resetNavStore();
    useOrganizeStore.getState().reset();
  });
  afterEach(() => {
    useOrganizeStore.getState().reset();
    setBackend(null);
  });

  it('import_title_and_locked_layout_target', async () => {
    renderImport();
    await ready();
    expect(
      screen.getByRole('heading', {
        level: 1,
        name: 'Importar a Mi biblioteca',
      }),
    ).toBeInTheDocument();
    expect(
      screen.getByTitle(MOCK_DEVICE).textContent?.endsWith(MOCK_LIBRARY_HOME),
    ).toBe(true);
    expect(useOrganizeStore.getState().request?.import).toEqual({
      root_id: 'root-main',
    });
    expect(screen.getByRole('combobox', { name: 'Formato' })).toBeDisabled();
    expect(screen.getByRole('combobox', { name: 'Destino' })).toBeDisabled();
  });

  it('copy_is_default_and_move_shows_note', async () => {
    renderImport();
    await ready();
    const how = screen.getByRole('radiogroup', { name: 'Cómo importar' });
    expect(
      within(how).getByRole('radio', { name: 'Copiar: el origen no se toca' }),
    ).toBeChecked();
    expect(screen.queryByText(/Los archivos se moverán/)).toBeNull();
    await userEvent.click(
      within(how).getByRole('radio', {
        name: 'Mover: los archivos salen del origen',
      }),
    );
    await ready();
    expect(useOrganizeStore.getState().request?.mode).toBe('move');
    expect(
      await screen.findByText(
        `Los archivos se moverán desde ${MOCK_DEVICE}. Podrás deshacerlo desde el historial.`,
      ),
    ).toBeInTheDocument();
  });

  it('duplicates_locked_to_in_library_in_copy', async () => {
    renderImport();
    await ready();
    const dup = screen.getByRole('combobox', { name: 'Duplicados' });
    expect(dup).toBeDisabled();
    expect(dup).toHaveDisplayValue('Ya en la biblioteca: no se copian');
    await useOrganizeStore.getState().setOption({ duplicates: 'off' });
    expect(useOrganizeStore.getState().request?.duplicates).toBeUndefined();
  });

  it('result_primary_is_open_library_and_undo_import', async () => {
    renderImport();
    await ready();
    await useOrganizeStore.getState().apply();
    await waitFor(
      () => expect(useOrganizeStore.getState().status).toBe('done'),
      { timeout: 15_000 },
    );
    expect(
      await screen.findByRole('button', { name: 'Deshacer importación' }),
    ).toBeInTheDocument();
    await userEvent.click(
      screen.getByRole('button', { name: 'Abrir biblioteca' }),
    );
    await waitFor(() =>
      expect(useLibraryStore.getState().view?.root).toBe(MOCK_LIBRARY_HOME),
    );
    expect(useNavStore.getState().screen).not.toBe('organize');
  });
});
