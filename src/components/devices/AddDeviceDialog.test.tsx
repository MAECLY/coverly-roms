import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { useState } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { Button } from '@/components/ui/button';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { createMockBackend, type MockBackend } from '@/ipc/mock/mockBackend';
import {
  MOCK_NEW_CARD,
  type MockDevicesScenario,
} from '@/ipc/mock/mockDevices';
import type { DeviceProbe } from '@/ipc/types';
import { resetDevicesStore, useDevicesStore } from '@/stores/devicesStore';
import {
  resetMyLibraryStore,
  useMyLibraryStore,
} from '@/stores/myLibraryStore';

import { AddDeviceDialog } from './AddDeviceDialog';

let b: MockBackend;
const onOpen = vi.fn();

afterEach(() => {
  act(() => {
    resetDevicesStore();
    resetMyLibraryStore();
  });
  onOpen.mockReset();
  setBackend(null);
});

function Host({ path }: { path: string | null }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button onClick={() => setOpen(true)}>abrir</Button>
      {open && (
        <AddDeviceDialog
          path={path}
          onClose={() => setOpen(false)}
          onOpen={onOpen}
        />
      )}
    </>
  );
}

async function open(
  devices: MockDevicesScenario,
  { path = MOCK_NEW_CARD as string | null, probe = (p: DeviceProbe) => p } = {},
) {
  b = createMockBackend({ delayMs: 0, storage: null, devices });
  const ask = b.probeDevice.bind(b);
  b.probeDevice = async (...a) => probe(await ask(...a));
  setBackend(b);
  await useMyLibraryStore.getState().load();
  await useDevicesStore.getState().load();
  render(
    <I18nProvider locale="es">
      <Host path={path} />
    </I18nProvider>,
  );
  await userEvent.click(screen.getByRole('button', { name: 'abrir' }));
  const dialog = await screen.findByRole('dialog', {
    name: 'Añadir dispositivo',
  });
  await waitFor(() =>
    expect(
      within(dialog).queryByText('Mirando la carpeta…'),
    ).not.toBeInTheDocument(),
  );
  return { dialog, d: within(dialog) };
}
const submit = () => screen.getByRole('button', { name: 'Añadir y comparar' });
const keep = () =>
  screen.getByRole('checkbox', { name: 'Guardar una ficha en la tarjeta' });
const uses = () =>
  screen.getByRole<HTMLSelectElement>('combobox', { name: 'Usa' });
const added = () => b.devicesAdded.at(-1);

describe('«Añadir dispositivo»', () => {
  it('shows everything that was recognised, and why', async () => {
    const { d } = await open('none');
    expect(d.getByText(MOCK_NEW_CARD)).toBeInTheDocument();
    expect(d.getByRole('textbox', { name: 'Nombre' })).toHaveValue(
      'Mi Anbernic',
    );
    expect(d.getByText('Solo se usa en Coverly.')).toBeInTheDocument();
    expect(
      d.getByRole('button', { name: 'Icono: Consola portátil' }),
    ).toBeInTheDocument();
    expect(uses().selectedOptions[0]).toHaveTextContent('muOS');
    expect(
      d.getByText('Lo hemos reconocido por su carpeta MUOS.'),
    ).toBeInTheDocument();
    expect(d.getByText('ROMS')).toBeInTheDocument();
    expect(d.getByText('MUOS/save')).toBeInTheDocument();
    expect(d.getByText('Coverly no las toca todavía.')).toBeInTheDocument();
    expect(
      d.getByText('Encontrado: 903 juegos de 14 sistemas.'),
    ).toBeInTheDocument();
    expect(
      d.getByText('Nadie ha probado todavía Coverly en una consola con muOS.'),
    ).toBeInTheDocument();
  });

  it('adds it as it is on the screen, and opens it', async () => {
    const { d } = await open('none');
    const name = d.getByRole('textbox', { name: 'Nombre' });
    await userEvent.clear(name);
    expect(submit()).toBeDisabled();
    await userEvent.type(name, 'La verde');
    await userEvent.click(submit());
    await waitFor(() => expect(onOpen).toHaveBeenCalledWith('dev-new-1'));
    expect(added()).toMatchObject({
      path: MOCK_NEW_CARD,
      nickname: 'La verde',
      icon: 'handheld',
      profile_id: 'muos',
      is_copy: false,
      other_folder: false,
      other_card: false,
      card_file: true,
    });
  });

  it('the tick of its own file is on, says what it is, and is sent', async () => {
    const { d } = await open('none');
    expect(keep()).toBeChecked();
    expect(keep()).toHaveAccessibleDescription(
      /^Una carpeta pequeña, de 4 MB como mucho.*Puedes borrarla cuando quieras\.$/,
    );
    await userEvent.click(d.getByRole('button', { name: 'Añadir y comparar' }));
    await waitFor(() => expect(added()).toMatchObject({ card_file: true }));
  });

  it('turned off it says that nothing is written', async () => {
    await open('none');
    await userEvent.click(keep());
    expect(keep()).not.toBeChecked();
    expect(keep()).toHaveAccessibleDescription(
      /^Coverly no escribirá nada en la tarjeta\./,
    );
    await userEvent.click(submit());
    await waitFor(() => expect(added()).toMatchObject({ card_file: false }));
  });

  it('one that has a file of another computer uses the same', async () => {
    await open('file-there');
    expect(keep()).toBeChecked();
    expect(keep()).toHaveAccessibleDescription(
      'Ya tiene una ficha de otro ordenador con Coverly. Usaremos la misma.',
    );
  });

  it('a copy does not keep the file it came with', async () => {
    const { d } = await open('same-id', {
      probe: (p) => ({ ...p, card_file: 'ok' }),
    });
    expect(keep()).toHaveAccessibleDescription(/Usaremos la misma/);
    await userEvent.click(d.getByRole('button', { name: 'Es una copia' }));
    expect(keep()).toHaveAccessibleDescription(/^Una carpeta pequeña/);
  });

  it.each([
    ['file-locked', 'La tarjeta está protegida contra escritura.'],
    ['file-newer', 'Esta tarjeta la preparó una versión más nueva de Coverly.'],
    [
      'file-foreign',
      'La tarjeta ya tiene algo llamado .coverly que no es de Coverly. No lo tocaremos.',
    ],
  ] as const)('%s: off, disabled, and why', async (scenario, why) => {
    await open(scenario);
    expect(keep()).toBeDisabled();
    expect(keep()).not.toBeChecked();
    expect(keep()).toHaveAccessibleDescription(why);
    await userEvent.click(submit());
    await waitFor(() => expect(added()).toMatchObject({ card_file: false }));
  });

  it('the button waits until a frontend is chosen', async () => {
    const { d } = await open('unknown-frontend');
    expect(
      d.getByText(
        'No sabemos qué usa. Elígelo para mirar cada cosa en su sitio.',
      ),
    ).toBeInTheDocument();
    expect(submit()).toBeDisabled();
    await userEvent.selectOptions(uses(), 'onion');
    await waitFor(() => expect(submit()).toBeEnabled());
  });

  it('two possible frontends are both named with why', async () => {
    const { d } = await open('two-frontends');
    expect(
      d.getByText('Puede ser ES-DE o RetroArch. Elige cuál.'),
    ).toBeInTheDocument();
    expect(d.getByText('Tiene la carpeta de ES-DE.')).toBeInTheDocument();
    expect(d.getByText('Tiene la carpeta de RetroArch.')).toBeInTheDocument();
    expect(submit()).toBeDisabled();
  });

  it('a library folder has no button', async () => {
    const { d } = await open('none', {
      probe: (p) => ({ ...p, refused: 'library' }),
    });
    expect(
      d.getByText('Esta carpeta es de tu biblioteca.'),
    ).toBeInTheDocument();
    expect(d.queryByRole('button', { name: 'Añadir y comparar' })).toBeNull();
  });

  it('a boot partition has no button', async () => {
    const { d } = await open('boot', { path: '/Volumes/BATOCERA' });
    expect(
      d.getByText('Es la partición de arranque. Los juegos están en otra.'),
    ).toBeInTheDocument();
    expect(d.queryByRole('button', { name: 'Añadir y comparar' })).toBeNull();
  });

  it('a folder that cannot be one says why', async () => {
    const { d } = await open('none', {
      probe: (p) => ({ ...p, refused: 'home' }),
    });
    expect(
      d.getByText(
        'Esta carpeta no puede ser un dispositivo. Es tu carpeta personal, o la contiene.',
      ),
    ).toBeInTheDocument();
  });

  it('one that is already added opens', async () => {
    const { d } = await open('two', { path: '/Volumes/ANBERNIC-2' });
    expect(
      d.getByText('Ya está añadida como Mi Anbernic.'),
    ).toBeInTheDocument();
    await userEvent.click(d.getByRole('button', { name: 'Abrirla' }));
    expect(onOpen).toHaveBeenCalledWith('dev-1');
  });

  it('another route to the library needs its own yes', async () => {
    const { d } = await open('looks-library');
    expect(
      d.getByText('Esto parece tu biblioteca vista por otro camino.'),
    ).toBeInTheDocument();
    expect(submit()).toBeDisabled();
    await userEvent.click(d.getByRole('button', { name: 'Es otra carpeta' }));
    await userEvent.click(submit());
    await waitFor(() => expect(added()).toMatchObject({ other_folder: true }));
  });

  it('a copied card needs an answer', async () => {
    const { d } = await open('same-id');
    expect(
      d.getByText('¿Es una copia de la tarjeta de Mi Anbernic?'),
    ).toBeInTheDocument();
    expect(submit()).toBeDisabled();
    await userEvent.click(d.getByRole('button', { name: 'Es una copia' }));
    await userEvent.click(submit());
    await waitFor(() => expect(added()).toMatchObject({ is_copy: true }));
  });

  it('a card with the games of a known one asks which it is', async () => {
    const { d } = await open('other-card');
    expect(
      d.getByText(
        'Tiene los juegos de Mi Anbernic, pero es otra tarjeta, o la misma formateada.',
      ),
    ).toBeInTheDocument();
    expect(submit()).toBeDisabled();
    await userEvent.click(d.getByRole('button', { name: 'Es otra' }));
    await userEvent.click(submit());
    await waitFor(() => expect(added()).toMatchObject({ other_card: true }));
  });

  it('it can also be the known one', async () => {
    const { d } = await open('other-card');
    await userEvent.click(
      d.getByRole('button', { name: 'Es la de Mi Anbernic' }),
    );
    await waitFor(() => expect(onOpen).toHaveBeenCalledWith('dev-1'));
    expect(b.devicesAdded).toHaveLength(0);
  });

  it('another folder is looked at again, and the typed name stays', async () => {
    const { d } = await open('none');
    await userEvent.type(d.getByRole('textbox', { name: 'Nombre' }), ' verde');
    vi.spyOn(b, 'pickFolder').mockResolvedValue('/Volumes/OTRA');
    await userEvent.click(
      d.getByRole('button', { name: 'Cambiar la carpeta del dispositivo' }),
    );
    expect(await d.findByText('/Volumes/OTRA')).toBeInTheDocument();
    await waitFor(() => expect(submit()).toBeEnabled());
    expect(d.getByRole('textbox', { name: 'Nombre' })).toHaveValue(
      'Mi Anbernic verde',
    );
  });

  it('an old answer is ignored', async () => {
    const { d } = await open('none');
    const real = b.probeDevice;
    let late: (() => void) | undefined;
    b.probeDevice = async (path, choice) => {
      const p = await real(path, choice);
      if (path === '/Volumes/LENTA') {
        await new Promise<void>((r) => (late = r));
        return { ...p, games: 1 };
      }
      return { ...p, games: 7 };
    };
    const picker = vi.spyOn(b, 'pickFolder');
    const change = () =>
      userEvent.click(
        d.getByRole('button', { name: 'Cambiar la carpeta del dispositivo' }),
      );
    picker.mockResolvedValue('/Volumes/LENTA');
    await change();
    await waitFor(() => expect(late).toBeDefined());
    picker.mockResolvedValue('/Volumes/NUEVA');
    await change();
    await d.findByText('Encontrado: 7 juegos de 14 sistemas.');
    await act(async () => {
      late!();
      await Promise.resolve();
    });
    expect(
      d.getByText('Encontrado: 7 juegos de 14 sistemas.'),
    ).toBeInTheDocument();
  });

  it('the games folder can be another one inside the card only', async () => {
    const { d } = await open('none');
    const picker = vi.spyOn(b, 'pickFolder');
    const change = () =>
      userEvent.click(
        d.getByRole('button', { name: 'Cambiar la carpeta de los juegos' }),
      );
    picker.mockResolvedValue('/Users/demo/juegos');
    await change();
    expect(await d.findByRole('alert')).toHaveTextContent(
      'Esa carpeta no está dentro de la tarjeta.',
    );
    picker.mockResolvedValue(`${MOCK_NEW_CARD}/Mis cosas/ROMS`);
    await change();
    expect(await d.findByText('Mis cosas/ROMS')).toBeInTheDocument();
    expect(d.queryByRole('alert')).toBeNull();
  });

  it('an empty card can be added', async () => {
    const { d } = await open('none', {
      probe: (p) => ({ ...p, games: 0, systems: 0 }),
    });
    expect(d.getByText('No hay juegos todavía.')).toBeInTheDocument();
    expect(submit()).toBeEnabled();
  });

  it('a refusal is said and nothing is lost', async () => {
    const { d } = await open('none');
    b.addDevice = () =>
      Promise.reject(
        Object.assign(new Error('x'), { code: 'device-not-allowed' }),
      );
    await userEvent.click(submit());
    expect(await d.findByRole('alert')).toBeInTheDocument();
    expect(submit()).toBeEnabled();
  });

  it('Escape closes it and the focus goes back', async () => {
    await open('none');
    await userEvent.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(screen.getByRole('button', { name: 'abrir' })).toHaveFocus();
  });

  it('with no folder it starts at the first card, or asks for one', async () => {
    const { d } = await open('none', { path: null });
    expect(d.getByText('/Volumes/ANBERNIC')).toBeInTheDocument();
  });
});

describe('Anbernic', () => {
  it.each([
    ['Sí', false, 'anbernic-android'],
    ['No, Linux', false, 'anbernic-stock'],
    ['No lo sé', true, 'anbernic-android'],
  ])(
    '«¿Tu Anbernic lleva Android?» %s (Android folder: %s) adds %s',
    async (answer, android, profile) => {
      const { d } = await open('anbernic-android', {
        probe: (p) => ({ ...p, android }),
      });
      await userEvent.selectOptions(uses(), 'Anbernic');
      expect(d.getByText('¿Tu Anbernic lleva Android?')).toBeInTheDocument();
      expect(
        d.getByText('La RG Rotate lleva Android; la RG SP, Linux.'),
      ).toBeInTheDocument();
      expect(submit()).toBeDisabled();
      await userEvent.click(d.getByRole('radio', { name: answer }));
      await waitFor(() => expect(submit()).toBeEnabled());
      await userEvent.click(submit());
      await waitFor(() =>
        expect(added()).toMatchObject({ profile_id: profile }),
      );
    },
  );

  it('«No lo sé» without an Android folder explains how to find out and lets both be chosen', async () => {
    const { d } = await open('anbernic-android', {
      probe: (p) => ({ ...p, android: false }),
    });
    await userEvent.selectOptions(uses(), 'Anbernic');
    await userEvent.click(d.getByRole('radio', { name: 'No lo sé' }));
    expect(d.getByText(/^Mira en la consola:/)).toBeInTheDocument();
    await waitFor(() => expect(submit()).toBeEnabled());
    expect(uses().selectedOptions[0]).toHaveTextContent(
      'Anbernic (Linux, de fábrica)',
    );
    await userEvent.click(d.getByRole('radio', { name: 'Sí' }));
    await waitFor(() =>
      expect(uses().selectedOptions[0]).toHaveTextContent(
        'Anbernic con Android',
      ),
    );
  });

  it('one that is recognised is called by what it runs', async () => {
    await open('none', { path: '/Volumes/ANBERNIC' });
    expect(uses().selectedOptions[0]).toHaveTextContent(
      'Anbernic (Linux, de fábrica)',
    );
  });

  it('a second card proposes its number and says each is apart', async () => {
    const { d } = await open('two-cards');
    expect(d.getByRole('textbox', { name: 'Nombre' })).toHaveValue(
      'Mi Anbernic, tarjeta 2',
    );
    expect(
      d.getByText('De momento cada tarjeta se añade por separado.'),
    ).toBeInTheDocument();
  });
});

describe('folders of no known system', () => {
  it('do not hold the button, and are counted', async () => {
    const { d } = await open('anbernic-android');
    await userEvent.selectOptions(uses(), 'Anbernic');
    await userEvent.click(d.getByRole('radio', { name: 'Sí' }));
    expect(
      await d.findByText(
        'Encontrado: 660 juegos de 9 sistemas y 4 carpetas sin mirar.',
      ),
    ).toBeInTheDocument();
    expect(submit()).toBeEnabled();
  });

  it('can be told one by one, and the count changes', async () => {
    const { d } = await open('anbernic-android');
    await userEvent.selectOptions(uses(), 'Anbernic');
    await userEvent.click(d.getByRole('radio', { name: 'Sí' }));
    await waitFor(() => expect(submit()).toBeEnabled());
    expect(
      d.getByText('Hay 4 carpetas que no reconocemos'),
    ).toBeInTheDocument();
    await userEvent.click(
      d.getByRole('button', { name: 'Decir qué sistema es cada una' }),
    );
    await userEvent.selectOptions(
      d.getByRole('combobox', { name: 'Sistema de Mis juegos de PS1' }),
      'psx',
    );
    expect(
      await d.findByText(
        'Encontrado: 685 juegos de 9 sistemas y 3 carpetas sin mirar.',
      ),
    ).toBeInTheDocument();
    await userEvent.click(submit());
    await waitFor(() =>
      expect(added()).toMatchObject({
        systems: [{ system_id: 'psx', folder: 'Mis juegos de PS1' }],
      }),
    );
  });
});
