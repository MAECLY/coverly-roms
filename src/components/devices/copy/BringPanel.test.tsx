import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import App from '@/App';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { NOT_BROUGHT } from '@/ipc/deviceBringTypes';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, type MockBackend } from '@/ipc/mock/mockBackend';
import {
  MOCK_BRING_JOB,
  type MockBringScenario,
} from '@/ipc/mock/mockDeviceBring';
import { resetDeviceChoiceStore } from '@/stores/deviceChoiceStore';
import {
  resetDeviceCopyStore,
  useDeviceCopyStore,
} from '@/stores/deviceCopyStore';
import { resetDevicesStore, useDevicesStore } from '@/stores/devicesStore';
import { resetLibraryStore } from '@/stores/libraryStore';
import { resetMyLibraryStore } from '@/stores/myLibraryStore';
import { resetNavStore, useNavStore } from '@/stores/navStore';
import { stubLayout } from '@/test/layout';

let unstub: () => void;
let b: MockBackend;
const user = userEvent.setup();

function reset() {
  resetNavStore();
  resetDevicesStore();
  resetDeviceChoiceStore();
  resetDeviceCopyStore();
  resetMyLibraryStore();
  resetLibraryStore();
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

async function open(scenario: MockBringScenario = 'bring') {
  b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    storage: null,
    devices: scenario,
    library: 'two-roots',
  });
  setBackend(b);
  useNavStore.getState().openDevice('dev-1');
  render(
    <I18nProvider locale="es">
      <App />
    </I18nProvider>,
  );
  await waitFor(() => expect(useDevicesStore.getState().rows).not.toBeNull());
}
const button = (name: string | RegExp) => screen.findByRole('button', { name });
const press = async (name: string | RegExp) => user.click(await button(name));
const panel = (name: string | RegExp = /^Traer/) =>
  screen.findByRole('region', { name });
const rows = () => useDevicesStore.getState().rows!.rows;
const store = () => useDeviceCopyStore.getState();
/** The names of these are free in the library. */
const onlyThere = (n: number) =>
  rows()
    .filter((r) => r.status === 'only-device')
    .filter((r) => Number(r.device!.id.slice(2)) % 69 !== 47)
    .slice(0, n)
    .map((r) => r.device!.id);
const said = (text: string | RegExp, name?: RegExp) =>
  waitFor(async () =>
    expect(
      within(await panel(name)).getAllByRole('status')[0],
    ).toHaveTextContent(text),
  );
const BACK = /^Deshacer lo que trajiste/;
async function list(scenario?: MockBringScenario, games?: string[]) {
  await open(scenario);
  await act(() => store().bring('dev-1', { games: games ?? onlyThere(3) }));
}
async function bring(scenario?: MockBringScenario, n = 3) {
  await open(scenario);
  await act(() => store().bring('dev-1', { games: onlyThere(n) }));
  await press(`Traer ${n} juegos`);
}
const filter = async (name: RegExp) => {
  await user.click(screen.getByRole('radio', { name }));
};

describe('choosing what to bring', () => {
  it('one, from its row, with the keyboard, and back to its row', async () => {
    await open();
    await filter(/^Solo en Mi/);
    await waitFor(() =>
      expect(rows().every((r) => r.status === 'only-device')).toBe(true),
    );
    const grid = await screen.findByRole('grid');
    grid.focus();
    await user.keyboard('{ArrowDown}{Enter}');
    const title = rows()[1]!.device!.title;
    const one = await button('Traer a la biblioteca…');
    one.focus();
    await user.keyboard('{Enter}');
    expect(await panel()).toHaveAccessibleName('Traer 1 juego de Mi Anbernic');
    await waitFor(() =>
      expect(
        screen.getByRole('heading', { name: /^Traer 1 juego/ }),
      ).toHaveFocus(),
    );
    (await button('Cancelar')).focus();
    await user.keyboard('{Enter}');
    const back = await screen.findByRole('grid');
    await waitFor(() => expect(back).toHaveFocus());
    const active = document.getElementById(
      back.getAttribute('aria-activedescendant')!,
    );
    expect(active).toHaveTextContent(title);
  });

  it('many, from the menu, and only what the library does not have', async () => {
    await open();
    await press('Acciones de Mi Anbernic');
    await user.click(
      await screen.findByRole('menuitem', { name: 'Traer juegos…' }),
    );
    expect(
      await screen.findByRole('heading', {
        name: 'Elige los juegos que quieras traer de Mi Anbernic.',
      }),
    ).toHaveFocus();
    await waitFor(() =>
      expect(rows().every((r) => r.status === 'only-device')).toBe(true),
    );
    await user.click(
      (await screen.findAllByRole('checkbox', { name: /^Elegir/ }))[1]!,
    );
    const plan = vi.spyOn(b, 'planDeviceImport');
    await press('Traer…');
    expect(plan).toHaveBeenCalledWith('dev-1', {
      games: [rows()[0]!.device!.id],
    });
  });

  it('all that only the device has, in one click', async () => {
    await open();
    await filter(/^Solo en Mi/);
    const plan = vi.spyOn(b, 'planDeviceImport');
    await press(/^Traer \d+ a la biblioteca…$/);
    expect(plan.mock.calls[0]![1]).toMatchObject({
      filter: { status: 'only-device', there: true },
    });
    expect(await panel()).toBeVisible();
  });

  it('into a library with no games', async () => {
    await open('bring-empty');
    expect(
      await screen.findByText(
        'Tu biblioteca no tiene juegos. Puedes traer los de Mi Anbernic.',
      ),
    ).toBeVisible();
    await press(/^Traer \d+ a la biblioteca…$/);
    expect(await button(/^Traer \d+ juegos$/)).toBeEnabled();
  });

  it('a device that is away says to connect it', async () => {
    await open();
    await filter(/^Solo en Mi/);
    act(() =>
      useDevicesStore.setState(({ view }) => ({
        view: {
          ...view!,
          devices: view!.devices.map((d) =>
            d.id === 'dev-1' ? { ...d, state: 'offline', path: null } : d,
          ),
        },
      })),
    );
    await waitFor(() =>
      expect(rows().every((r) => r.status === 'only-device')).toBe(true),
    );
    (await screen.findByRole('grid')).focus();
    await user.keyboard('{Enter}');
    expect(await button('Traer a la biblioteca…')).toBeDisabled();
    expect(screen.getByText('Conecta Mi Anbernic para traerlo.')).toBeVisible();
  });
});

describe('the list of what comes', () => {
  it('says what comes, where, and what stays', async () => {
    await list();
    const p = await panel();
    expect(p).toHaveTextContent(/Se traerán 3 juegos, \d/);
    expect(p).toHaveTextContent(
      'En Mi Anbernic no cambia nada. Las carátulas de la consola no se traen.',
    );
    expect(p).toHaveTextContent(/En Juegos quedarán \d+.* libres\./);
    expect(p).toHaveTextContent('1 partida se queda en Mi Anbernic.');
  });

  it('a card that cannot be written is not asked about', async () => {
    await list('bring-locked');
    expect(screen.queryByRole('group', { name: /tarjeta/ })).toBeNull();
    await press('Traer 3 juegos');
    await said('3 juegos traídos. Ya puedes expulsar la tarjeta.');
  });

  it('every reason is told in words', async () => {
    await open('bring-left');
    const games = rows().flatMap((r) => (r.device ? [r.device.id] : []));
    await act(() => store().bring('dev-1', { games }));
    const p = await panel();
    for (const kind of NOT_BROUGHT) expect(p).not.toHaveTextContent(kind);
    expect(p).not.toHaveTextContent('devices.bring');
    expect(p).toHaveTextContent('Ya está en tu biblioteca');
    expect(p).toHaveTextContent('Es una licencia o una BIOS');
  });

  it('one that may be there can be checked, and the list follows', async () => {
    await open();
    const unread = rows().find(
      (r) => r.status === 'same' && r.proof !== 'full',
    )!;
    await act(() => store().bring('dev-1', { games: [unread.device!.id] }));
    expect(await panel()).toHaveTextContent('Puede que ya esté. Compruébalo');
    const again = vi.spyOn(b, 'planDeviceImport');
    await press(`Comprobar del todo ${unread.device!.title}`);
    await waitFor(() => expect(again).toHaveBeenCalled());
    await waitFor(async () =>
      expect(await panel()).toHaveTextContent('Ya está en tu biblioteca'),
    );
  });

  it('a cut one comes only if it is ticked', async () => {
    await open();
    const cut = rows().find(
      (r) => r.status === 'incomplete' && r.device?.incomplete,
    )!;
    await act(() => store().bring('dev-1', { games: [cut.device!.id] }));
    expect(await panel()).toHaveTextContent('No hay nada que traer.');
    const title = cut.device!.title;
    expect(screen.getByRole('checkbox', { name: title })).not.toBeChecked();
    await user.click(screen.getByRole('checkbox', { name: title }));
    expect(await button('Traer 1 juego')).toBeEnabled();
    expect(screen.getByRole('checkbox', { name: title })).toBeChecked();
    await user.click(screen.getByRole('checkbox', { name: title }));
    expect(await button('Cerrar')).toBeEnabled();
  });

  it('a taken name shows the other one before it is brought', async () => {
    await open();
    const changed = rows().find((r) => r.status === 'changed')!;
    await act(() =>
      store().bring('dev-1', {
        games: [changed.device!.id],
        other_name: [changed.device!.id],
      }),
    );
    expect(await panel()).toHaveTextContent(/Se llamará .+ \(2\)\.\w+/);
  });

  it('without room, the button waits', async () => {
    await list('bring-no-room');
    expect(screen.getByRole('alert')).toHaveTextContent(
      /^No caben en Juegos: hacen falta .+ y hay .+ libres\.$/,
    );
    expect(await button('Traer 3 juegos')).toBeDisabled();
  });

  it('so much is asked twice', async () => {
    await list('bring-large');
    const apply = vi.spyOn(b, 'applyDeviceImport');
    await press('Traer 3 juegos');
    const ask = await screen.findByRole('alertdialog');
    expect(ask).toHaveTextContent('¿Traer 62');
    expect(apply).not.toHaveBeenCalled();
    await user.click(within(ask).getByRole('button', { name: /^Traer 62/ }));
    expect(apply).toHaveBeenCalledWith('dev-1', expect.any(String), true);
  });

  it('the second click of the one that opened it does nothing', async () => {
    await list();
    const apply = vi.spyOn(b, 'applyDeviceImport');
    fireEvent.click(await button('Traer 3 juegos'), { detail: 2 });
    expect(apply).not.toHaveBeenCalled();
  });

  it('a list that changed comes back, and nothing came', async () => {
    await list('bring-expired');
    await press('Traer 3 juegos');
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Mi Anbernic cambió. Esta es la lista nueva. 1 juego ya no está en la lista.',
    );
    expect(await button('Traer 2 juegos')).toBeEnabled();
  });
});

describe('how it ends', () => {
  it('is told once, and the library has them', async () => {
    await open();
    const games = onlyThere(3);
    await act(() => store().bring('dev-1', { games }));
    await press('Traer 3 juegos');
    await said('3 juegos traídos. Ya puedes expulsar la tarjeta.');
    expect(
      screen
        .getAllByRole('status')
        .filter((s) => s.textContent!.includes('3 juegos traídos')),
    ).toHaveLength(1);
    await waitFor(() =>
      expect(
        rows()
          .filter((r) => r.library !== null)
          .map((r) => r.device?.id),
      ).toEqual(expect.arrayContaining(games)),
    );
    expect(games).toHaveLength(3);
  });

  it('what did not come has its why', async () => {
    await bring('bring-failed');
    await said(/^Juegos traídos: 1 de 3\./);
    const p = await panel();
    expect(p).toHaveTextContent('Sin traer');
    expect(p).toHaveTextContent('No se puede leer');
  });

  it('a full disk of the library says what to do', async () => {
    await bring('bring-full');
    await said('No queda sitio en Juegos. Juegos traídos: 2 de 3.');
    expect(await panel()).toHaveTextContent('Haz sitio y continúa.');
    await press('Continuar');
    await said(/^3 juegos traídos\./);
  });

  it('without the device it waits, and can be undone all the same', async () => {
    await bring('bring-unplugged');
    await said('Se desconectó Mi Anbernic. Juegos traídos: 2 de 3.');
    expect(await button('Continuar')).toBeDisabled();
    await press('Deshacer');
    expect(
      await screen.findByRole('group', { name: '¿Deshacer lo que trajiste?' }),
    ).toHaveTextContent('Mi Anbernic no está conectado.');
  });

  it('it stops when it is asked to', async () => {
    await bring('bring-slow');
    await said('Trayendo juegos de Mi Anbernic');
    expect(screen.getByText('Trayendo')).toBeVisible();
    await waitFor(() => expect(store().view!.game).toBe(3));
    await press('Parar');
    await said('Paraste antes de terminar. Juegos traídos: 2 de 3.');
    expect(await panel()).toHaveTextContent(
      'Darlo por terminado no borra nada',
    );
  });

  it('the games of a location that did not begin are told', async () => {
    const LATER = '1 juego va a otra ubicación: tendrás que elegirlo otra vez.';
    await bring('bring-two', 4);
    await said(/^Paraste antes de terminar\. Juegos traídos: 2 de 4\.$/);
    expect(await panel()).toHaveTextContent(LATER);
    await press('Cerrar');
    const waits = (await screen.findByText(/^Falta terminar de traer/))
      .parentElement;
    expect(waits).toHaveTextContent('2 de 4');
    expect(waits).toHaveTextContent(LATER);
    await press('Continuar');
    await said(/^Juegos traídos: 3 de 4\./);
    expect(await panel()).toHaveTextContent(LATER);
  });

  it('a job of before is told, and goes on', async () => {
    await open('bring-paused');
    expect(
      await screen.findByText(/^Falta terminar de traer juegos .+: 4 de \d+/),
    ).toBeVisible();
    await press('Continuar');
    await said(/juegos traídos\./);
  });

  it('a job of before can be done with', async () => {
    await open('bring-paused');
    const close = vi.spyOn(b, 'closeDeviceJob');
    await press('Darlo por terminado');
    expect(close).toHaveBeenCalledWith(MOCK_BRING_JOB);
    await waitFor(() =>
      expect(screen.queryByText(/^Falta terminar de traer/)).toBeNull(),
    );
  });
});

describe('undoing it', () => {
  async function undo(scenario?: MockBringScenario, yes = 'Sí, quitarlos') {
    await bring(scenario);
    await said(/^3 juegos traídos\./);
    await press('Deshacer');
    await press(yes);
  }

  it('asks how many leave, and «No» leaves them', async () => {
    await bring();
    await said(/^3 juegos traídos\./);
    await press('Deshacer');
    expect(
      await screen.findByRole('group', { name: '¿Deshacer lo que trajiste?' }),
    ).toHaveTextContent(
      '¿Quitar de tu biblioteca los 3 juegos que trajiste de Mi Anbernic?',
    );
    await press('No');
    expect(screen.queryByRole('group', { name: /^¿Deshacer/ })).toBeNull();
    expect((await b.jobHistory())[0]).toMatchObject({ undone: false });
  });

  it('takes them out', async () => {
    await undo();
    await said('Deshecho. 3 juegos ya no están en tu biblioteca.', BACK);
  });

  it('the only copy stays, and says why', async () => {
    await undo('bring-undone-kept');
    await said('Salieron de tu biblioteca 1 de 3 juegos.', BACK);
    const p = await panel(BACK);
    expect(p).toHaveTextContent('Se quedan en tu biblioteca');
    expect(p).toHaveTextContent('Es la única copia');
    expect(p).toHaveTextContent('Cambió, o un programa lo tiene abierto');
  });

  it('what is only there waits for the device', async () => {
    await undo('bring-undone-away');
    await said('No se quitó nada de tu biblioteca.', BACK);
    expect(await panel(BACK)).toHaveTextContent(
      '3 esperan a que conectes Mi Anbernic.',
    );
    expect(await button('Volver a deshacer')).toBeEnabled();
  });

  it('one that is stopped says how far it got, and can be ended', async () => {
    await undo('bring-undo-stops');
    await press('Parar');
    await said(
      'Paraste antes de terminar. Salieron de tu biblioteca 2 de 3 juegos.',
      BACK,
    );
    const p = within(await panel(BACK));
    expect(p.queryByRole('alert')).toBeNull();
    expect(p.queryByRole('button', { name: 'Continuar' })).toBeNull();
    await press('Terminar de deshacer');
    await press(/^Sí, quitarlo/);
    await said('Deshecho. 1 juego ya no está en tu biblioteca.', BACK);
  });

  it('newer jobs are named, and go first', async () => {
    await undo('bring-later', 'Deshacer todo en orden');
    await said(/^Deshecho\./, BACK);
    expect(await panel(BACK)).toHaveTextContent(
      'También se deshizo 1 trabajo posterior.',
    );
  });
});
