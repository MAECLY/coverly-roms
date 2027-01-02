import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { LibraryBlock } from '@/components/start/LibraryBlock';
import { toast, Toaster } from '@/components/ui/toaster';
import { TooltipProvider } from '@/components/ui/tooltip';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { BackendError } from '@/ipc/errors';
import type { LibraryHome } from '@/ipc/types';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, type MockBackend } from '@/ipc/mock/mockBackend';
import { setOnboardingSkipped } from '@/lib/onboarding';
import {
  resetMyLibraryStore,
  useMyLibraryStore,
} from '@/stores/myLibraryStore';

import { ImportLibraryButton } from './ImportLibraryDialog';

let b: MockBackend;

beforeEach(() => {
  resetMyLibraryStore();
  b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    storage: null,
    library: 'none',
  });
  setBackend(b);
  vi.spyOn(b, 'pickFile').mockResolvedValue('/x/Mi copia.coverly-library');
});
afterEach(() => {
  act(() => {
    toast.dismiss();
    resetMyLibraryStore();
  });
  vi.restoreAllMocks();
  setBackend(null);
});

const show = () =>
  render(
    <I18nProvider locale="es">
      <ImportLibraryButton />
      <Toaster />
    </I18nProvider>,
  );

async function preview() {
  await userEvent.click(
    screen.getByRole('button', { name: 'Importar biblioteca…' }),
  );
  return screen.findByRole('dialog', { name: 'Importar «Mi biblioteca»' });
}

describe('ImportLibraryButton', () => {
  it('says that the devices do not travel', async () => {
    show();
    const dialog = await preview();
    expect(dialog).toHaveTextContent(
      'Tus dispositivos no viajan en este archivo. Añádelos otra vez.',
    );
    expect(dialog).not.toHaveTextContent('Dispositivos:');
    expect(dialog).not.toHaveTextContent('esta biblioteca se guarda');
  });

  it.each([
    [
      'es',
      1,
      'El dispositivo de esta biblioteca se guarda aparte. Deshacer lo devuelve.',
    ],
    [
      'es',
      2,
      'Los 2 dispositivos de esta biblioteca se guardan aparte. Deshacer los devuelve.',
    ],
    [
      'en',
      2,
      'The 2 devices of this library are kept aside. Undo brings them back.',
    ],
  ] as const)(
    'says how many devices come, and of the ones that are here (%s, %i)',
    async (locale, here, aside) => {
      const inspect = b.inspectLibraryImport;
      vi.spyOn(b, 'inspectLibraryImport').mockImplementation(async (path) => ({
        ...(await inspect(path)),
        devices: 3,
        devices_here: here,
      }));
      render(
        <I18nProvider locale={locale}>
          <ImportLibraryButton />
        </I18nProvider>,
      );
      await userEvent.click(screen.getByRole('button'));
      const dialog = await screen.findByRole('dialog');
      expect(dialog).toHaveTextContent(
        locale === 'es'
          ? 'Dispositivos: 3Se conectan otra vez: Coverly preguntará cuál es cada tarjeta.'
          : 'Devices: 3They connect again: Coverly will ask which card is which.',
      );
      expect(dialog).toHaveTextContent(aside);
      expect(dialog).not.toHaveTextContent('no viajan');
    },
  );

  it('the devices are asked for again after it and its undo', async () => {
    const list = vi.spyOn(b, 'listDevices');
    await act(() => useMyLibraryStore.getState().load());
    const { token } = await b.inspectLibraryImport('/x/Mi.coverly-library');
    await act(async () => {
      await useMyLibraryStore.getState().applyImport(token);
    });
    await waitFor(() => expect(list).toHaveBeenCalledTimes(1));
    await act(() => useMyLibraryStore.getState().undoImport());
    await waitFor(() => expect(list).toHaveBeenCalledTimes(2));
  });

  it('preview_lists_locations_states', async () => {
    show();
    const dialog = await preview();
    expect(b.pickFile).toHaveBeenCalledWith(['coverly-library']);
    expect(dialog).toHaveTextContent('con Coverly 0.9.0');
    for (const [label, value] of [
      ['Juegos', '812'],
      ['Colecciones', '6'],
      ['Etiquetas', '4'],
      ['Arte', '640'],
    ] as const) {
      const dt = within(dialog).getByText(label, { selector: 'dt' });
      expect(dt.nextElementSibling).toHaveTextContent(value);
    }
    const rows = within(dialog).getAllByRole('listitem');
    expect(rows).toHaveLength(3);
    expect(rows[0]).toHaveTextContent('Conectada');
    expect(rows[1]).toHaveTextContent('Encontrada en /Volumes/SD/Roms');
    expect(rows[2]).toHaveTextContent('Sin conectar: la verás en gris');
    expect(dialog.textContent).not.toContain(' · ');
  });

  it('import_then_undo', async () => {
    const apply = vi.spyOn(b, 'applyLibraryImport');
    const undo = vi.spyOn(b, 'undoLibraryImport');
    show();
    const dialog = await preview();
    const load = vi.spyOn(b, 'libraryHome');
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Importar' }),
    );
    expect(await screen.findByText('Importados 812 juegos')).toBeVisible();
    expect(apply).toHaveBeenCalledTimes(1);
    expect(load).toHaveBeenCalled();
    expect(screen.queryByRole('dialog')).toBeNull();
    await userEvent.click(screen.getByRole('button', { name: 'Deshacer' }));
    await waitFor(() => expect(undo).toHaveBeenCalled());
    expect(await screen.findByText('Importación deshecha')).toBeInTheDocument();
  });

  it('an_expired_preview_is_said_in_the_dialog', async () => {
    vi.spyOn(b, 'applyLibraryImport').mockRejectedValue(
      new BackendError('import-expired'),
    );
    show();
    const dialog = await preview();
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Importar' }),
    );
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(
      'La vista previa caducó',
    );
  });

  it('a_foreign_or_newer_file_is_said_in_its_own_words', async () => {
    const inspect = vi
      .spyOn(b, 'inspectLibraryImport')
      .mockRejectedValue(new BackendError('import-format', 'x'));
    show();
    const button = screen.getByRole('button', { name: 'Importar biblioteca…' });
    await userEvent.click(button);
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Ese archivo no es una copia de biblioteca de Coverly',
    );
    inspect.mockRejectedValue(
      new BackendError('import-format', 'windows-name:SNES/AC: DC.sfc'),
    );
    await userEvent.click(button);
    await waitFor(() =>
      expect(screen.getByRole('alert')).toHaveTextContent(
        'Windows no permite \\ ni : en los nombres, y esta copia tiene «SNES/AC: DC.sfc»',
      ),
    );
    inspect.mockRejectedValue(new BackendError('library-newer'));
    await userEvent.click(button);
    await waitFor(() =>
      expect(screen.getByRole('alert')).toHaveTextContent(
        'Esta copia es de una versión más nueva de Coverly.',
      ),
    );
  });
});

describe('Inicio without a library', () => {
  const HOME: LibraryHome = {
    library: null,
    roots: [],
    systems: [],
  } as unknown as LibraryHome;
  it.each([true, false])(
    'start_screen_offers_import_without_library (guide skipped: %s)',
    async (skipped) => {
      setOnboardingSkipped(skipped);
      act(() => useMyLibraryStore.setState({ home: HOME, status: 'ready' }));
      render(
        <I18nProvider locale="es">
          <TooltipProvider>
            <LibraryBlock
              onOpen={() => undefined}
              onImport={() => undefined}
              opening={false}
            />
          </TooltipProvider>
        </I18nProvider>,
      );
      await userEvent.click(
        screen.getByRole('button', {
          name: 'Importar una biblioteca exportada…',
        }),
      );
      expect(
        await screen.findByRole('dialog', { name: 'Importar «Mi biblioteca»' }),
      ).toBeInTheDocument();
      setOnboardingSkipped(false);
    },
  );
});
