import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { TooltipProvider } from '@/components/ui/tooltip';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { BackendError } from '@/ipc/errors';
import { createMockBackend } from '@/ipc/mock/mockBackend';
import type { PathCheck } from '@/ipc/types';
import { useLibraryStore } from '@/stores/libraryStore';
import {
  resetMyLibraryStore,
  useMyLibraryStore,
} from '@/stores/myLibraryStore';

import { UpdatePathDialog } from './UpdatePathDialog';

const TINY = {
  id: 'root-arcade',
  label: 'TinyExt',
  path: '/Volumes/TinyExt/Arcade',
};

const check = (over: Partial<PathCheck> = {}): PathCheck => ({
  found: 197,
  sampled: 200,
  accepted: true,
  old_path: TINY.path,
  new_path: '/Volumes/TinyExt 1/Arcade',
  same_volume: true,
  volume_label: 'TinyExt',
  ...over,
});

function dialog(onOpenChange = vi.fn()) {
  render(
    <I18nProvider locale="es">
      <TooltipProvider>
        <UpdatePathDialog
          open
          location={TINY}
          initialPath="/Volumes/TinyExt 1/Arcade"
          onOpenChange={onOpenChange}
        />
      </TooltipProvider>
    </I18nProvider>,
  );
  return onOpenChange;
}

describe('UpdatePathDialog', () => {
  beforeEach(() => {
    setBackend(createMockBackend({ delayMs: 0, storage: null }));
    resetMyLibraryStore();
  });
  afterEach(() => {
    vi.restoreAllMocks();
    useLibraryStore.setState({ view: null });
  });

  it('shows_sample_and_same_volume', async () => {
    vi.spyOn(useMyLibraryStore.getState(), 'checkPath').mockResolvedValue(
      check(),
    );
    dialog();
    expect(
      screen.getByRole('heading', { name: 'Actualizar la ruta de TinyExt' }),
    ).toHaveFocus();
    expect(
      await screen.findByText(
        '197 de 200 archivos de muestra están ahí, con el mismo tamaño.',
      ),
    ).toBeInTheDocument();
    expect(screen.getByText('El mismo disco: TinyExt.')).toBeInTheDocument();
    expect(screen.getByText(TINY.path)).toBeInTheDocument();
    expect(screen.getByText('/Volumes/TinyExt 1/Arcade')).toBeInTheDocument();
  });

  it('other_volume_explains_formatting', async () => {
    vi.spyOn(useMyLibraryStore.getState(), 'checkPath').mockResolvedValue(
      check({ same_volume: false, volume_label: 'NO NAME' }),
    );
    dialog();
    expect(
      await screen.findByText(
        'Otro disco: NO NAME. Es normal si lo formateaste o lo copiaste a otro.',
      ),
    ).toBeInTheDocument();
  });

  it('a_drive_with_no_name_still_shows_its_identity', async () => {
    vi.spyOn(useMyLibraryStore.getState(), 'checkPath').mockResolvedValue(
      check({ same_volume: false, volume_label: null }),
    );
    dialog();
    expect(
      await screen.findByText(
        'Otro disco, sin nombre. Es normal si lo formateaste o lo copiaste a otro.',
      ),
    ).toBeInTheDocument();
  });

  it('description_is_the_two_paths_only', async () => {
    vi.spyOn(useMyLibraryStore.getState(), 'checkPath').mockResolvedValue(
      check(),
    );
    dialog();
    const dlg = screen.getByRole('alertdialog');
    const described = document.getElementById(
      dlg.getAttribute('aria-describedby') ?? '',
    );
    expect(described).toHaveTextContent(TINY.path);
    expect(described).not.toHaveTextContent('Elegir otra carpeta…');
    expect(
      screen.getByRole('button', { name: 'Elegir otra carpeta…' }),
    ).toBeInTheDocument();
  });

  it('update_path_disabled_below_threshold', async () => {
    vi.spyOn(useMyLibraryStore.getState(), 'checkPath').mockResolvedValue(
      check({ found: 12, accepted: false }),
    );
    const update = vi.spyOn(useMyLibraryStore.getState(), 'updatePath');
    dialog();
    const low =
      'Solo 12 de 200 archivos de muestra están ahí: no parece la misma carpeta.';
    expect(await screen.findByText(low)).toBeInTheDocument();
    const button = screen.getByRole('button', { name: 'Actualizar ruta' });
    expect(button).toHaveAttribute('aria-disabled', 'true');
    act(() => button.focus());
    expect(await screen.findByRole('tooltip')).toHaveTextContent(low);
    await userEvent.click(button);
    expect(update).not.toHaveBeenCalled();
  });

  it('no_undo_note_is_shown', () => {
    vi.spyOn(useMyLibraryStore.getState(), 'checkPath').mockResolvedValue(
      check(),
    );
    dialog();
    expect(
      screen.getByText(
        'No se puede deshacer desde aquí. Coverly guarda una copia de la biblioteca cada día.',
      ),
    ).toBeInTheDocument();
  });

  it('location_online_error_is_shown_as_text', async () => {
    vi.spyOn(useMyLibraryStore.getState(), 'checkPath').mockRejectedValue(
      new BackendError('location-online', TINY.path),
    );
    dialog();
    expect(
      await screen.findByText(
        'Esa ubicación ya está conectada; no hace falta actualizar su ruta.',
      ),
    ).toBeInTheDocument();
    expect(
      screen.getByRole('button', { name: 'Actualizar ruta' }),
    ).toBeDisabled();
  });

  it('checking_is_announced_busy', () => {
    vi.spyOn(useMyLibraryStore.getState(), 'checkPath').mockReturnValue(
      new Promise(() => {}),
    );
    dialog();
    expect(screen.getByText('Comprobando…')).toBeInTheDocument();
    expect(
      screen.getByText('Lo que Coverly ha comprobado').closest('section'),
    ).toHaveAttribute('aria-busy', 'true');
  });

  it('confirm_updates_then_refreshes_open_library', async () => {
    vi.spyOn(useMyLibraryStore.getState(), 'checkPath').mockResolvedValue(
      check(),
    );
    const update = vi
      .spyOn(useMyLibraryStore.getState(), 'updatePath')
      .mockResolvedValue(true);
    const refresh = vi
      .spyOn(useLibraryStore.getState(), 'refreshLocation')
      .mockResolvedValue();
    useLibraryStore.setState({
      view: {
        library: { id: 'l', name: 'Mi biblioteca' },
        locations: [{ id: 'root-arcade' }],
      } as never,
    });
    const onOpenChange = dialog();
    const button = await screen.findByRole('button', {
      name: 'Actualizar ruta',
    });
    await waitFor(() => expect(button).toBeEnabled());
    await userEvent.click(button);
    expect(update).toHaveBeenCalledWith(
      'root-arcade',
      '/Volumes/TinyExt 1/Arcade',
    );
    await waitFor(() => expect(refresh).toHaveBeenCalledWith('root-arcade'));
    expect(onOpenChange).toHaveBeenCalledWith(false);
  });
});
