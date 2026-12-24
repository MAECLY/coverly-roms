import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { useState } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { Button } from '@/components/ui/button';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { createMockBackend } from '@/ipc/mock/mockBackend';
import type { MockDevicesScenario } from '@/ipc/mock/mockDevices';
import { resetDevicesStore, useDevicesStore } from '@/stores/devicesStore';
import {
  resetMyLibraryStore,
  useMyLibraryStore,
} from '@/stores/myLibraryStore';

import {
  DeviceSettingsDialog,
  type DeviceSection,
} from './DeviceSettingsDialog';
import { ForgetDeviceDialog } from './ForgetDeviceDialog';

afterEach(() => {
  act(() => {
    resetDevicesStore();
    resetMyLibraryStore();
  });
  setBackend(null);
});
const onForgotten = vi.fn();

function Host({ what }: { what: DeviceSection | 'forget' }) {
  const [open, setOpen] = useState(false);
  const device = useDevicesStore((s) => s.view?.devices[0]);
  const close = () => setOpen(false);
  return (
    <>
      <Button onClick={() => setOpen(true)}>abrir</Button>
      {open &&
        device &&
        (what === 'forget' ? (
          <ForgetDeviceDialog
            device={device}
            onClose={close}
            onForgotten={onForgotten}
          />
        ) : (
          <DeviceSettingsDialog
            device={device}
            section={what}
            onClose={close}
          />
        ))}
    </>
  );
}

async function open(
  what: DeviceSection | 'forget',
  devices: MockDevicesScenario = 'two',
) {
  const b = createMockBackend({ delayMs: 0, storage: null, devices });
  setBackend(b);
  await useMyLibraryStore.getState().load();
  await useDevicesStore.getState().load();
  render(
    <I18nProvider locale="es">
      <Host what={what} />
    </I18nProvider>,
  );
  await userEvent.click(screen.getByRole('button', { name: 'abrir' }));
  const dialog = await screen.findByRole(
    what === 'forget' ? 'alertdialog' : 'dialog',
  );
  return { b, dialog, d: within(dialog), update: vi.spyOn(b, 'updateDevice') };
}
const save = () =>
  userEvent.click(screen.getByRole('button', { name: 'Guardar' }));
const gone = () =>
  waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());

describe('correcting a device', () => {
  it.each([
    ['name', 'Nombre e icono'],
    ['uses', 'Qué usa'],
    ['folders', 'Carpetas'],
    ['systems', 'Sistemas'],
  ] as const)('«%s» opens «%s»', async (section, title) => {
    const { dialog } = await open(section);
    expect(dialog).toHaveAccessibleName(title);
    expect(screen.getByRole('button', { name: 'Guardar' })).toBeDisabled();
  });

  it('the name and the icon change, and nothing is read again', async () => {
    const { d, update } = await open('name');
    const name = d.getByRole('textbox', { name: 'Nombre' });
    await userEvent.clear(name);
    await userEvent.type(name, 'La verde');
    await userEvent.click(d.getByRole('button', { name: /^Icono/ }));
    await userEvent.click(
      await screen.findByRole('menuitemradio', { name: /Game Boy Advance/ }),
    );
    expect(d.queryByText(/leerá/)).toBeNull();
    await save();
    await gone();
    expect(update).toHaveBeenCalledWith('dev-1', {
      nickname: 'La verde',
      icon: 'gba',
    });
  });

  it('what it uses can change, and says it will be read again', async () => {
    const { d, update } = await open('uses');
    expect(
      d.getByText('Al guardar, Coverly leerá otra vez el dispositivo.'),
    ).toBeInTheDocument();
    await userEvent.selectOptions(d.getByRole('combobox'), 'muos');
    await save();
    await gone();
    expect(update).toHaveBeenCalledWith('dev-1', { profile_id: 'muos' });
  });

  it('nobody looked for the Android folder here: «No lo sé» changes nothing', async () => {
    const { d } = await open('uses');
    await userEvent.selectOptions(d.getByRole('combobox'), 'Anbernic');
    await userEvent.click(d.getByRole('radio', { name: 'No lo sé' }));
    expect(d.getByText(/^Mira en la consola:/)).toBeInTheDocument();
    expect(d.queryByText(/no tiene carpeta Android/)).toBeNull();
    expect(screen.getByRole('button', { name: 'Guardar' })).toBeDisabled();
  });

  it('a wrong folder shows its error beside the field', async () => {
    const { d } = await open('folders');
    const roms = d.getByRole('textbox', { name: 'Carpeta de los juegos' });
    await userEvent.clear(roms);
    await userEvent.type(roms, '../otra');
    await save();
    expect(await d.findByRole('alert')).toHaveTextContent(
      'Esa carpeta no sirve: ../otra. Tiene que estar dentro de la tarjeta.',
    );
    expect(roms).toBeInvalid();
    expect(roms).toHaveAccessibleDescription(/no sirve/);
  });

  it('a system can be turned off, pointed at another folder, and put back', async () => {
    const { d, update } = await open('systems');
    await userEvent.click(
      await d.findByRole('checkbox', { name: 'Comparar Game Boy' }),
    );
    await userEvent.type(
      d.getByRole('combobox', { name: 'Carpeta de Game Boy Advance' }),
      'Advance',
    );
    await save();
    await gone();
    expect(update).toHaveBeenLastCalledWith(
      'dev-1',
      expect.objectContaining({
        systems: expect.arrayContaining([
          expect.objectContaining({ system_id: 'gb', accepted: false }),
          expect.objectContaining({ system_id: 'gba', folder: 'Advance' }),
        ]) as unknown,
      }),
    );
    await userEvent.click(screen.getByRole('button', { name: 'abrir' }));
    await userEvent.click(
      await screen.findByRole('button', {
        name: 'Dejar Game Boy como en Anbernic con Android',
      }),
    );
    await save();
    await gone();
    expect(update).toHaveBeenLastCalledWith('dev-1', {
      systems: [
        { system_id: 'gb', accepted: null, emulator: null, folder: null },
      ],
    });
  });

  it('a folder of no known system can be told here', async () => {
    const { d, update } = await open('systems');
    await userEvent.selectOptions(
      d.getByRole('combobox', { name: 'Sistema de Homebrew' }),
      'psx',
    );
    await save();
    await gone();
    expect(update).toHaveBeenCalledWith('dev-1', {
      systems: [
        {
          system_id: 'psx',
          accepted: null,
          emulator: null,
          folder: 'Homebrew',
        },
      ],
    });
  });

  it('one that is not connected can be corrected, and is read later', async () => {
    const { d, update } = await open('uses', 'offline');
    expect(
      d.getByText('Coverly lo leerá otra vez cuando lo conectes.'),
    ).toBeInTheDocument();
    await userEvent.selectOptions(d.getByRole('combobox'), 'esde');
    await save();
    await gone();
    expect(update).toHaveBeenCalled();
  });

  it('Escape closes it and the focus goes back', async () => {
    await open('name');
    await userEvent.keyboard('{Escape}');
    await gone();
    expect(screen.getByRole('button', { name: 'abrir' })).toHaveFocus();
  });
});

describe('forgetting a device', () => {
  it.each(['two', 'offline'] as const)('%s', async (scenario) => {
    const { d } = await open('forget', scenario);
    expect(
      d.getByText('Se olvida el dispositivo. No se borra ningún juego.'),
    ).toBeInTheDocument();
    await userEvent.click(
      d.getByRole('button', { name: 'Olvidar dispositivo' }),
    );
    await waitFor(() => expect(onForgotten).toHaveBeenCalled());
    expect(
      useDevicesStore.getState().view!.devices.map((x) => x.id),
    ).not.toContain('dev-1');
    onForgotten.mockReset();
  });

  const tick = 'Borrar también la ficha de la tarjeta';
  const confirm = () =>
    userEvent.click(
      screen.getByRole('button', { name: 'Olvidar dispositivo' }),
    );

  it.each([false, true])(
    "the card's own file goes only if it is asked for (%s)",
    async (also) => {
      const { b, d } = await open('forget');
      const forget = vi.spyOn(b, 'forgetDevice');
      expect(d.getByRole('checkbox', { name: tick })).not.toBeChecked();
      expect(
        d.getByText(
          'Si vas a dar o vender la tarjeta, bórrala: guarda la lista de sus juegos.',
        ),
      ).toBeInTheDocument();
      if (also) await userEvent.click(d.getByRole('checkbox', { name: tick }));
      await confirm();
      await waitFor(() => expect(forget).toHaveBeenCalledWith('dev-1', also));
    },
  );

  it('with no file there is no tick', async () => {
    const { d } = await open('forget', 'file-ask');
    expect(d.queryByRole('checkbox')).toBeNull();
    expect(d.queryByText(/\.coverly/)).toBeNull();
  });

  it('one that is not connected keeps its file, and it says where', async () => {
    const { d } = await open('forget', 'file-offline');
    expect(d.queryByRole('checkbox')).toBeNull();
    expect(
      d.getByText(
        'La ficha se queda en la tarjeta. Puedes borrar a mano su carpeta .coverly.',
      ),
    ).toBeInTheDocument();
  });
});
