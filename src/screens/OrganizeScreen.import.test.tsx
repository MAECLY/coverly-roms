import { act, render, screen, waitFor, within } from '@testing-library/react';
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
import type { MockLibraryScenario } from '@/ipc/mock/mockLibraryDb';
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

  describe('rules per system', () => {
    const switchBackend = async (library: MockLibraryScenario) => {
      backend = createMockBackend({
        delayMs: 0,
        now: FIXTURE_NOW,
        storage: null,
        pauseAfter: null,
        library,
      });
      setBackend(backend);
      await backend.setLocationRule('gba', 'root-arcade');
    };

    it('import_notice_offers_the_other_location_or_here', async () => {
      await switchBackend('two-locations');
      renderImport();
      await ready();
      const note = await screen.findByRole('group', {
        name: /juegos de .*Game Boy Advance.* van a TinyExt/,
      });
      const before = useOrganizeStore.getState().plan!.counts.roms;
      await userEvent.click(
        within(note).getByRole('button', { name: 'Importar aquí igualmente' }),
      );
      await ready();
      expect(useOrganizeStore.getState().request?.import).toEqual({
        root_id: 'root-main',
        rules: 'ignore',
      });
      expect(useOrganizeStore.getState().plan!.counts.roms).toBeGreaterThan(
        before,
      );
      expect(screen.queryByRole('group', { name: /van a TinyExt/ })).toBeNull();
    });

    it('the other location takes only what goes there', async () => {
      await switchBackend('two-locations');
      renderImport();
      await ready();
      await userEvent.click(
        await screen.findByRole('button', { name: 'Importarlos en TinyExt' }),
      );
      await ready();
      const s = useOrganizeStore.getState();
      expect(s.request?.import).toEqual({
        root_id: 'root-arcade',
        rules: 'only',
      });
      expect(s.importing?.rootId).toBe('root-arcade');
      expect(
        s
          .plan!.items.filter((i) => i.action !== 'left')
          .every((i) => i.system_id === 'gba'),
      ).toBe(true);
      expect(
        screen.getByText(/Solo se importan los juegos que van a TinyExt/),
      ).toBeInTheDocument();
    });

    it('after the import, the rest can go to its location', async () => {
      await switchBackend('two-locations');
      renderImport();
      await ready();
      await act(() => useOrganizeStore.getState().apply());
      await waitFor(() =>
        expect(useOrganizeStore.getState().status).toBe('done'),
      );
      await userEvent.click(
        await screen.findByRole('button', { name: 'Importarlos en TinyExt' }),
      );
      await ready();
      expect(useOrganizeStore.getState().job).toBeNull();
      expect(useOrganizeStore.getState().request?.import?.rules).toBe('only');
    });

    it('a rule for an away location says so and still offers here', async () => {
      await switchBackend('two-roots');
      renderImport();
      await ready();
      const note = await screen.findByRole('group', { name: /van a TinyExt/ });
      expect(note).toHaveTextContent(/TinyExt no está conectada/);
      expect(
        within(note).queryByRole('button', { name: 'Importarlos en TinyExt' }),
      ).toBeNull();
      expect(
        within(note).getByRole('button', { name: 'Importar aquí igualmente' }),
      ).toBeInTheDocument();
    });

    it('offline_main_asks_for_another', async () => {
      await switchBackend('two-roots');
      await backend.setMainLocation('root-arcade');
      renderImport();
      await ready();
      expect(
        await screen.findByText(
          /TinyExt, tu ubicación principal, no está conectada/,
        ),
      ).toBeInTheDocument();
      const where = screen.getByRole('combobox', { name: 'Ubicación' });
      expect(where).toHaveValue('root-main');
      expect(
        within(where).getByRole('option', { name: /TinyExt/ }),
      ).toBeDisabled();
    });

    it('the location can be changed before importing', async () => {
      await switchBackend('two-locations');
      renderImport();
      await ready();
      await userEvent.selectOptions(
        await screen.findByRole('combobox', { name: 'Ubicación' }),
        'root-arcade',
      );
      await ready();
      expect(useOrganizeStore.getState().request?.import).toEqual({
        root_id: 'root-arcade',
      });
    });
  });
});
