import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, type MockBackend } from '@/ipc/mock/mockBackend';
import type { MockDevicesScenario } from '@/ipc/mock/mockDevices';
import type { DeviceState } from '@/ipc/types';
import {
  resetDeviceCopyStore,
  useDeviceCopyStore,
} from '@/stores/deviceCopyStore';
import { resetDevicesStore } from '@/stores/devicesStore';
import { resetNavStore, useNavStore } from '@/stores/navStore';

import { KeptFiles } from './KeptFiles';

const user = userEvent.setup();
let b: MockBackend;

beforeEach(() => {
  resetNavStore();
  resetDevicesStore();
  resetDeviceCopyStore();
});
afterEach(() => setBackend(null));

async function show(
  devices: MockDevicesScenario = 'out-kept',
  state?: DeviceState,
) {
  b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    storage: null,
    devices,
  });
  if (state) {
    const list = b.listDevices.bind(b);
    b.listDevices = async () => {
      const view = await list();
      return {
        ...view,
        devices: view.devices.map((d) =>
          d.id === 'dev-1' ? { ...d, state } : d,
        ),
      };
    };
  }
  setBackend(b);
  render(
    <I18nProvider locale="es">
      <KeptFiles />
    </I18nProvider>,
  );
}
const press = async (name: string | RegExp) =>
  user.click(await screen.findByRole('button', { name }));

it('says so when nothing is kept', async () => {
  await show('two');
  expect(await screen.findByText('Ahora no hay ninguna.')).toBeVisible();
});

it('is by device, with what has no other copy', async () => {
  await show();
  const mine = await screen.findByRole('group', { name: 'Mi Anbernic' });
  expect(mine).toHaveTextContent('1 no tiene otra copia que conozcamos.');
  // What went back is on the card too.
  expect(mine).toHaveTextContent(
    'Ya volvieron a Mi Anbernic. La copia sigue aquí. Fuera de la tarjeta, no conocemos otra copia de 1 juego.',
  );
  expect(mine.textContent!.match(/no tiene otra copia/g)).toHaveLength(1);
  const old = screen.getByRole('group', { name: 'RG vieja' });
  expect(old).toHaveTextContent('RG vieja (ya no está en Coverly)');
  expect(old).toHaveTextContent('Falta 1 archivo de esta copia.');
  expect(old).toHaveTextContent('añade otra vez RG vieja');
  expect(within(old).queryByRole('button', { name: /^Volver/ })).toBeNull();
});

it('puts them back from the screen of the device', async () => {
  await show();
  const go = vi.spyOn(useDeviceCopyStore.getState(), 'go');
  await waitFor(() =>
    expect(
      screen.getByRole('button', { name: /^Volver a poner/ }),
    ).toBeEnabled(),
  );
  await press(/^Volver a poner en Mi Anbernic/);
  expect(go).toHaveBeenCalledWith(
    'dev-1',
    'back',
    '20261224T091000Z-9e72-0003',
    { task: 'remove' },
  );
  expect(useNavStore.getState()).toMatchObject({
    screen: 'device',
    deviceId: 'dev-1',
  });
});

it('the only copies stay unless they are ticked', async () => {
  await show();
  const empty = vi.spyOn(b, 'emptyKeptFiles');
  await press('Vaciar todo…');
  const ask = await screen.findByRole('alertdialog');
  expect(ask).toHaveTextContent('Se borra de este ordenador 1 juego, 4 MB');
  expect(ask).toHaveTextContent(
    'Borrar también 3 juegos sin otra copia fuera de la tarjeta',
  );
  expect(ask).toHaveTextContent(
    'Se pierden para siempre: Lunar Harbor, Copper Fields. Volvieron a la tarjeta: Glass Kingdom.',
  );
  expect(within(ask).getByRole('checkbox')).not.toBeChecked();
  await press('Borrar');
  expect(empty.mock.calls[0]![1]).toBe(false);
  expect(await screen.findByText(/^Borrado: 4 MB/)).toBeVisible();
  expect(screen.getByRole('group', { name: 'RG vieja' })).toBeVisible();
});

it('what went back is not said to be lost for good', async () => {
  await show();
  await press(/^Vaciar lo de Mi Anbernic del 20/);
  const ask = await screen.findByRole('alertdialog');
  expect(ask).toHaveTextContent(
    'Fuera de la tarjeta no conocemos otra copia, así que no se borra nada si no lo marcas.',
  );
  expect(ask).toHaveTextContent('Volvieron a la tarjeta: Glass Kingdom.');
  expect(ask).not.toHaveTextContent('para siempre');
  expect(within(ask).getByRole('button', { name: 'Borrar' })).toBeDisabled();
});

it.each([
  ['offline', 'Conecta Mi Anbernic para volver a ponerlos.'],
  ['reading', 'Espera a que termine de leerse Mi Anbernic.'],
  [
    'needs-answer',
    'Abre Mi Anbernic y responde a su pregunta para volver a ponerlos.',
  ],
] as const)('says why they cannot go back now: %s', async (state, why) => {
  await show('out-kept', state);
  const mine = await screen.findByRole('group', { name: 'Mi Anbernic' });
  await waitFor(() => expect(mine).toHaveTextContent(why));
  expect(
    within(mine).getByRole('button', { name: /^Volver a poner/ }),
  ).toBeDisabled();
  if (state !== 'offline') expect(mine).not.toHaveTextContent('Conecta');
});

it('says that they may be of a change too', async () => {
  await show();
  expect(
    await screen.findByText(
      'Copias de juegos que quitaste o cambiaste en un dispositivo',
    ),
  ).toBeVisible();
});

it('when all are the only copy, nothing goes before the tick', async () => {
  await show();
  await press(/^Vaciar lo de RG vieja/);
  const ask = await screen.findByRole('alertdialog');
  expect(ask).toHaveTextContent('no se borra nada si no lo marcas');
  const go = within(ask).getByRole('button', { name: 'Borrar' });
  expect(go).toBeDisabled();
  await user.click(within(ask).getByRole('checkbox'));
  const empty = vi.spyOn(b, 'emptyKeptFiles');
  await user.click(go);
  expect(empty).toHaveBeenCalledWith(['20261201T120000Z-9e72-0001'], true);
  await waitFor(() =>
    expect(screen.queryByRole('group', { name: 'RG vieja' })).toBeNull(),
  );
});
