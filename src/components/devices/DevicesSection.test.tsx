import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';

import App from '@/App';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend } from '@/ipc/mock/mockBackend';
import type { MockDevicesScenario } from '@/ipc/mock/mockDevices';
import type { DevicesView } from '@/ipc/types';
import { resetDevicesStore, useDevicesStore } from '@/stores/devicesStore';
import { resetLibraryStore } from '@/stores/libraryStore';
import { resetMyLibraryStore } from '@/stores/myLibraryStore';
import { resetNavStore, useNavStore } from '@/stores/navStore';
import en from '../../../locales/en/ui.json';
import es from '../../../locales/es/ui.json';

afterEach(() => {
  act(() => {
    resetNavStore();
    resetDevicesStore();
    resetMyLibraryStore();
    resetLibraryStore();
  });
  setBackend(null);
});

async function start(
  devices: MockDevicesScenario,
  {
    library = 'two-roots' as 'two-roots' | 'none',
    patch = (v: DevicesView) => v,
  } = {},
) {
  resetNavStore();
  resetDevicesStore();
  resetMyLibraryStore();
  resetLibraryStore();
  const b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    storage: null,
    library,
    devices,
  });
  const list = b.listDevices.bind(b);
  b.listDevices = async () => patch(await list());
  setBackend(b);
  render(
    <I18nProvider locale="es">
      <App />
    </I18nProvider>,
  );
  const section = await screen.findByRole('region', { name: 'Dispositivos' });
  await waitFor(() => expect(useDevicesStore.getState().status).toBe('ready'));
  return { b, section: within(section) };
}
const row = (s: Awaited<ReturnType<typeof start>>['section'], name: string) =>
  s.findByRole('listitem', { name }).then((el) => within(el));

describe('«Dispositivos» on Inicio', () => {
  it('invites to add the first one', async () => {
    const { section } = await start('none');
    expect(
      await section.findByText(
        'Conecta la tarjeta de tu consola y compárala con tu biblioteca.',
      ),
    ).toBeInTheDocument();
    expect(
      section.getByRole('button', { name: 'Añadir dispositivo' }),
    ).toBeEnabled();
  });

  it('a connected one says its games and its free space, and opens', async () => {
    const { section } = await start('two', {
      patch: (v) => ({
        ...v,
        devices: v.devices.map((d) =>
          d.id === 'dev-1' ? { ...d, games: 903 } : d,
        ),
      }),
    });
    const mine = await row(section, 'Mi Anbernic');
    expect(mine.getByText('Conectado')).toBeInTheDocument();
    expect(mine.getByText('903 juegos')).toBeInTheDocument();
    expect(mine.getByText('18 GB libres')).toBeInTheDocument();
    await userEvent.click(
      mine.getByRole('button', { name: 'Abrir Mi Anbernic' }),
    );
    expect(useNavStore.getState()).toMatchObject({
      screen: 'device',
      deviceId: 'dev-1',
    });
  });

  it('one that is not connected says when it was read, and still opens', async () => {
    const { section } = await start('two');
    const mine = await row(section, 'Mi Ayaneo');
    expect(mine.getByText('Sin conectar')).toBeInTheDocument();
    expect(mine.getByText(/^Leído el \d+ \w+ \d{4}$/)).toBeInTheDocument();
    expect(mine.getByRole('button', { name: 'Abrir Mi Ayaneo' })).toBeEnabled();
  });

  it('one that is being read says how far', async () => {
    const { section } = await start('two');
    act(() =>
      useDevicesStore.setState((s) => ({
        view: {
          ...s.view!,
          devices: s.view!.devices.map((d) =>
            d.id === 'dev-1' ? { ...d, state: 'reading' as const } : d,
          ),
        },
        reading: {
          'dev-1': {
            id: 'dev-1',
            step: 'contents',
            system: null,
            done: 340,
            total: 900,
          },
        },
      })),
    );
    const mine = await row(section, 'Mi Anbernic');
    expect(mine.getByText('Leyendo')).toBeInTheDocument();
    expect(mine.getByText('Leyendo… 340 de 900 juegos')).toBeInTheDocument();
  });

  it('asks which card it is, and no answer is the default', async () => {
    const { b, section } = await start('alike');
    const answer = vi.spyOn(b, 'answerDevice');
    const mine = await row(section, 'Mi Anbernic');
    const group = within(mine.getByRole('group', { name: '¿Qué tarjeta es?' }));
    expect(
      group.getByText('¿Es Mi Anbernic o Mi Ayaneo? Tienen los mismos juegos.'),
    ).toBeInTheDocument();
    const buttons = group.getAllByRole('button');
    expect(buttons.map((x) => x.textContent)).toEqual([
      'Es Mi Anbernic',
      'Es Mi Ayaneo',
      'Es otra tarjeta',
    ]);
    expect(new Set(buttons.map((x) => x.className)).size).toBe(1);
    expect(buttons).not.toContain(document.activeElement);
    await userEvent.click(buttons[1]!);
    expect(answer).toHaveBeenCalledWith('dev-2', 'it-is');
  });

  it('asks which is the card of one that came in a copy', async () => {
    const { b, section } = await start('imported');
    const answer = vi.spyOn(b, 'answerDevice');
    const mine = await row(section, 'Mi Anbernic');
    const group = within(mine.getByRole('group', { name: '¿Qué tarjeta es?' }));
    expect(
      group.getByText('¿Es la tarjeta de Mi Anbernic?'),
    ).toBeInTheDocument();
    await userEvent.click(
      group.getByRole('button', { name: 'Es otra tarjeta' }),
    );
    expect(answer).toHaveBeenCalledWith('dev-1', 'it-is-another');
  });

  it('a card like last time says so with its date', async () => {
    const { section } = await start('two', {
      patch: (v) => ({
        ...v,
        devices: v.devices.map((d) =>
          d.id === 'dev-1'
            ? { ...d, last_read_at: d.connected_since! - 864_000 }
            : d,
        ),
      }),
    });
    const mine = await row(section, 'Mi Anbernic');
    expect(
      mine.getByText(/^Igual que en la última lectura, el \d+/),
    ).toBeInTheDocument();
  });

  it('without a library it says to choose one first', async () => {
    const { section } = await start('none', { library: 'none' });
    expect(
      await section.findByText(
        'Para añadir un dispositivo, primero elige tu biblioteca.',
      ),
    ).toBeInTheDocument();
    expect(section.queryByRole('button', { name: /^Añadir/ })).toBeNull();
    await userEvent.click(
      section.getByRole('button', { name: 'Elegir mi biblioteca' }),
    );
    expect(
      screen.getByRole('region', { name: 'Mi biblioteca' }),
    ).toContainElement(document.activeElement as HTMLElement);
  });

  it('a boot partition has no button', async () => {
    const { section } = await start('boot');
    const boot = (await section.findByText('BATOCERA')).closest('li')!;
    expect(boot).toHaveTextContent(
      'Es la partición de arranque. Los juegos están en otra.',
    );
    expect(within(boot).queryByRole('button')).toBeNull();
  });

  it('the volume of an added device is not listed twice', async () => {
    const { b, section } = await start('two');
    b.mountedVolumes = () =>
      Promise.resolve([{ path: '/Volumes/ANBERNIC-2', name: 'ANBERNIC-2' }]);
    act(() => void window.dispatchEvent(new Event('focus')));
    await row(section, 'Mi Anbernic');
    await waitFor(() =>
      expect(section.queryByText('Small library')).toBeNull(),
    );
    expect(section.queryByText('ANBERNIC-2')).toBeNull();
  });

  it('a card can be added, imported or opened, and says what it looks like', async () => {
    const { section } = await start('two');
    const card = (await section.findByText('SIN TITULO')).closest('li')!;
    expect(card).toHaveTextContent('64 GB');
    expect(card).toHaveTextContent('Parece muOS');
    for (const name of [
      'Añadir SIN TITULO',
      'Importar a la biblioteca',
      'Abrir SIN TITULO',
    ])
      expect(within(card).getByRole('button', { name })).toBeEnabled();
    expect(
      section.getByText(
        'Si tu ordenador ofrece inicializar o formatear la tarjeta, di que no.',
      ),
    ).toBeInTheDocument();
  });

  it('nothing says any more that it will come', () => {
    expect(es.start.devices).not.toHaveProperty('soon');
    expect(en.start.devices).not.toHaveProperty('soon');
  });
});
