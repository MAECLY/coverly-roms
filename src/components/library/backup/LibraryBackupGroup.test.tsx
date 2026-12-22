import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { BackendError } from '@/ipc/errors';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import {
  createMockBackend,
  type MockBackend,
  type MockLibraryScenario,
} from '@/ipc/mock/mockBackend';
import { resetMyLibraryStore } from '@/stores/myLibraryStore';

import { LibraryBackupGroup } from './LibraryBackupGroup';

let b: MockBackend;
const MB = 1024 * 1024;

function setup(library: MockLibraryScenario) {
  b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    storage: null,
    library,
  });
  setBackend(b);
  vi.spyOn(b, 'libraryExportSize').mockImplementation(async (art) =>
    art ? 314 * MB : 2 * MB,
  );
}
const show = () =>
  render(
    <I18nProvider locale="es">
      <LibraryBackupGroup />
    </I18nProvider>,
  );

beforeEach(() => resetMyLibraryStore());
afterEach(() => {
  act(() => resetMyLibraryStore());
  vi.restoreAllMocks();
  setBackend(null);
});

describe('LibraryBackupGroup', () => {
  it('export_shows_size_and_result', async () => {
    setup('two-roots');
    const out = vi.spyOn(b, 'exportLibrary').mockResolvedValue({
      path: '/Users/demo/Desktop/Mi biblioteca.coverly-library',
      bytes: 2 * MB,
      games: 1203,
      art: 0,
    });
    show();
    const art = await screen.findByRole('checkbox', {
      name: /Incluir el arte elegido \(312/,
    });
    expect(art).toBeChecked();
    expect(
      screen.getByText(
        /Nunca los archivos de los juegos, claves de consola ni contraseñas/,
      ),
    ).toBeInTheDocument();
    await userEvent.click(art);
    await userEvent.click(
      screen.getByRole('button', { name: 'Exportar biblioteca…' }),
    );
    expect(out).toHaveBeenCalledWith(false);
    const said = await screen.findByRole('status');
    expect(said).toHaveTextContent('Biblioteca exportada: 2');
    expect(said).toHaveTextContent('Mi biblioteca.coverly-library');
  });

  it('a_cancelled_export_says_nothing', async () => {
    setup('two-roots');
    vi.spyOn(b, 'exportLibrary').mockResolvedValue(null);
    show();
    const button = screen.getByRole('button', { name: 'Exportar biblioteca…' });
    await waitFor(() => expect(button).toBeEnabled());
    await userEvent.click(button);
    await waitFor(() => expect(button).toBeEnabled());
    expect(screen.queryByRole('status')).toBeNull();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('without_a_library_there_is_nothing_to_export', async () => {
    setup('none');
    show();
    expect(
      await screen.findByText('Aún no hay biblioteca que exportar.'),
    ).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: 'Exportar biblioteca…' }),
    ).toBeDisabled();
    expect(
      screen.getByRole('button', { name: 'Importar biblioteca…' }),
    ).toBeEnabled();
  });

  it('not_empty_error_offers_export', async () => {
    setup('two-roots');
    vi.spyOn(b, 'pickFile').mockResolvedValue('/x/copy.coverly-library');
    vi.spyOn(b, 'inspectLibraryImport').mockRejectedValue(
      new BackendError('library-not-empty'),
    );
    const out = vi.spyOn(b, 'exportLibrary').mockResolvedValue(null);
    show();
    await userEvent.click(
      screen.getByRole('button', { name: 'Importar biblioteca…' }),
    );
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Tu biblioteca ya tiene juegos.',
    );
    await userEvent.click(
      screen.getByRole('button', { name: 'Exportar primero' }),
    );
    expect(out).toHaveBeenCalledWith(true);
  });
});
