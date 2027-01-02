import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import App from '@/App';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import {
  createMockBackend,
  MOCK_LIBRARIES,
  type MockBackend,
} from '@/ipc/mock/mockBackend';
import {
  MOCK_BRING_JOB,
  type MockBringScenario,
} from '@/ipc/mock/mockDeviceBring';
import type { MockCopyScenario } from '@/ipc/mock/mockDeviceCopy';
import { resetDeviceCopyStore } from '@/stores/deviceCopyStore';
import { resetDevicesStore } from '@/stores/devicesStore';
import { useJobStore } from '@/stores/jobStore';
import { resetLibraryStore, useLibraryStore } from '@/stores/libraryStore';
import { resetNavStore } from '@/stores/navStore';
import { stubLayout } from '@/test/layout';

import { copiedText } from './copyText';

let unstub: () => void;
let b: MockBackend;
const user = userEvent.setup();
function reset() {
  resetNavStore();
  resetDevicesStore();
  resetDeviceCopyStore();
  resetLibraryStore();
  useJobStore.getState().reset();
}
beforeEach(() => {
  unstub = stubLayout(1200, 800);
  reset();
});
afterEach(() => {
  act(reset);
  unstub();
  vi.restoreAllMocks();
  setBackend(null);
});

/** The line of the copy, in the history of the open library. */
async function line(
  scenario: MockCopyScenario | MockBringScenario,
  before?: (b: MockBackend) => Promise<unknown>,
) {
  b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    devices: scenario,
    library: 'two-roots',
  });
  setBackend(b);
  await before?.(b);
  await useLibraryStore.getState().open(MOCK_LIBRARIES[1].path);
  render(
    <I18nProvider locale="es">
      <App />
    </I18nProvider>,
  );
  await user.click(await screen.findByRole('button', { name: /^Trabajos/ }));
  const text = await screen.findByText(
    /juegos a Mi Anbernic$|^Deshacer la copia|traídos? de Mi Anbernic/,
  );
  return within(text.closest('li')!);
}

it('a job of a device is undone from its card', async () => {
  const row = await line('copy-paused');
  expect(row.getByText('7 de 12 juegos a Mi Anbernic')).toBeVisible();
  expect(row.getAllByRole('button').map((x) => x.textContent)).toEqual([
    'Continuar',
    'Deshacer',
    'Darlo por terminado',
  ]);
  const undo = vi.spyOn(b, 'undoDeviceSync');
  const press = row.getByRole('button', { name: /^Deshacer/ });
  await waitFor(() => expect(press).toBeEnabled());
  await user.click(press);
  await user.click(
    await screen.findByRole('button', { name: 'Sí, quitarlos' }),
  );
  expect(undo).toHaveBeenCalledTimes(2);
  expect(
    await screen.findByText(
      /^Deshecho\. 7 juegos ya no están en Mi Anbernic\./,
    ),
  ).toBeVisible();
});

it('an undo that stopped is not one to continue', async () => {
  const row = await line('copy-paused', async (b) => {
    const history = await b.jobHistory();
    b.jobHistory = () =>
      Promise.resolve(
        history.map((h) =>
          h.device
            ? {
                ...h,
                device: {
                  ...h.device,
                  games: 3,
                  of: 7,
                  undoing: true,
                  not_kept: true,
                },
              }
            : h,
        ),
      );
  });
  expect(
    row.getByText(
      'Deshacer la copia a Mi Anbernic se quedó a medias: 3 de 7 juegos',
    ),
  ).toBeVisible();
  expect(row.getAllByRole('button').map((x) => x.textContent)).toEqual([
    'Terminar de deshacer',
    'Darlo por terminado',
  ]);
  // What the card did not keep is told here too.
  expect(row.getByText(/^Esta tarjeta no guarda bien/)).toBeVisible();
});

it('one of a forgotten device says how it can be undone', async () => {
  const row = await line('copy-paused', (b) => b.forgetDevice('dev-1', false));
  expect(row.getByRole('button', { name: /^Deshacer/ })).toBeDisabled();
  expect(await row.findByText(/vuelve a añadirla/)).toBeVisible();
  // It can always be closed.
  await user.click(row.getByRole('button', { name: /^Darlo por terminado/ }));
  await waitFor(() =>
    expect(
      row.queryByRole('button', { name: /^Darlo por terminado/ }),
    ).toBeNull(),
  );
});

it('a card that is away waits for it', async () => {
  const row = await line('copy-paused-offline');
  expect(row.getByRole('button', { name: /^Continuar/ })).toBeDisabled();
  expect(await row.findByText(/^Conecta Mi Anbernic/)).toBeVisible();
});

describe('games that came from a device', () => {
  const away = (b: MockBackend) =>
    vi.spyOn(b, 'listDevices').mockImplementation(async () => {
      const view = await createMockBackend({
        delayMs: 0,
        now: FIXTURE_NOW,
        devices: 'bring-paused',
      }).listDevices();
      return {
        ...view,
        devices: view.devices.map((d) => ({
          ...d,
          state: 'offline' as const,
          path: null,
        })),
      };
    });

  it('go on only with it, and go back without it', async () => {
    const row = await line('bring-paused', async (b) => away(b));
    expect(row.getByText('Conecta Mi Anbernic para continuar.')).toBeVisible();
    expect(row.getByRole('button', { name: /^Continuar/ })).toBeDisabled();
    expect(row.getByRole('button', { name: /^Deshacer/ })).toBeEnabled();
  });

  it('of one that was forgotten, the history undoes them', async () => {
    const row = await line('bring-paused', (b) =>
      b.forgetDevice('dev-1', false),
    );
    expect(row.queryByRole('button', { name: /^Continuar/ })).toBeNull();
    const undo = vi.spyOn(b, 'organizeUndo');
    await user.click(row.getByRole('button', { name: /^Deshacer/ }));
    const ask = await screen.findByRole('alertdialog');
    expect(ask).toHaveTextContent('Si alguno es la única copia, se queda.');
    await user.click(within(ask).getByRole('button', { name: /^Deshacer/ }));
    expect(undo).toHaveBeenCalledWith(MOCK_BRING_JOB, expect.any(Boolean));
    expect(
      await screen.findByText(/^Deshecho\. 4 juegos ya no están en tu bib/),
    ).toBeVisible();
  });
});

it('an import that was all undone has no number to tell', () => {
  const t = (key: string) => key;
  const h = { task: 'bring', nickname: 'X', games: 0, of: 0, undoing: false };
  expect(copiedText(t as never, h as never, 'es')).toBe('jobs.broughtNone');
});
