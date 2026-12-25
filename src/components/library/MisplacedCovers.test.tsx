import { cleanup, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend, type Backend } from '@/ipc/backend';
import { BackendError } from '@/ipc/errors';
import type { LocationView, MovedCovers } from '@/ipc/types';
import { COVERS_NOTE_KEY } from '@/lib/coversNote';
import { misplacedLocations, type MisplacedLocation } from '@/lib/misplaced';
import { useLibraryStore } from '@/stores/libraryStore';
import { twoLocationView } from '@/test/twoLocations';

import { MisplacedCoversDialog, MisplacedCoversNote } from './MisplacedCovers';

const misplaced = {
  profile: 'ES-DE',
  games: 640,
  pictures: 812,
  left: 3,
  bytes: 9,
  from: 'downloaded_media/a2600/covers',
  to: 'downloaded_media/atari2600/covers',
  more_folders: 4,
  fitted: false,
};
const base = twoLocationView();
const location = {
  ...base.locations[0]!,
  id: null,
  path: '/cards/one',
  misplaced,
} as MisplacedLocation;
const clean: LocationView[] = [base.locations[0]!, base.locations[1]!];
const view = { ...base, locations: [location, base.locations[1]!] };

const moved = (patch: Partial<MovedCovers> = {}): MovedCovers => ({
  job: 'j1',
  moved: 812,
  left: 3,
  cancelled: false,
  stopped: null,
  places: { entries: [], locations: clean },
  ...patch,
});

function fake(patch: Partial<Backend>) {
  setBackend({
    onCoversProgress: () => Promise.resolve(() => undefined),
    ...patch,
  } as unknown as Backend);
}

const dialog = (onClose = vi.fn(), offer = misplaced) => {
  render(
    <I18nProvider locale="es">
      <MisplacedCoversDialog
        view={view}
        location={{ ...location, misplaced: offer }}
        onClose={onClose}
      />
    </I18nProvider>,
  );
  return onClose;
};

beforeEach(() => {
  localStorage.removeItem(COVERS_NOTE_KEY);
  useLibraryStore.setState({ view });
});
afterEach(() => {
  setBackend(null);
  useLibraryStore.setState({ view: null });
});

describe('MisplacedCoversNote', () => {
  it('says who does not see how many, and why', async () => {
    const onOpen = vi.fn();
    render(
      <I18nProvider locale="es">
        <MisplacedCoversNote
          location={location}
          onOpen={onOpen}
          onClose={vi.fn()}
        />
      </I18nProvider>,
    );
    expect(screen.getByRole('status')).toHaveTextContent(
      'ES-DE no ve 812 imágenes de esta carpeta: están guardadas con otro nombre de carpeta.',
    );
    await userEvent.click(screen.getByRole('button', { name: 'Ver y mover…' }));
    expect(onOpen).toHaveBeenCalled();
  });

  it('closed, it is remembered for that folder and the action stays', async () => {
    expect(misplacedLocations([location]).note).toBe(location);
    const onClose = vi.fn();
    render(
      <I18nProvider locale="es">
        <MisplacedCoversNote
          location={location}
          onOpen={vi.fn()}
          onClose={onClose}
        />
      </I18nProvider>,
    );
    await userEvent.click(screen.getByRole('button', { name: 'Descartar' }));
    expect(onClose).toHaveBeenCalled();
    expect(misplacedLocations([location])).toEqual({
      note: null,
      action: location,
    });
    const other = { ...location, path: '/cards/two' };
    expect(misplacedLocations([location, other]).note).toBe(other);
  });

  it('says nothing with the drive away or nothing to move', () => {
    const nothing = { note: null, action: null };
    expect(misplacedLocations(clean)).toEqual(nothing);
    expect(misplacedLocations([{ ...location, state: 'offline' }])).toEqual(
      nothing,
    );
  });
});

describe('MisplacedCoversDialog', () => {
  it('says that muOS gets the larger ones reduced, and only there', () => {
    const says = /más grandes se ajustan al tamaño de muOS/;
    dialog();
    expect(screen.getByRole('dialog')).not.toHaveTextContent(/se ajustan/);
    cleanup();
    dialog(vi.fn(), { ...misplaced, profile: 'muOS', fitted: true });
    expect(screen.getByRole('dialog')).toHaveTextContent(says);
  });

  it('shows what would move before moving, and moves with the keyboard', async () => {
    const move = vi.fn().mockResolvedValue(moved());
    fake({ moveMisplacedCovers: move });
    dialog();
    const box = screen.getByRole('dialog', {
      name: 'Mover imágenes a la carpeta de ES-DE',
    });
    expect(box).toHaveTextContent('downloaded_media/a2600/covers');
    expect(box).toHaveTextContent('downloaded_media/atari2600/covers');
    expect(box).toHaveTextContent(
      '812 imágenes de 640 juegos. No se cambia ningún juego ni se reemplaza nada, y se puede deshacer.',
    );
    expect(box).toHaveTextContent(
      '3 se quedan donde están: ya hay otra imagen con ese nombre.',
    );
    expect(box).toHaveTextContent('Y otras 4 carpetas del mismo modo.');
    expect(box).toHaveTextContent('Sin probar en una consola');
    expect(move).not.toHaveBeenCalled();
    screen.getByRole('button', { name: 'Mover 812 imágenes' }).focus();
    await userEvent.keyboard('{Enter}');
    expect(await screen.findByText('812 imágenes movidas')).toBeVisible();
    expect(move).toHaveBeenCalledWith(view.generation, 0);
    // The library shows it moved, and the window kept the focus.
    expect(
      useLibraryStore.getState().view?.locations[0]?.misplaced,
    ).toBeUndefined();
    expect(box).toHaveFocus();
  });

  it('undoes that very job and brings the offer back', async () => {
    const undo = vi.fn().mockResolvedValue({ report: [], later_jobs: [] });
    fake({
      moveMisplacedCovers: () => Promise.resolve(moved()),
      organizeUndo: undo,
      refreshArtPlaces: () =>
        Promise.resolve({ entries: [], locations: view.locations }),
    });
    dialog();
    await userEvent.click(screen.getByRole('button', { name: /^Mover 812/ }));
    await userEvent.click(
      await screen.findByRole('button', { name: 'Deshacer' }),
    );
    expect(
      await screen.findByText('Las imágenes han vuelto a su carpeta anterior.'),
    ).toBeVisible();
    expect(undo).toHaveBeenCalledWith('j1', false);
    await waitFor(() =>
      expect(
        useLibraryStore.getState().view?.locations[0]?.misplaced,
      ).toBeDefined(),
    );
  });

  it('stops on request and cannot be closed while it moves', async () => {
    let end: (r: MovedCovers) => void = () => undefined;
    const cancel = vi.fn().mockResolvedValue(undefined);
    fake({
      moveMisplacedCovers: () => new Promise((r) => (end = r)),
      cancelMisplacedCovers: cancel,
    });
    const onClose = dialog();
    await userEvent.click(screen.getByRole('button', { name: /^Mover 812/ }));
    await screen.findByRole('progressbar');
    await userEvent.keyboard('{Escape}');
    expect(onClose).not.toHaveBeenCalled();
    await userEvent.click(screen.getByRole('button', { name: 'Detener' }));
    expect(cancel).toHaveBeenCalled();
    end(moved({ moved: 1, left: 0, cancelled: true }));
    expect(await screen.findByText('1 imagen movida')).toBeVisible();
    await userEvent.keyboard('{Escape}');
    expect(onClose).toHaveBeenCalled();
  });

  it('says why it could not, and offers it again', async () => {
    fake({
      moveMisplacedCovers: () =>
        Promise.reject(new BackendError('job-running')),
    });
    dialog();
    await userEvent.click(screen.getByRole('button', { name: /^Mover 812/ }));
    expect(await screen.findByRole('alert')).toBeVisible();
    expect(
      screen.getByRole('button', { name: 'Mover 812 imágenes' }),
    ).toBeEnabled();
  });
});
