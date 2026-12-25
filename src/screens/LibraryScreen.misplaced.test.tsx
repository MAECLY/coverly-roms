import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, expect, it } from 'vitest';

import App from '@/App';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, MOCK_LIBRARIES } from '@/ipc/mock/mockBackend';
import { COVERS_NOTE_KEY } from '@/lib/coversNote';
import { useJobStore } from '@/stores/jobStore';
import { resetLibraryStore, useLibraryStore } from '@/stores/libraryStore';
import { resetNavStore } from '@/stores/navStore';
import { stubLayout } from '@/test/layout';

let restore: () => void;
beforeEach(async () => {
  localStorage.removeItem(COVERS_NOTE_KEY);
  restore = stubLayout(1280, 800);
  setBackend(
    createMockBackend({
      delayMs: 0,
      now: FIXTURE_NOW,
      library: 'misplaced-covers',
    }),
  );
  resetLibraryStore();
  useJobStore.getState().reset();
  await useLibraryStore.getState().open(MOCK_LIBRARIES[1].path);
  render(
    <I18nProvider locale="es">
      <App />
    </I18nProvider>,
  );
});
afterEach(() => {
  restore();
  setBackend(null);
  resetNavStore();
});

const NOTE = /^ES-DE no ve/;
/** The move goes picture by picture: a busy machine needs longer than 1 s. */
const MOVE_WAIT = { timeout: 15_000 };
const MENU = 'Imágenes que ES-DE no ve…';

it('the closed note leaves the action, and moving takes both away', async () => {
  expect(await screen.findByText(NOTE)).toBeVisible();
  expect(screen.queryByRole('button', { name: MENU })).toBeNull();
  await userEvent.click(screen.getByRole('button', { name: 'Descartar' }));
  expect(screen.queryByText(NOTE)).toBeNull();
  await userEvent.click(screen.getByRole('button', { name: MENU }));
  const box = screen.getByRole('dialog');
  await userEvent.click(within(box).getByRole('button', { name: /^Mover / }));
  expect(
    await within(box).findByText(/imágenes movidas$/, {}, MOVE_WAIT),
  ).toBeVisible();
  await userEvent.click(
    within(box).getAllByRole('button', { name: 'Cerrar' })[0]!,
  );
  expect(screen.queryByRole('button', { name: MENU })).toBeNull();
});

it('undoing it as the last job brings the note back', async () => {
  const note = await screen.findByText(NOTE);
  await userEvent.click(screen.getByRole('button', { name: 'Ver y mover…' }));
  await userEvent.click(screen.getByRole('button', { name: /^Mover / }));
  await screen.findByText(/imágenes movidas$/, {}, MOVE_WAIT);
  expect(note).not.toBeInTheDocument();
  await userEvent.click(screen.getByRole('button', { name: 'Deshacer' }));
  await screen.findByText(
    'Las imágenes han vuelto a su carpeta anterior.',
    {},
    MOVE_WAIT,
  );
  await userEvent.keyboard('{Escape}');
  expect(await screen.findByText(NOTE)).toBeVisible();
});
