import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import App from '@/App';
import { Toaster } from '@/components/ui/toaster';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { BackendError } from '@/ipc/errors';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import {
  createMockBackend,
  MOCK_LIBRARY_HOME,
  type MockBackend,
} from '@/ipc/mock/mockBackend';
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
let backend: MockBackend;

function renderApp() {
  render(
    <I18nProvider locale="es">
      <App />
      <Toaster />
    </I18nProvider>,
  );
}

async function openLibrary() {
  renderApp();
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

const coll = (id: string) =>
  useCollectionsStore.getState().collections.find((c) => c.id === id)!;

async function openExport(ids: string[]) {
  act(() =>
    useCollectionsUiStore
      .getState()
      .open({ kind: 'export', collections: ids.map(coll) }),
  );
  return screen.findByRole('dialog', { name: 'Exportar colecciones' });
}

async function openImport(favorites = false) {
  act(() =>
    useCollectionsUiStore.getState().open({ kind: 'import', favorites }),
  );
  return screen.findByRole('dialog', {
    name: favorites ? 'Importar favoritos' : 'Importar colecciones',
  });
}

describe('export and import collections (tanda 3.3 K20, K21)', () => {
  beforeEach(() => {
    backend = createMockBackend({ delayMs: 0, now: FIXTURE_NOW });
    setBackend(backend);
    resetLibraryStore();
    resetMyLibraryStore();
    resetSettingsStore();
    resetNavStore();
    useSelectionStore.getState().select(null);
    unstub = stubLayout(1200, 800);
  });
  afterEach(() => {
    unstub();
    vi.restoreAllMocks();
    act(() => {
      useCollectionsStore.getState().reset();
      useCollectionsUiStore.setState({ dialog: null, gridOpen: false });
    });
    resetNavStore();
    setBackend(null);
  });

  it('export_formats_and_rom_path', async () => {
    await openLibrary();
    const spy = vi.spyOn(backend, 'exportCollections');
    vi.spyOn(backend, 'pickFolder').mockResolvedValue('/Users/demo/Desktop');
    const dialog = await openExport(['c-rpg']);
    expect(
      within(dialog)
        .getAllByRole('radio')
        .map((r) => r.closest('label')!.textContent),
    ).toEqual([
      'Coverly (JSON)',
      'ES-DE (colección propia)',
      'RetroArch (lista .lpl)',
    ]);
    // JSON takes no ROM folder.
    expect(within(dialog).queryByRole('textbox')).toBeNull();
    await userEvent.click(
      within(dialog).getByRole('radio', { name: 'RetroArch (lista .lpl)' }),
    );
    await userEvent.type(
      within(dialog).getByRole('textbox', {
        name: 'Carpeta de ROMs en el dispositivo (opcional)',
      }),
      '/storage/roms',
    );
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Exportar…' }),
    );
    await waitFor(() =>
      expect(spy).toHaveBeenCalledWith(
        ['c-rpg'],
        'retroarch',
        '/Users/demo/Desktop',
        { rom_path: '/storage/roms' },
      ),
    );
  });

  it('rom_path_hint_follows_the_format', async () => {
    await openLibrary();
    const dialog = await openExport(['c-rpg']);
    await userEvent.click(
      within(dialog).getByRole('radio', { name: 'ES-DE (colección propia)' }),
    );
    expect(dialog).toHaveTextContent('Vacío: %ROMPATH%');
    await userEvent.click(
      within(dialog).getByRole('radio', { name: 'RetroArch (lista .lpl)' }),
    );
    expect(dialog).toHaveTextContent('Vacío: la carpeta actual de cada juego');
  });

  it('export_report_counts_skipped', async () => {
    await openLibrary();
    vi.spyOn(backend, 'pickFolder').mockResolvedValue('/Users/demo/Desktop');
    vi.spyOn(backend, 'exportCollections').mockResolvedValue({
      files: ['/Users/demo/Desktop/custom-RPG pendientes.cfg'],
      games: 6,
      skipped_offline: 2,
      skipped_no_folder: 1,
      skipped_bad_path: 1,
      renamed: 1,
    });
    const dialog = await openExport(['c-rpg']);
    await userEvent.click(
      within(dialog).getByRole('radio', { name: 'ES-DE (colección propia)' }),
    );
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Exportar…' }),
    );
    const status = await within(dialog).findByRole('status');
    expect(status).toHaveTextContent('Exportados 6 juegos');
    expect(status).toHaveTextContent('custom-RPG pendientes.cfg');
    expect(status).toHaveTextContent(
      '2 sin exportar porque su disco no está conectado',
    );
    expect(status).toHaveTextContent('1 sin exportar porque ES-DE');
    expect(status).toHaveTextContent(
      '1 sin exportar porque su ruta tiene un carácter que ES-DE no admite',
    );
    expect(status).toHaveTextContent(
      'Ya había un archivo con ese nombre: se ha dejado como estaba',
    );
  });

  it('import_preview_found_missing_and_methods', async () => {
    await openLibrary();
    vi.spyOn(backend, 'pickFile').mockResolvedValue(
      '/Users/demo/Desktop/Plataformas.lpl',
    );
    const dialog = await openImport();
    await userEvent.selectOptions(
      within(dialog).getByRole('combobox', { name: 'Formato' }),
      'retroarch',
    );
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Elegir archivo…' }),
    );
    expect(
      await within(dialog).findByText('Encontrados (6)'),
    ).toBeInTheDocument();
    expect(within(dialog).getByText('Sin encontrar (1)')).toBeInTheDocument();
    for (const m of ['por id', 'por contenido', 'por ruta'])
      expect(within(dialog).getAllByText(m).length).toBeGreaterThan(0);
    expect(within(dialog).getAllByText('por nombre: revísalo')).toHaveLength(2);
  });

  it('name_matches_start_unticked', async () => {
    await openLibrary();
    vi.spyOn(backend, 'pickFile').mockResolvedValue('/x/Plataformas.lpl');
    const dialog = await openImport();
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Elegir archivo…' }),
    );
    await within(dialog).findByText('Encontrados (6)');
    const rows = within(dialog)
      .getAllByRole('checkbox')
      .map((cb) => ({
        checked: cb.getAttribute('aria-checked') === 'true',
        name: cb.closest('label')!.textContent!,
      }));
    for (const r of rows)
      expect(r.checked).toBe(!r.name.includes('por nombre'));
    // Untick one more and import: 3 games.
    await userEvent.click(within(dialog).getAllByRole('checkbox')[0]!);
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Importar' }),
    );
    expect(await screen.findByText('Importados 3 juegos')).toBeInTheDocument();
    const made = useCollectionsStore
      .getState()
      .collections.find((c) => c.name === 'Plataformas')!;
    expect(made.members).toHaveLength(3);
  });

  it('export_asks_before_replacing_a_file (Miguel Q3)', async () => {
    await openLibrary();
    vi.spyOn(backend, 'pickFolder').mockResolvedValue('/Users/demo/ES-DE');
    vi.spyOn(backend, 'exportConflicts').mockResolvedValue([
      '/Users/demo/ES-DE/custom-RPG pendientes.cfg',
    ]);
    const spy = vi.spyOn(backend, 'exportCollections');
    const dialog = await openExport(['c-rpg']);
    await userEvent.click(
      within(dialog).getByRole('radio', { name: 'ES-DE (colección propia)' }),
    );
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Exportar…' }),
    );
    // Nothing is written until the person picks.
    expect(
      await within(dialog).findByText(
        'Ya hay un archivo con ese nombre en esa carpeta:',
      ),
    ).toBeInTheDocument();
    expect(dialog).toHaveTextContent('custom-RPG pendientes.cfg');
    expect(spy).not.toHaveBeenCalled();
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Sustituir' }),
    );
    expect(spy).toHaveBeenCalledWith(['c-rpg'], 'esde', '/Users/demo/ES-DE', {
      overwrite: true,
    });
    expect(await within(dialog).findByRole('status')).toBeInTheDocument();
  });

  it('export_keep_both_writes_a_numbered_copy', async () => {
    await openLibrary();
    vi.spyOn(backend, 'pickFolder').mockResolvedValue('/Users/demo/ES-DE');
    vi.spyOn(backend, 'exportConflicts').mockResolvedValue([
      '/Users/demo/ES-DE/custom-RPG pendientes.cfg',
    ]);
    const spy = vi.spyOn(backend, 'exportCollections');
    const dialog = await openExport(['c-rpg']);
    await userEvent.click(
      within(dialog).getByRole('radio', { name: 'ES-DE (colección propia)' }),
    );
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Exportar…' }),
    );
    await userEvent.click(
      await within(dialog).findByRole('button', {
        name: 'Guardar con otro nombre',
      }),
    );
    expect(spy).toHaveBeenCalledWith(['c-rpg'], 'esde', '/Users/demo/ES-DE', {
      overwrite: false,
    });
  });

  it('renamed_note_when_name_taken', async () => {
    await openLibrary();
    vi.spyOn(backend, 'pickFile').mockResolvedValue(
      '/x/custom-RPG pendientes.cfg',
    );
    const dialog = await openImport();
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Elegir archivo…' }),
    );
    expect(
      await within(dialog).findByText(
        'Se importará como «RPG pendientes (2)» porque ya existe una con ese nombre',
      ),
    ).toBeInTheDocument();
    // Adding to an existing collection instead: no rename.
    await userEvent.selectOptions(
      within(dialog).getByRole('combobox', { name: 'Añadir a' }),
      'c-anbernic',
    );
    expect(within(dialog).queryByText(/Se importará como/)).toBeNull();
  });

  it('favorites_import_targets_favorites', async () => {
    await openLibrary();
    const spy = vi.spyOn(backend, 'previewCollectionImport');
    vi.spyOn(backend, 'pickFile').mockResolvedValue('/x/content_favorites.lpl');
    const dialog = await openImport(true);
    expect(
      within(within(dialog).getByRole('combobox', { name: 'Formato' }))
        .getAllByRole('option')
        .map((o) => o.textContent),
    ).toEqual(['Favoritos de RetroArch', 'Favoritos de ES-DE (gamelist.xml)']);
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Elegir archivo…' }),
    );
    expect(
      await within(dialog).findByRole('heading', { name: 'Favoritos' }),
    ).toBeInTheDocument();
    expect(spy).toHaveBeenCalledWith(
      '/x/content_favorites.lpl',
      'retroarch-favorites',
    );
    expect(
      within(dialog).queryByRole('combobox', { name: 'Añadir a' }),
    ).toBeNull();
    const before = coll('c-favorites').members!.length;
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Importar' }),
    );
    await waitFor(() =>
      expect(coll('c-favorites').members!.length).toBeGreaterThan(before),
    );
  });

  it('expired_preview_message', async () => {
    await openLibrary();
    vi.spyOn(backend, 'pickFile').mockResolvedValue('/x/Plataformas.lpl');
    vi.spyOn(backend, 'applyCollectionImport').mockRejectedValue(
      new BackendError('import-expired'),
    );
    const dialog = await openImport();
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Elegir archivo…' }),
    );
    await within(dialog).findByText('Encontrados (6)');
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Importar' }),
    );
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(
      'La vista previa caducó: vuelve a abrir el archivo',
    );
  });
});

describe('removing a location (tanda 3.3 Q-K4)', () => {
  beforeEach(() => {
    backend = createMockBackend({ delayMs: 0, now: FIXTURE_NOW });
    setBackend(backend);
    resetLibraryStore();
    resetMyLibraryStore();
    resetSettingsStore();
    resetNavStore();
  });
  afterEach(() => {
    vi.restoreAllMocks();
    resetNavStore();
    setBackend(null);
  });

  it('removal_note_shows_count', async () => {
    renderApp();
    await useMyLibraryStore.getState().load();
    await act(async () => {
      await useMyLibraryStore.getState().addLocation('/Volumes/Spare/ROMs');
    });
    vi.spyOn(backend, 'locationCollectionCount').mockResolvedValue(2);
    const remove = await screen.findAllByRole('button', {
      name: /^Quitar de la biblioteca/,
    });
    await userEvent.click(remove.at(-1)!);
    const alert = await screen.findByRole('alertdialog');
    expect(alert).toHaveTextContent('Sus juegos saldrán de 2 colecciones');
    expect(alert).toHaveTextContent(/no se puede deshacer/i);
    await userEvent.click(
      within(alert).getByRole('button', { name: 'Quitar ubicación' }),
    );
    await waitFor(() =>
      expect(
        useMyLibraryStore
          .getState()
          .home!.roots.some((r) => r.path === '/Volumes/Spare/ROMs'),
      ).toBe(false),
    );
  });

  it('removal_asks_even_without_collections', async () => {
    renderApp();
    await useMyLibraryStore.getState().load();
    await act(async () => {
      await useMyLibraryStore.getState().addLocation('/Volumes/Spare/ROMs');
    });
    vi.spyOn(backend, 'locationCollectionCount').mockResolvedValue(0);
    const remove = await screen.findAllByRole('button', {
      name: /^Quitar de la biblioteca/,
    });
    await userEvent.click(remove.at(-1)!);
    const alert = await screen.findByRole('alertdialog');
    // Tags, player state and sheet edits go with it: always said.
    expect(alert).toHaveTextContent(/etiquetas, valoraciones, notas/);
    expect(alert).not.toHaveTextContent(/colecci/);
    expect(
      useMyLibraryStore
        .getState()
        .home!.roots.some((r) => r.path === '/Volumes/Spare/ROMs'),
    ).toBe(true);
    await userEvent.click(
      within(alert).getByRole('button', { name: 'Cancelar' }),
    );
  });

  it('removal_asks_when_the_count_fails', async () => {
    renderApp();
    await useMyLibraryStore.getState().load();
    await act(async () => {
      await useMyLibraryStore.getState().addLocation('/Volumes/Spare/ROMs');
    });
    vi.spyOn(backend, 'locationCollectionCount').mockRejectedValue(
      new Error('database is locked'),
    );
    const remove = await screen.findAllByRole('button', {
      name: /^Quitar de la biblioteca/,
    });
    await userEvent.click(remove.at(-1)!);
    const alert = await screen.findByRole('alertdialog');
    expect(alert).toHaveTextContent(
      'Sus juegos saldrán de las colecciones en las que estén',
    );
    // Nothing is removed until the person says so.
    expect(
      useMyLibraryStore
        .getState()
        .home!.roots.some((r) => r.path === '/Volumes/Spare/ROMs'),
    ).toBe(true);
    await userEvent.click(
      within(alert).getByRole('button', { name: 'Cancelar' }),
    );
    expect(
      useMyLibraryStore
        .getState()
        .home!.roots.some((r) => r.path === '/Volumes/Spare/ROMs'),
    ).toBe(true);
  });
});
