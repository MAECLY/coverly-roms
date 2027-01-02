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
import type { MockDevicesScenario } from '@/ipc/mock/mockDevices';
import { resetDevicesStore } from '@/stores/devicesStore';
import { resetMyLibraryStore } from '@/stores/myLibraryStore';

import { LibraryBackupGroup } from './LibraryBackupGroup';

let b: MockBackend;
const MB = 1024 * 1024;

function setup(
  library: MockLibraryScenario,
  devices: MockDevicesScenario = 'none',
) {
  b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    storage: null,
    library,
    devices,
  });
  setBackend(b);
  vi.spyOn(b, 'libraryExportSize').mockImplementation(
    async (art, mine) => (art ? 314 * MB : 2 * MB) + (mine ? 3 * MB : 0),
  );
}
const show = (locale: 'es' | 'en' = 'es') =>
  render(
    <I18nProvider locale={locale}>
      <LibraryBackupGroup />
    </I18nProvider>,
  );

const reset = () => {
  resetMyLibraryStore();
  resetDevicesStore();
};
beforeEach(reset);
afterEach(() => {
  act(reset);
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
      devices: null,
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
    expect(out).toHaveBeenCalledWith(false, false);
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
    expect(out).toHaveBeenCalledWith(true, false);
  });

  it('the devices go only when they are ticked, each time', async () => {
    setup('two-roots', 'two');
    const out = vi.spyOn(b, 'exportLibrary').mockResolvedValue({
      path: '/Users/demo/Desktop/Mi biblioteca.coverly-library',
      bytes: 5 * MB,
      games: 1203,
      art: 640,
      devices: 2,
    });
    const shown = show();
    const named = { name: /^Incluir mis dispositivos \(3/ };
    const tick = await screen.findByRole('checkbox', named);
    expect(tick).not.toBeChecked();
    expect(tick).toHaveAccessibleDescription(
      'Lleva su nombre y la lista de sus juegos. No lleva números de serie ni rutas de este ordenador.',
    );
    const save = screen.getByRole('button', { name: 'Exportar biblioteca…' });
    await userEvent.click(save);
    expect(out).toHaveBeenLastCalledWith(true, false);
    await waitFor(() => expect(save).toBeEnabled());
    await userEvent.click(tick);
    await userEvent.click(save);
    expect(out).toHaveBeenLastCalledWith(true, true);
    await waitFor(() => expect(tick).not.toBeChecked());
    await userEvent.click(tick);
    shown.unmount();
    show();
    expect(await screen.findByRole('checkbox', named)).not.toBeChecked();
  });

  it('an export that was cancelled or failed keeps the tick', async () => {
    setup('two-roots', 'two');
    const out = vi.spyOn(b, 'exportLibrary').mockResolvedValue(null);
    show('en');
    const tick = await screen.findByRole('checkbox', {
      name: /^Include my devices/,
    });
    await userEvent.click(tick);
    const save = screen.getByRole('button', { name: 'Export library…' });
    await userEvent.click(save);
    await waitFor(() => expect(save).toBeEnabled());
    expect(tick).toBeChecked();
    out.mockRejectedValue(new BackendError('no-space'));
    await userEvent.click(save);
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    expect(tick).toBeChecked();
  });

  it('without a device there is no tick for them', async () => {
    setup('two-roots');
    const list = vi.spyOn(b, 'listDevices');
    show();
    await screen.findByRole('checkbox', { name: /arte elegido \(312/ });
    await waitFor(() => expect(list).toHaveBeenCalled());
    expect(screen.getAllByRole('checkbox')).toHaveLength(1);
  });
});
