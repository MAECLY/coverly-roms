import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend, type Backend } from '@/ipc/backend';
import { BackendError } from '@/ipc/errors';
import { createMockBackend } from '@/ipc/mock/mockBackend';
import type { MockLibraryScenario } from '@/ipc/mock/mockLibraryDb';
import { resetLibraryStore } from '@/stores/libraryStore';
import { resetMyLibraryStore } from '@/stores/myLibraryStore';
import {
  resetStorageJobStore,
  useStorageJobStore,
} from '@/stores/storageJobStore';
import { resetStorageStore, useStorageStore } from '@/stores/storageStore';

import { StorageJobHost } from './StorageJobHost';

let backend: Backend;
const view = () => useStorageStore.getState().view!;
const idOf = (title: string) => view().games.find((g) => g.title === title)!.id;
const placeOf = (title: string) =>
  view().games.find((g) => g.title === title)!.root_id;

async function open(titles: string[], library: MockLibraryScenario) {
  backend = createMockBackend({ delayMs: 0, storage: null, library });
  setBackend(backend);
  await useStorageStore.getState().load();
  render(
    <I18nProvider locale="es">
      <StorageJobHost />
    </I18nProvider>,
  );
  const ids = titles.map(idOf);
  act(() => useStorageJobStore.getState().openMove(ids));
  return screen.findByRole('dialog');
}
const go = (dialog: HTMLElement) =>
  within(dialog).findByRole('button', { name: /^Mover \d+ juego|^Mover 1/ });

describe('MoveDialog', () => {
  beforeEach(() => {
    resetStorageStore();
    resetStorageJobStore();
    resetLibraryStore();
    resetMyLibraryStore();
  });
  afterEach(() => {
    vi.restoreAllMocks();
    setBackend(null);
  });

  it('destination_list_disables_offline_with_reason', async () => {
    const dialog = await open(['Aurora Tales'], 'two-roots');
    const tiny = within(dialog).getByRole('radio', { name: /TinyExt/ });
    expect(tiny).toBeDisabled();
    expect(tiny).toHaveAccessibleName(/No conectada/);
    expect(
      within(dialog).getByRole('button', { name: /^Mover/ }),
    ).toBeDisabled();
  });

  it('preview_shows_bytes_and_space_left', async () => {
    const dialog = await open(['Aurora Tales'], 'two-locations');
    expect(
      await within(dialog).findByText(/18,2 GB desde Macintosh HD/),
    ).toHaveTextContent(/quedarán .* libres en TinyExt/);
  });

  it('refused_games_are_listed_with_reason', async () => {
    const dialog = await open(
      ['Aurora Tales', 'Night Harbor', 'Paper Lanterns'],
      'two-locations',
    );
    const list = await within(dialog).findByRole('region', {
      name: '2 juegos no se moverán',
    });
    expect(list).toHaveTextContent(/Night Harbor.*licencia/);
    expect(list).toHaveTextContent(/Paper Lanterns.*Ya hay algo en/);
    // button_counts_only_what_moves
    expect(await go(dialog)).toHaveTextContent('Mover 1 juego');
  });

  it('not_enough_space_blocks_with_numbers', async () => {
    backend = createMockBackend({ delayMs: 0, storage: null });
    const dialog = await open(['Aurora Tales'], 'two-locations');
    await go(dialog);
    const real = backend.planMove.bind(backend);
    vi.spyOn(backend, 'planMove').mockImplementation(async (g, to) => ({
      ...(await real(g, to)),
      free: 1_000_000_000,
      needed: 18_200_000_000,
      enough: false,
    }));
    act(() => useStorageJobStore.getState().closeMove());
    act(() => useStorageJobStore.getState().openMove([idOf('Aurora Tales')]));
    const again = await screen.findByRole('dialog');
    expect(await within(again).findByRole('alert')).toHaveTextContent(
      /hacen falta 18,2 GB.*TinyExt quedan 1 GB/,
    );
    expect(await go(again)).toBeDisabled();
  });

  it('moves, says what it did and undoes it', async () => {
    const dialog = await open(['Aurora Tales'], 'two-locations');
    const from = placeOf('Aurora Tales');
    // The huge game was shown in the preview: its numbers go along.
    const apply = vi.spyOn(backend, 'applyMove');
    await userEvent.click(await go(dialog));
    expect(await screen.findByText('1 juego movido a TinyExt')).toBeVisible();
    expect(apply.mock.calls[0]![1]!.items).toHaveLength(1);
    await waitFor(() => expect(placeOf('Aurora Tales')).not.toBe(from));
    await userEvent.click(screen.getByRole('button', { name: 'Deshacer' }));
    expect(await screen.findByText('Movimiento deshecho')).toBeInTheDocument();
    await waitFor(() => expect(placeOf('Aurora Tales')).toBe(from));
  });

  it('pause_offers_resume_and_undo', async () => {
    const dialog = await open(
      ['Aurora Tales', 'Bright Circuit'],
      'pause-on-move',
    );
    await userEvent.click(await go(dialog));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      /se ha desconectado un disco/i,
    );
    expect(screen.getByRole('button', { name: 'Deshacer' })).toBeEnabled();
    await userEvent.click(screen.getByRole('button', { name: 'Reanudar' }));
    expect(await screen.findByText(/movido.? a TinyExt/)).toBeInTheDocument();
  });

  it('hides while it runs and shows a strip instead', async () => {
    const dialog = await open(['Aurora Tales'], 'two-locations');
    vi.spyOn(backend, 'applyMove').mockImplementation(async (id) => ({
      job: null,
      plan_id: id,
      state: 'applying',
      progress: null,
      report: null,
      target_root: '/x',
      layout: 'coverly-library',
      error: null,
    }));
    const cancel = vi.spyOn(backend, 'organizeCancelApply');
    await userEvent.click(await go(dialog));
    await userEvent.click(
      await screen.findByRole('button', { name: 'Seguir en segundo plano' }),
    );
    expect(screen.queryByRole('dialog')).toBeNull();
    await userEvent.click(screen.getByRole('button', { name: 'Ver' }));
    await userEvent.click(screen.getByRole('button', { name: 'Detener' }));
    expect(cancel).toHaveBeenCalled();
    expect(
      screen.getByText(/Se detendrá al terminar este juego/),
    ).toBeInTheDocument();
  });

  it('a refused start keeps the preview and says why', async () => {
    const dialog = await open(['Aurora Tales'], 'two-locations');
    vi.spyOn(backend, 'applyMove').mockRejectedValue({ code: 'job-running' });
    await userEvent.click(await go(dialog));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(
      /trabajo/,
    );
    expect(await go(dialog)).toBeEnabled();
  });

  it('a refused resume from the history says why', async () => {
    await open(['Aurora Tales'], 'two-locations');
    act(() => useStorageJobStore.getState().closeMove());
    vi.spyOn(backend, 'organizeResume').mockRejectedValue(
      new BackendError('location-offline', 'TinyExt'),
    );
    await act(() =>
      useStorageJobStore.getState().resume({
        job: 'x',
        root: '/r',
        created_at: '',
        entries: 1,
        complete: false,
        undone: false,
        kind: 'organize',
        undoable: true,
        moved: { from: 'A', to: 'TinyExt', games: 2 },
      }),
    );
    const dialog = await screen.findByRole('dialog');
    expect(dialog).toHaveAccessibleName('En pausa');
    expect(dialog).toHaveTextContent('TinyExt no está conectada');
    expect(
      within(dialog).getByRole('button', { name: 'Reanudar' }),
    ).toBeEnabled();
  });

  it('one_location_explains_what_to_do', async () => {
    backend = createMockBackend({
      delayMs: 0,
      storage: null,
      library: 'two-locations',
    });
    setBackend(backend);
    await backend.removeLibraryLocation('root-arcade', true);
    await useStorageStore.getState().load();
    render(
      <I18nProvider locale="es">
        <StorageJobHost />
      </I18nProvider>,
    );
    act(() => useStorageJobStore.getState().openMove([idOf('Aurora Tales')]));
    expect(await screen.findByRole('dialog')).toHaveTextContent(
      'Añade otra ubicación para mover juegos',
    );
  });
});
