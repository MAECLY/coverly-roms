import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, type MockBackend } from '@/ipc/mock/mockBackend';
import type { MockDevicesScenario } from '@/ipc/mock/mockDevices';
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

async function show(devices: MockDevicesScenario = 'out-kept') {
  b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    storage: null,
    devices,
  });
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
  expect(mine).toHaveTextContent('Ya volvieron a Mi Anbernic.');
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
  expect(ask).toHaveTextContent('Se borran de este ordenador 2 juegos, 424');
  expect(ask).toHaveTextContent(
    'Se pierden para siempre: Lunar Harbor, Copper Fields.',
  );
  expect(within(ask).getByRole('checkbox')).not.toBeChecked();
  await press('Borrar');
  expect(empty.mock.calls[0]![1]).toBe(false);
  expect(await screen.findByText(/^Borrado: 424/)).toBeVisible();
  expect(screen.queryByText('Glass Kingdom')).toBeNull();
  expect(screen.getByRole('group', { name: 'RG vieja' })).toBeVisible();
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
