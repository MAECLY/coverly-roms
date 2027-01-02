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
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, type MockBackend } from '@/ipc/mock/mockBackend';
import {
  MOCK_COPY_JOB,
  type MockCopyScenario,
} from '@/ipc/mock/mockDeviceCopy';
import { BackendError } from '@/ipc/errors';
import type { DeviceCopyEnd, DeviceCopyView } from '@/ipc/types';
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
let tell: (v: DeviceCopyView) => void;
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

async function open(scenario: MockCopyScenario = 'copy') {
  b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    storage: null,
    devices: scenario,
    library: 'two-roots',
  });
  const listen = b.onDeviceCopy.bind(b);
  b.onDeviceCopy = (cb) => {
    tell = cb;
    return listen(cb);
  };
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
const panel = () =>
  screen.findByRole('region', { name: 'Copiar a Mi Anbernic' });
/** What is said aloud in the panel. */
const said = async (text: string | RegExp) =>
  waitFor(async () =>
    expect(within(await panel()).getAllByRole('status')[0]).toHaveTextContent(
      text,
    ),
  );
async function list(scenario?: MockCopyScenario) {
  await open(scenario);
  await press('Ver y copiar');
  await button(/^(Copiar \d|Cambiar)/);
}
async function copy(scenario?: MockCopyScenario) {
  await list(scenario);
  await press('Sí, es esta');
  await press('Copiar 12 juegos');
}

describe('the list of a copy', () => {
  it('says how many, how much, and that nothing is removed', async () => {
    await list();
    const p = await panel();
    expect(p).toHaveTextContent(/Se copiarán 12 juegos, .+ Quedarán .+ libres/);
    expect(p).toHaveTextContent('No se quitará ni se cambiará nada');
    expect(p).not.toHaveTextContent('llegarán en otra versión');
    expect(p).toHaveTextContent('Nadie ha probado todavía Coverly');
    expect(p).toHaveTextContent('a Roms/SNES');
  });

  it('the question starts on neither button', async () => {
    await list();
    const yes = await button('Sí, es esta');
    const no = await button('No');
    expect(yes).not.toHaveFocus();
    expect(no).not.toHaveFocus();
    expect(yes.closest('[role=group]')).toHaveTextContent(
      'Vas a escribir en esta tarjeta de 64 GB. Tiene ',
    );
    expect(await button('Copiar 12 juegos')).toBeDisabled();
    const apply = vi.spyOn(b, 'applyDeviceSync');
    await user.click(yes);
    await press('Copiar 12 juegos');
    expect(apply).toHaveBeenCalledWith('dev-1', '1', true, false);
  });

  it('«No» copies nothing and lets go of the card', async () => {
    await list();
    const close = vi.spyOn(b, 'closeDeviceSync');
    const apply = vi.spyOn(b, 'applyDeviceSync');
    await press('No');
    await waitFor(() => expect(close).toHaveBeenCalled());
    expect(apply).not.toHaveBeenCalled();
    expect(screen.queryByRole('region', { name: /^Copiar a/ })).toBeNull();
  });

  it('the second click of a double click does not close it', async () => {
    await open();
    await press('Ver y copiar');
    const cancel = await button('Cancelar');
    fireEvent.click(cancel, { detail: 2 });
    expect(await panel()).toBeVisible();
    fireEvent.click(cancel, { detail: 1 });
    expect(screen.queryByRole('region', { name: /^Copiar a/ })).toBeNull();
  });

  it('closed before the list arrives, the card is let go twice', async () => {
    await open();
    const close = vi.spyOn(b, 'closeDeviceSync');
    const plan = await b.planDeviceSync('dev-1', false);
    let arrive = () => {};
    b.planDeviceSync = () => new Promise((done) => (arrive = () => done(plan)));
    await press('Ver y copiar');
    await press('Cerrar');
    await waitFor(() => expect(close).toHaveBeenCalledTimes(1));
    await act(async () => arrive());
    await waitFor(() => expect(close).toHaveBeenCalledTimes(2));
    expect(useDeviceCopyStore.getState().plan).toBeNull();
  });

  it('after an answer the focus is on the title', async () => {
    await list();
    await press('Sí, es esta');
    const title = within(await panel()).getByRole('heading', { level: 2 });
    expect(title).toHaveFocus();
    await press('Copiar 12 juegos');
    await said('12 juegos copiados.');
    await press('Expulsar');
    await screen.findByText('Ya puedes sacar la tarjeta.');
    expect(title).toHaveFocus();
  });

  it('what is not copied is told, with why', async () => {
    await list('copy-left');
    const left = screen.getByRole('region', { name: /^No se copiarán/ });
    expect(left).toHaveTextContent('Un archivo pasa de 4 GB');
    expect(await panel()).toHaveTextContent(
      'Se quedan en la biblioteca: 2 archivos de licencia y 1 archivo de BIOS.',
    );
  });

  it('says which games are extracted, and which cannot be', async () => {
    await list('copy-left');
    expect(await panel()).toHaveTextContent(
      '2 juegos se extraen al copiarlos: la consola no abre su archivo comprimido.',
    );
    expect(
      screen.getByRole('region', { name: /^No se copiarán/ }),
    ).toHaveTextContent('dentro hay más de un archivo');
  });

  it('one that seems cut can be copied all the same', async () => {
    await list('copy-left');
    const decide = vi.spyOn(b, 'decideDeviceGames');
    await press(/^Verlos: Parecen incompletos/);
    const all = await screen.findAllByRole('button', {
      name: /de todas formas$/,
    });
    await user.click(all[0]!);
    await waitFor(() =>
      expect(decide).toHaveBeenCalledWith('dev-1', {
        games: [expect.any(String)],
        decision: 'anyway',
      }),
    );
    await waitFor(() =>
      expect(
        screen.getByRole('region', { name: /^No se copiarán/ }),
      ).toBeInTheDocument(),
    );
  });

  it('a folder that is not known is asked for', async () => {
    await list('copy-left');
    const set = vi.spyOn(b, 'setDeviceFolder');
    const field = await screen.findByLabelText(/^Carpeta para/);
    expect(field).toHaveValue('PSP');
    expect(field).toHaveAccessibleDescription(/en el menú de la consola/);
    await user.clear(field);
    await user.type(field, 'MiCarpeta');
    await press(/^Usar esta carpeta/);
    expect(set).toHaveBeenCalledWith('dev-1', expect.any(String), 'MiCarpeta');
    await waitFor(() =>
      expect(screen.queryByLabelText(/^Carpeta para/)).toBeNull(),
    );
  });

  it('a list that expired comes back with what changed', async () => {
    await list('copy-expired');
    await press('Sí, es esta');
    await press('Copiar 12 juegos');
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Mi Anbernic cambió. Esta es la lista nueva. 1 juego ya no está en la lista.',
    );
    for (const see of screen.getAllByRole('button', { name: /^Verl/ }))
      await user.click(see);
    expect(screen.getAllByText('Nuevo')).toHaveLength(1);
    // The card is asked for again.
    expect(await button('Copiar 12 juegos')).toBeDisabled();
  });

  it('a large one is asked twice', async () => {
    await list('copy-large');
    const apply = vi.spyOn(b, 'applyDeviceSync');
    await press('Sí, es esta');
    await press('Copiar 12 juegos');
    const ask = await screen.findByRole('alertdialog');
    expect(ask).toHaveTextContent('¿Copiar 62 GB?');
    expect(apply).not.toHaveBeenCalled();
    await user.click(within(ask).getByRole('button', { name: 'Copiar 62 GB' }));
    expect(apply).toHaveBeenCalledWith('dev-1', '1', true, true);
  });

  it('one that does not fit goes to what goes', async () => {
    await open();
    const plan = b.planDeviceSync.bind(b);
    b.planDeviceSync = async (id, all) => {
      const p = await plan(id, all);
      const space = { ...p.plan.space, short_by: 3e9 };
      return { ...p, plan: { ...p.plan, space } };
    };
    await press('Ver y copiar');
    expect(await screen.findByText(/No cabe: faltan 3 GB/)).toBeVisible();
    expect(screen.queryByRole('button', { name: /^Copiar \d/ })).toBeNull();
    await press('Cambiar qué se lleva');
    await screen.findByRole('heading', { name: 'Qué se lleva' });
  });
});

describe('a copy that runs', () => {
  it('shows the game, the count and how to stop it', async () => {
    await copy('copy-slow');
    await said('Copiando a Mi Anbernic');
    const p = await panel();
    await waitFor(() => expect(p).toHaveTextContent('Juego 7 de 12'));
    expect(p).toHaveTextContent('No desconectes la tarjeta.');
    await press('Parar');
    await said('Paraste la copia. Se copiaron 6 de 12 juegos.');
  });

  it('escape does not stop a copy', async () => {
    await copy('copy-slow');
    const stop = vi.spyOn(b, 'stopDeviceSync');
    await said('Copiando a Mi Anbernic');
    await user.keyboard('{Escape}');
    // Nor does closing its panel, or its screen.
    await press('Cerrar');
    expect(await screen.findByText('Copiando a Mi Anbernic')).toBeVisible();
    act(() => useNavStore.getState().closeDevice());
    expect(await screen.findByText('Copiando a Mi Anbernic')).toBeVisible();
    expect(stop).not.toHaveBeenCalled();
    await press('Ver');
    await said('Copiando a Mi Anbernic');
    await press('Parar');
  });

  it('checking comes after the last game', async () => {
    await copy('copy-slow');
    await waitFor(async () =>
      expect(await panel()).toHaveTextContent('Juego 7 de 12'),
    );
    // The mock holds there, once it has told all of that game.
    await waitFor(() => {
      const { bytes, total } = useDeviceCopyStore.getState().view!;
      expect(bytes / total).toBeGreaterThan(0.5);
    });
    const view = useDeviceCopyStore.getState().view!;
    act(() => tell({ ...view, state: 'finishing' }));
    await said('Comprobando lo que se copió…');
    expect(screen.queryByRole('button', { name: 'Parar' })).toBeNull();
    await act(() => b.stopDeviceSync());
  });
});

describe('how a copy ends', () => {
  it('the end is said aloud', async () => {
    await copy();
    await said(
      '12 juegos copiados. Carátulas copiadas: 10. Ya puedes expulsar la tarjeta.',
    );
    await press('Ver detalles');
    expect(
      within(screen.getByRole('list', { name: 'Copiados' })).getAllByRole(
        'listitem',
      ),
    ).toHaveLength(12);
    await press('Expulsar');
    expect(
      await screen.findByText('Ya puedes sacar la tarjeta.'),
    ).toBeVisible();
  });

  it('a card in use names the program', async () => {
    await copy('copy-in-use');
    await said('12 juegos copiados.');
    await press('Expulsar');
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Finder está usando la tarjeta.',
    );
  });

  it('a disk that is also of the library is not asked for twice', async () => {
    await copy('copy');
    await said('12 juegos copiados.');
    b.ejectDevice = () =>
      Promise.reject(new BackendError('device-disk-stays', 'library'));
    await user.click(
      within(await panel()).getByRole('button', { name: 'Expulsar' }),
    );
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'en ese mismo disco hay una ubicación de tu biblioteca',
    );
    expect(
      within(await panel()).queryByRole('button', { name: 'Expulsar' }),
    ).toBeNull();
  });

  it('one that failed has its why, and can be tried again', async () => {
    await copy('copy-failed');
    await said('Se copiaron 11 de 12 juegos.');
    expect(screen.getByRole('list', { name: 'Sin copiar' })).toHaveTextContent(
      'No se pudo leer en la biblioteca',
    );
    await press('Reintentar');
    expect(await button('Copiar 1 juego')).toBeVisible();
  });

  it('a card that was pulled out waits for it to return', async () => {
    await copy('copy-unplugged');
    await said('Se desconectó Mi Anbernic. Se copiaron 7 de 12 juegos.');
    expect(await button('Continuar')).toBeDisabled();
    expect(await button('Deshacer')).toBeDisabled();
    expect(await button('Darlo por terminado')).toBeEnabled();
  });

  it('a full card can go on or go back', async () => {
    await copy('copy-full');
    await said('No queda sitio. Se copiaron 7 de 12 juegos.');
    await press('Continuar');
    await said('12 juegos copiados.');
  });

  it.each([
    ['card-failed', 'Mi Anbernic da errores al escribir.'],
    [
      'read-only',
      'No se puede escribir en Mi Anbernic. Si está dañado, repáralo y después continúa o deshaz.',
    ],
    ['computer-full', 'El disco de tu ordenador está lleno.'],
    ['library', 'Se desconectó Disco.'],
  ] as const)('a copy that stopped by %s says so', async (kind, text) => {
    await copy();
    await said('12 juegos copiados.');
    const view = useDeviceCopyStore.getState().view!;
    const end = { ...view.end!, paused: { kind }, library: 'Disco', left: 1 };
    act(() => tell({ ...view, end }));
    await said(text);
    expect(await button('Continuar')).toBeEnabled();
  });

  it('a card that does not keep what is written says what not to do', async () => {
    await copy();
    await said('12 juegos copiados.');
    const view = useDeviceCopyStore.getState().view!;
    const bad = { not_kept: true, not_kept_games: ['Copper Fields'] };
    act(() => tell({ ...view, end: { ...view.end!, ...bad } }));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'No borres esos juegos de tu biblioteca.',
    );
    expect(await panel()).not.toHaveTextContent('Ya puedes expulsar');
    await press('Ver qué juegos');
    const games = screen.getByRole('list', { name: 'Ver qué juegos' });
    expect(within(games).getAllByRole('listitem')).toHaveLength(1);
  });

  it.each([
    [{ not_kept: true }, /^Esta tarjeta no guarda bien lo que se copia\./],
    [
      {
        not_kept: true,
        paused: { kind: 'card-failed' },
        done: ['Copper Fields'],
      },
      /^Mi Anbernic da errores al escribir\. Esta tarjeta no guarda bien/,
    ],
    [
      {
        done: ['Copper Fields'],
        failed: [{ title: 'Ember Harbor', why: 'unreadable' }],
        of: 2,
      },
      /^Se copiaron 1 de 2 juegos\./,
    ],
  ] as const)(
    'from another screen, what did not go well has no tick (%#)',
    async (how, text) => {
      await copy();
      await said('12 juegos copiados.');
      // It ends while something else is on screen.
      const view = useDeviceCopyStore.getState().view!;
      act(() => useNavStore.setState({ screen: 'main' }));
      act(() => tell(view));
      const line = () => document.querySelector('.storage-job')!;
      expect(line().querySelector('.text-cr-success')).not.toBeNull();
      act(() =>
        tell({ ...view, end: { ...view.end!, ...how } as DeviceCopyEnd }),
      );
      expect(line().querySelector('.truncate')).toHaveTextContent(text);
      expect(line()).not.toHaveTextContent('juegos copiados.');
      expect(line().querySelector('.text-cr-success')).toBeNull();
    },
  );

  it('a card that comes back is not one that can be taken out', async () => {
    await copy();
    await said('Ya puedes expulsar la tarjeta.');
    await press('Expulsar');
    expect(
      await screen.findByText('Ya puedes sacar la tarjeta.'),
    ).toBeVisible();
    await said(/^12 juegos copiados\. Carátulas copiadas: 10\.$/);
    const { view } = useDevicesStore.getState();
    const back = view!.devices.map((d) => ({
      ...d,
      state: 'connected' as const,
      path: '/Volumes/CARD',
      connected_since: 9,
    }));
    act(() => useDevicesStore.setState({ view: { ...view!, devices: back } }));
    expect(screen.queryByText('Ya puedes sacar la tarjeta.')).toBeNull();
    await said('Ya puedes expulsar la tarjeta.');
    expect(await button('Expulsar')).toBeEnabled();
  });

  it('an undo that broke is not a copy', async () => {
    await copy();
    await said('12 juegos copiados.');
    const view = useDeviceCopyStore.getState().view!;
    const error = { code: 'device-not-connected' };
    act(() => tell({ ...view, kind: 'undo', end: null, error }));
    await said('No se pudo terminar de deshacer.');
  });

  it('one that broke says why', async () => {
    await copy();
    await said('12 juegos copiados.');
    const view = useDeviceCopyStore.getState().view!;
    const error = { code: 'device-not-connected' };
    act(() => tell({ ...view, end: null, error }));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'El dispositivo no está conectado.',
    );
  });

  it('an undo always asks, and says what stayed', async () => {
    await copy('copy-undone-partly');
    await said('12 juegos copiados.');
    await press('Deshacer');
    // The card says which one it is: only the deleting is asked.
    expect(
      (await button('Sí, quitarlos')).closest('[role=group]'),
    ).toHaveTextContent(
      /^¿Quitar de Mi Anbernic 12 juegos y 10 carátulas\?Sí, quitarlos/,
    );
    await press('Sí, quitarlos');
    await said('Deshecho en 9 de 12 juegos.');
    expect(await panel()).toHaveTextContent('3 ya no estaban en la tarjeta.');
    // It is over: there is nothing to be done with it.
    expect(
      screen.queryByRole('button', { name: 'Darlo por terminado' }),
    ).toBeNull();
    expect(
      within(await panel()).getByRole('button', { name: 'Expulsar' }),
    ).toBeEnabled();
  });

  it('an undo says what stays whole and what in part, and does it again', async () => {
    await copy('copy-undone-in-use');
    await said('12 juegos copiados.');
    await press('Deshacer');
    await press('Sí, quitarlos');
    await said('Deshecho en 9 de 12 juegos.');
    expect(await panel()).toHaveTextContent(
      '2 se quedan enteros: un programa tiene abierto alguno de sus archivos.',
    );
    expect(await panel()).toHaveTextContent(
      '1 se queda a medias: se borró una parte de sus archivos',
    );
    await press('Volver a deshacer');
    await press('Sí, quitarlos');
    await said('Deshecho. 3 juegos ya no están en Mi Anbernic.');
  });

  it('an undo that finds nothing leaves only the card to eject', async () => {
    await copy('copy-undone-gone');
    await said('12 juegos copiados.');
    await press('Deshacer');
    await press('Sí, quitarlos');
    await said('Deshecho en 0 de 12 juegos.');
    expect(
      screen.queryByRole('button', { name: 'Darlo por terminado' }),
    ).toBeNull();
    await press('Expulsar');
    expect(
      await screen.findByText('Ya puedes sacar la tarjeta.'),
    ).toBeVisible();
  });

  it('an undo that stops is of the games that were copied', async () => {
    await open('copy-paused');
    await press('Deshacer');
    const ask = (await button('Sí, quitarlos')).closest('[role=group]')!;
    expect(ask).toHaveTextContent(
      'Vas a deshacer una copia en esta tarjeta de 64 GB.',
    );
    expect(ask).toHaveTextContent(
      '¿Es Mi Anbernic? ¿Quitar de Mi Anbernic 7 juegos y 7 carátulas?',
    );
    let stopped = false;
    const listen = useDeviceCopyStore.subscribe(({ view }) => {
      if (view?.kind === 'undo' && view.game === 3 && !stopped) {
        stopped = true;
        void useDeviceCopyStore.getState().stop();
      }
    });
    await press('Sí, quitarlos');
    await said('Paraste antes de terminar. Deshecho en 3 de 7 juegos.');
    listen();
    expect(screen.queryByRole('button', { name: 'Continuar' })).toBeNull();
    // On the screen of the device it is still an undo.
    await press('Cerrar');
    expect(
      await screen.findByText(/^Deshacer una copia se quedó a medias: 3 de 7/),
    ).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Continuar' })).toBeNull();
    await press('Terminar de deshacer');
    await press('Sí, quitarlos');
    await said('Deshecho. 4 juegos ya no están en Mi Anbernic.');
  });
});

describe('a copy that was left halfway', () => {
  it('is offered on the screen of its device', async () => {
    await open('copy-paused');
    expect(
      await screen.findByText(/Una copia se quedó a medias: 7 de 12 juegos/),
    ).toBeVisible();
    // Nothing else is copied until it is settled.
    expect(screen.queryByRole('button', { name: 'Ver y copiar' })).toBeNull();
    const resume = vi.spyOn(b, 'resumeDeviceSync');
    await press('Continuar');
    await press('Sí, es esta');
    expect(resume).toHaveBeenLastCalledWith({
      job: MOCK_COPY_JOB,
      token: '1',
      only_what_matches: false,
    });
    await said('12 juegos copiados.');
  });

  it('at its covers, it says how many are left', async () => {
    await open('copy-paused-covers');
    expect(
      await screen.findByText(/Una copia se quedó a medias: faltan 3 imágenes/),
    ).toBeVisible();
    expect(screen.queryByText(/12 de 12/)).toBeNull();
    await press('Continuar');
    await press('Sí, es esta');
    await said('12 juegos copiados.');
  });

  it('one whose list is lost is undone or closed', async () => {
    await open('copy-paused');
    const view = useDevicesStore.getState().view!;
    const devices = view.devices.map((d) => ({
      ...d,
      job: d.job && { ...d.job, done: 2, of: 0 },
    }));
    act(() => useDevicesStore.setState({ view: { ...view, devices } }));
    expect(
      await screen.findByText(/no puede continuar, porque su lista/),
    ).toBeVisible();
    expect(screen.queryByRole('button', { name: 'Continuar' })).toBeNull();
    expect(await button('Darlo por terminado')).toBeEnabled();
    expect(await button('Deshacer')).toBeEnabled();
  });

  it('can only be closed without its card', async () => {
    await open('copy-paused-offline');
    expect(await button('Continuar')).toBeDisabled();
    await press('Darlo por terminado');
    await waitFor(() =>
      expect(screen.queryByText(/se quedó a medias/)).toBeNull(),
    );
  });

  it('on another card, it always has a way out', async () => {
    await open('copy-other-card');
    await press('Continuar');
    const says = await screen.findByRole('alert');
    expect(says).toHaveTextContent('Este trabajo no se hizo en esta tarjeta');
    expect(within(says).getAllByRole('button')).toHaveLength(3);
    await press('Deshacer solo lo que sigue igual');
    await button('Sí, quitarlos');
    expect(
      within(await panel()).getByRole('heading', { level: 2 }),
    ).toHaveFocus();
    await press('Sí, quitarlos');
    await said('Deshecho.');
  });

  it('a refusal is told where it was asked', async () => {
    await open('copy-paused');
    b.closeDeviceJob = () => Promise.reject(new BackendError('job-running'));
    await press('Darlo por terminado');
    expect(await screen.findByRole('alert')).toBeVisible();
  });
});

describe('the covers of a copy', () => {
  const covers = () => screen.findByRole('region', { name: 'Carátulas' });

  it('says how many go, and why the others do not', async () => {
    await list();
    const c = await covers();
    expect(c).toHaveTextContent('También irán 10 carátulas.');
    expect(c).toHaveTextContent(
      '1 juego ya tiene carátula en la tarjeta. Se queda como está.',
    );
    expect(c).toHaveTextContent('1 juego no tiene carátula en tu biblioteca.');
  });

  it('the ones that lack go only if it is said', async () => {
    await list();
    const plan = vi.spyOn(b, 'planDeviceSync');
    const tick = await screen.findByRole('checkbox', {
      name: 'Copiar también las carátulas que faltan',
    });
    expect(tick).not.toBeChecked();
    expect(tick).toHaveAccessibleDescription(
      '5 juegos que ya estaban en la tarjeta no tienen carátula.',
    );
    await user.click(tick);
    expect(plan).toHaveBeenLastCalledWith('dev-1', true);
    await waitFor(async () =>
      expect(await covers()).toHaveTextContent('También irán 15 carátulas.'),
    );
    await user.click(screen.getByRole('checkbox', { name: /que faltan/ }));
    expect(plan).toHaveBeenLastCalledWith('dev-1', false);
  });

  it('a console that gets none says so', async () => {
    await list('copy-no-covers');
    const c = await covers();
    expect(c).toHaveTextContent(
      'Las carátulas no se copian: todavía no sabemos dónde las busca esta consola.',
    );
    expect(within(c).queryByRole('checkbox')).toBeNull();
    await press('Sí, es esta');
    await press('Copiar 12 juegos');
    await said(/^12 juegos copiados\. Ya puedes/);
  });

  it('the ones that lack can be copied alone, from the menu', async () => {
    await open('copy-only-covers');
    await press('Acciones de Mi Anbernic');
    await user.click(
      await screen.findByRole('menuitem', {
        name: 'Copiar carátulas que faltan',
      }),
    );
    expect(await panel()).toHaveTextContent(
      'No hay juegos que copiar, solo 5 carátulas.',
    );
    await press('Sí, es esta');
    await press('Copiar 5 carátulas');
    await said(/^Carátulas copiadas: 5\. Ya puedes/);
    await press('Deshacer');
    await button('Sí, quitarlas');
    expect(await panel()).toHaveTextContent(
      '¿Quitar de Mi Anbernic 5 carátulas?',
    );
    await press('Sí, quitarlas');
    await said('Carátulas quitadas: 5.');
  });

  it('a console with a list of games says that it gets lines', async () => {
    await list('copy-lists');
    const c = await covers();
    expect(c).toHaveTextContent('Coverly las añade ahí.');
    expect(c).toHaveTextContent('se guarda una copia de la lista');
    expect(c).toHaveTextContent(
      /No se puede leer la lista de juegos de .+ Se queda como está/,
    );
    expect(c).toHaveTextContent('En esta tarjeta solo están los juegos');
    expect(c).not.toHaveTextContent('se apagó sin guardar');
    // It would not be true.
    expect(await panel()).not.toHaveTextContent('ni se cambiará nada');
    expect(await panel()).toHaveTextContent('la lista de juegos de la consola');
  });

  it('a list that the console did not save is left, and it says what to do', async () => {
    await list('copy-lists-failed');
    const c = await covers();
    expect(c).toHaveTextContent(
      /se apagó sin guardar sus cambios en la lista de juegos de .+ apágala desde su menú/,
    );
    expect(c).not.toHaveTextContent('solo están los juegos');
  });

  it('a list that could not be changed is named', async () => {
    await copy('copy-lists-failed');
    const bad = await screen.findByRole('list', { name: /^Listas de juegos/ });
    expect(bad).toHaveTextContent('Game Boy Advance');
    expect(bad).toHaveTextContent('No se puede leer.');
    expect(bad).toHaveTextContent('Algo más está escribiendo en ella.');
    await press('Deshacer');
    await press('Sí, quitarlos');
    const kept = await screen.findByRole('list', {
      name: /^Listas con líneas de lo que se quitó/,
    });
    expect(kept).toHaveTextContent('La consola escribió en esas líneas.');
    expect(kept).toHaveTextContent('vuelve a deshacer');
    expect(kept).toHaveTextContent('La copia que guardamos');
    // For the one that the console did not save.
    expect(await button('Volver a deshacer')).toBeEnabled();
  });

  it('one that fails is told apart from its game', async () => {
    await copy('copy-covers-failed');
    await said(/^12 juegos copiados\. Carátulas copiadas: 8\./);
    const bad = await screen.findByRole('list', {
      name: 'Carátulas sin copiar',
    });
    expect(bad).toHaveTextContent('No se pudo leer en la biblioteca');
    expect(bad).toHaveTextContent('Ya hay otra en la tarjeta.');
    await press('Deshacer');
    await press('Sí, quitarlos');
    expect(await screen.findByText(/^1 se queda sin su juego/)).toBeVisible();
  });
});

describe('ejecting from the menu', () => {
  const eject = async () => {
    await press('Acciones de Mi Anbernic');
    await user.click(
      await screen.findByRole('menuitem', { name: 'Expulsar tarjeta' }),
    );
  };

  it('says that it can be taken out', async () => {
    await open();
    await eject();
    expect(
      await screen.findByText('Ya puedes sacar la tarjeta.'),
    ).toBeVisible();
    await press('Acciones de Mi Anbernic');
    expect(
      await screen.findByRole('menuitem', { name: 'Expulsar tarjeta' }),
    ).toHaveAttribute('aria-disabled', 'true');
  });

  it('says who is using it', async () => {
    await open('copy-in-use');
    await eject();
    expect(await screen.findByText(/^Finder está usando/)).toBeVisible();
  });

  it('says what else is on its disk', async () => {
    await open();
    b.ejectDevice = () =>
      Promise.reject(new BackendError('device-disk-stays', 'library'));
    await eject();
    expect(
      await screen.findByText(/^No se expulsa: en ese mismo disco/),
    ).toBeVisible();
  });

  it('not while it copies', async () => {
    await copy('copy-slow');
    await press('Acciones de Mi Anbernic');
    expect(
      await screen.findByRole('menuitem', { name: 'Expulsar tarjeta' }),
    ).toHaveAttribute('aria-disabled', 'true');
  });
});
