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
import { MOCK_OUT_JOB, type MockOutScenario } from '@/ipc/mock/mockDeviceOut';
import type { DeviceCopyEnd } from '@/ipc/types';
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

async function open(scenario: MockOutScenario = 'out') {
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
const panel = (name: string | RegExp = /^Quitar/) =>
  screen.findByRole('region', { name });
const rows = () => useDevicesStore.getState().rows!.rows;
/** One of each: the same there, only there, and one to be compared. */
const some = () =>
  (['same', 'same', 'only-device', 'unsure'] as const).map(
    (status, at) =>
      rows().filter((r) => r.status === status && !r.library_offline)[at % 2]!
        .device!.id,
  );
const store = () => useDeviceCopyStore.getState();
const said = (text: string | RegExp, name?: RegExp) =>
  waitFor(async () =>
    expect(
      within(await panel(name)).getAllByRole('status')[0],
    ).toHaveTextContent(text),
  );
async function list(scenario?: MockOutScenario, games?: string[]) {
  await open(scenario);
  await act(() => store().remove('dev-1', { games: games ?? some() }));
}
async function remove(scenario?: MockOutScenario) {
  await list(scenario);
  await press('Sí, es esta');
  await press(/^Quitar \d juegos$/);
}

describe('choosing what to remove', () => {
  const pick = async () => {
    await user.click(
      screen.getByRole('button', { name: 'Acciones de Mi Anbernic' }),
    );
    await user.click(
      await screen.findByRole('menuitem', { name: 'Quitar juegos…' }),
    );
    await screen.findByRole('heading', { name: /^Elige los juegos/ });
    await waitFor(() => expect(rows().every((r) => r.device)).toBe(true));
    // What a copy would do is not said of what goes away.
    expect(
      screen.queryByRole('columnheader', { name: 'Qué pasará' }),
    ).toBeNull();
  };

  it('only what is there is shown, also what the library does not have', async () => {
    await open();
    await pick();
    expect(
      screen.getByRole('heading', { name: /^Elige los juegos/ }),
    ).toHaveFocus();
    expect(screen.queryByRole('radio', { name: /^Solo en la bib/ })).toBeNull();
    expect(await button('Quitar…')).toBeDisabled();
    await user.click(screen.getByRole('radio', { name: /^Solo en Mi/ }));
    await waitFor(() =>
      expect(rows().every((r) => r.status === 'only-device')).toBe(true),
    );
    const boxes = await screen.findAllByRole('checkbox', { name: /^Elegir/ });
    await user.click(boxes[1]!);
    expect(screen.getByText(/^1 juego elegido, \d/)).toBeVisible();
    const plan = vi.spyOn(b, 'planDeviceRemoval');
    await press('Quitar…');
    expect(plan).toHaveBeenCalledWith('dev-1', {
      games: [rows()[0]!.device!.id],
    });
    expect(await panel()).toHaveAccessibleName('Quitar 1 juego de Mi Anbernic');
  });

  it('a whole filter goes but for the ones left out', async () => {
    await open();
    await pick();
    await user.click(
      screen.getByRole('checkbox', { name: 'Elegir todos los de este filtro' }),
    );
    const boxes = screen.getAllByRole('checkbox', { name: /^Elegir/ });
    await user.click(boxes[1]!);
    const plan = vi.spyOn(b, 'planDeviceRemoval');
    await press('Quitar…');
    expect(plan.mock.calls[0]![1]).toMatchObject({
      filter: { there: true },
      except: [rows()[0]!.device!.id],
    });
  });

  it('«Cancelar» of the list goes back to what was chosen', async () => {
    await open();
    await pick();
    await user.click(
      (await screen.findAllByRole('checkbox', { name: /^Elegir/ }))[1]!,
    );
    await press('Quitar…');
    await panel();
    await press('Cancelar');
    expect(await screen.findByText(/^1 juego elegido, /)).toBeVisible();
    await press('Cancelar');
    await waitFor(() => expect(rows().some((r) => !r.device)).toBe(true));
    expect(screen.queryByText(/^1 juego elegido/)).toBeNull();
  });

  it('the ticked ones that are there can go, and the others stay', async () => {
    await open();
    const there = rows().find((r) => r.status === 'same')!;
    const not = rows().find((r) => r.status === 'only-library')!;
    act(() =>
      useDevicesStore
        .getState()
        .tick([there.library!.id, not.library!.id], true),
    );
    const plan = vi.spyOn(b, 'planDeviceRemoval');
    await press('Quitar de Mi Anbernic…');
    expect(plan).toHaveBeenCalledWith('dev-1', { games: [there.device!.id] });
  });

  it('a whole filter that was not read whole is not removed from there', async () => {
    await open();
    act(() => useDevicesStore.getState().tickAll(true));
    expect(screen.getByText(/^Elegidos los/)).toBeVisible();
    expect(screen.queryByRole('button', { name: /^Quitar de Mi/ })).toBeNull();
  });
});

describe('the list of a removal', () => {
  it('says what goes, what is kept and what has no other copy', async () => {
    await list();
    const p = await panel();
    expect(p).toHaveAccessibleName('Quitar 4 juegos de Mi Anbernic');
    expect(p).toHaveTextContent(/Se liberan \d/);
    expect(p).toHaveTextContent(
      '2 están iguales en tu biblioteca. Puedes deshacerlo mientras sigan en ella.',
    );
    expect(p).toHaveTextContent(
      /De 1 guardamos una copia en este ordenador \(.+\)\. Puedes deshacerlo\./,
    );
    expect(p).toHaveTextContent('1 no tiene otra copia que conozcamos.');
    expect(p).toHaveTextContent(/1 se compara antes con el de tu biblioteca/);
    expect(p).toHaveTextContent(
      'Lo que Coverly no reconoce se queda en la tarjeta. Pueden ser partidas.',
    );
    // The save that stays is seen without asking.
    expect(within(p).getByText('Partida')).toBeVisible();
  });

  it('nothing goes before it is known which card it is', async () => {
    await list();
    const go = await button('Quitar 4 juegos');
    expect(go).toBeDisabled();
    expect(go).toHaveAccessibleDescription('Antes, di si es esta tarjeta.');
    expect(
      screen.getByRole('group', { name: '¿Es esta la tarjeta?' }),
    ).toHaveTextContent('Vas a quitar juegos de esta tarjeta de 64 GB.');
    const apply = vi.spyOn(b, 'applyDeviceRemoval');
    await press('Sí, es esta');
    await user.click(go);
    expect(apply).toHaveBeenCalledWith('dev-1', expect.any(String), true);
  });

  it('a folder with files that nobody knows stays, unless it is said', async () => {
    await list('out-left');
    const left = await screen.findByRole('region', { name: /^No se quitarán/ });
    expect(left).toHaveTextContent('Pueden ser tus partidas.');
    expect(left).toHaveTextContent(
      '3 archivos: PLAYER1.DAT, SLOT2.DAT y config.bak',
    );
    const before = store().out!.view.plan;
    await press('Sí, es esta');
    await user.click(
      screen.getByRole('checkbox', {
        name: 'Quitar de esas carpetas solo lo que conocemos',
      }),
    );
    await waitFor(() => expect(store().out!.view.plan).not.toBe(before));
    expect(await panel()).not.toHaveTextContent('PLAYER1.DAT');
    expect(screen.getByRole('checkbox', { checked: true })).toBeVisible();
    // The card was looked at again: the yes was of the one before.
    expect(await button(/^Quitar \d juego/)).toBeDisabled();
    await press('Sí, es esta');
    expect(await button(/^Quitar \d juego/)).toBeEnabled();
  });

  it('without room on the computer, they are not removed', async () => {
    await open('out-no-room');
    const only = rows().find((r) => r.status === 'only-device')!;
    await act(() => store().remove('dev-1', { games: [only.device!.id] }));
    expect(await panel()).toHaveTextContent(
      'Este ordenador no tiene sitio para guardar la copia.',
    );
    expect(await panel()).toHaveTextContent('No hay nada que quitar.');
    expect(screen.queryByRole('button', { name: /^Quitar \d/ })).toBeNull();
    expect(await button('Cerrar')).toBeEnabled();
  });

  it('a list that changed comes back, and nothing was removed', async () => {
    await list('out-expired');
    await press('Sí, es esta');
    await press('Quitar 4 juegos');
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Mi Anbernic cambió. Esta es la lista nueva. 1 juego ya no está en la lista.',
    );
    expect(await button('Quitar 3 juegos')).toBeDisabled();
  });
});

describe('the button that removes', () => {
  /** A card that proves itself, and is not asked about. */
  async function proven() {
    await open();
    const plan = b.planDeviceRemoval.bind(b);
    b.planDeviceRemoval = async (...a) => ({
      ...(await plan(...a)),
      question: null,
    });
    await act(() => store().remove('dev-1', { games: some() }));
    return button('Quitar 4 juegos');
  }

  it('ignores the second click of the one that opened the list', async () => {
    const go = await proven();
    const apply = vi.spyOn(b, 'applyDeviceRemoval').mockResolvedValue({
      kind: 'started',
    });
    fireEvent.click(go, { detail: 2 });
    expect(store().busy).toBe(false);
    expect(apply).not.toHaveBeenCalled();
    fireEvent.click(go, { detail: 1 });
    await waitFor(() => expect(apply).toHaveBeenCalledOnce());
  });

  it('«Cancelar» is not offered once it was sent', async () => {
    const go = await proven();
    let answer = () => {};
    vi.spyOn(b, 'applyDeviceRemoval').mockReturnValue(
      new Promise((r) => (answer = () => r({ kind: 'started' }))),
    );
    expect(await button('Cancelar')).toBeEnabled();
    await user.click(go);
    expect(await button('Cancelar')).toBeDisabled();
    await act(async () => answer());
  });
});

describe('how a removal ends', () => {
  it('says how many, what is kept and where to see it', async () => {
    await remove();
    await said('4 juegos quitados. Ya puedes expulsar la tarjeta.');
    expect(await panel()).toHaveTextContent(
      'De 2 guardamos una copia en este ordenador.',
    );
    await press('Ver lo que guardamos');
    expect(useNavStore.getState()).toMatchObject({
      screen: 'settings',
      section: 'safety',
    });
  });

  it('what could not go has its why', async () => {
    await remove('out-failed');
    await said(/^Se quitaron 1 de 4 juegos\./);
    const p = await panel();
    expect(p).toHaveTextContent('Sin quitar');
    expect(p).toHaveTextContent('Un programa lo tiene abierto.');
    expect(p).toHaveTextContent('Archivos que no se pudieron borrar');
  });

  it('it stops when it is asked to, and waits', async () => {
    await remove('out-slow');
    await said('Quitando juegos de Mi Anbernic');
    expect(screen.getByText('Quitando')).toBeVisible();
    await waitFor(() => expect(store().view!.game).toBe(3));
    await press('Parar');
    await said('Paraste antes de terminar. Se quitaron 2 de 4 juegos.');
    expect(await panel()).toHaveTextContent(
      'cada juego se queda como está ahora, y si guardamos copias, siguen en este ordenador',
    );
    await press('Continuar');
    await said(/^4 juegos quitados/);
  });

  it('a card that is pulled out waits for it', async () => {
    await remove('out-unplugged');
    await said(/^Se desconectó Mi Anbernic\. Se quitaron 2 de 4 juegos\./);
    expect(await button('Continuar')).toBeDisabled();
  });

  it('a full computer says what to do', async () => {
    await remove('out-computer-full');
    await said(/^El disco de tu ordenador está lleno\./);
    expect(await panel()).toHaveTextContent(
      'Haz sitio en el ordenador y continúa.',
    );
  });

  it('undoing asks, and puts them back', async () => {
    await remove();
    await said(/^4 juegos quitados/);
    await press('Deshacer');
    expect(
      await screen.findByRole('group', { name: '¿Deshacerlo?' }),
    ).toHaveTextContent(
      '¿Volver a poner en Mi Anbernic los 4 juegos que se quitaron?',
    );
    await press('Sí, volver a ponerlos');
    await said(
      'Deshecho. 4 juegos vuelven a estar en Mi Anbernic.',
      /^Volver a poner juegos en/,
    );
  });

  it('what does not go back has its why, and can be tried again', async () => {
    await remove('out-undone-partly');
    await said(/^4 juegos quitados/);
    await press('Deshacer');
    await press('Sí, volver a ponerlos');
    await said('Deshecho en 1 de 4 juegos.', /^Volver a poner/);
    const p = await panel(/^Volver a poner/);
    expect(p).toHaveTextContent('Tu biblioteca ya no lo tiene');
    expect(await button('Volver a deshacer')).toBeEnabled();
  });
});

describe('how an undo ends', () => {
  /** The undo of a removal, with what `end` says of it. */
  async function undone(end: Partial<DeviceCopyEnd>) {
    await remove();
    await said(/^4 juegos quitados/);
    await press('Deshacer');
    await press('Sí, volver a ponerlos');
    await said(/^Deshecho\./, /^Volver a poner/);
    act(() => {
      const view = store().view!;
      useDeviceCopyStore.setState({
        view: { ...view, end: { ...view.end!, ...end } },
      });
    });
    return panel(/^Volver a poner/);
  }

  it('a full card does not say to undo what is being undone', async () => {
    const p = await undone({ paused: { kind: 'full' }, of: 4, done: ['A'] });
    expect(p).toHaveTextContent(
      'Haz sitio en la tarjeta y termina de deshacer.',
    );
    expect(p).not.toHaveTextContent('deshaz el cambio');
  });

  it('a list that did not change is not said to keep lines', async () => {
    const p = await undone({
      lists_kept: [
        { title: 'gba', why: 'changed' },
        { title: 'snes', why: 'unsaved-list' },
      ],
    });
    expect(p).toHaveTextContent('Listas de juegos que siguen igual');
    expect(p).toHaveTextContent('Algo más está escribiendo en ella.');
    expect(p).toHaveTextContent('apágala desde su menú y vuelve a deshacer');
    expect(p).not.toHaveTextContent('líneas');
  });

  it('with only the list pending, it does not count games', async () => {
    await undone({ of: 0, done: [] });
    await said('Deshecho también en la lista de juegos.', /^Volver a poner/);
    act(() => {
      const view = store().view!;
      useDeviceCopyStore.setState({
        view: {
          ...view,
          end: {
            ...view.end!,
            lists_kept: [{ title: 'gba', why: 'unsaved-list' }],
          },
        },
      });
    });
    await said('La lista de juegos sigue igual.', /^Volver a poner/);
    const go = b.undoDeviceSync.bind(b);
    b.undoDeviceSync = async (r) => {
      const answer = await go({ ...r, job: MOCK_OUT_JOB });
      return answer.kind === 'ask'
        ? { ...answer, question: { ...answer.question, undo: 0 } }
        : answer;
    };
    await press('Volver a deshacer');
    expect(
      await screen.findByRole('group', { name: '¿Deshacerlo?' }),
    ).toHaveTextContent(
      '¿Deshacerlo en Mi Anbernic? No queda ningún juego por deshacer.',
    );
  });

  it.each([
    ['changed', false],
    ['only-copy', false],
    ['waiting', true],
    ['in-use', true],
  ] as const)('a new version that stays, %s: again %s', async (why, again) => {
    await undone({
      not_back: [
        { title: 'A', system: 'gba', why: { kind: 'new-stays', why } },
      ],
    });
    expect(
      screen.queryAllByRole('button', { name: 'Volver a deshacer' }),
    ).toHaveLength(again ? 1 : 0);
  });
});

describe('a job that was left halfway', () => {
  it('says which one it was', async () => {
    await open('out-paused');
    expect(
      await screen.findByText('Quitar juegos se quedó a medias: 2 de 5.'),
    ).toBeVisible();
    await press('Continuar');
    await press('Sí, es esta');
    await said(/^5 juegos quitados/);
  });

  it('of versions, too', async () => {
    await open('out-change-paused');
    expect(
      await screen.findByText('Cambiar versiones se quedó a medias: 2 de 5.'),
    ).toBeVisible();
    const close = vi.spyOn(b, 'closeDeviceJob');
    await press('Darlo por terminado');
    expect(close).toHaveBeenCalledWith(MOCK_OUT_JOB);
  });
});

describe('changing a version', () => {
  const change = async (
    scenario: MockOutScenario,
    status: 'other-version' | 'other-format',
  ) => {
    await open(scenario);
    const row = rows().find((r) => r.status === status && !r.library_offline)!;
    await act(() => store().change('dev-1', [row.device!.id]));
    return panel(/^Cambiar la versión/);
  };

  it('says what is there, what will be, and that the old one waits', async () => {
    const p = await change('out', 'other-version');
    expect(p).toHaveTextContent(
      'El de ahora se queda hasta que el nuevo esté entero.',
    );
    expect(p).toHaveTextContent(
      /Guardamos una copia del de ahora en este ordenador/,
    );
    expect(p).toHaveTextContent(
      'El nuevo se llama de otra forma, y la consola puede no encontrar tu partida.',
    );
    await press('Sí, es esta');
    await press('Cambiar el juego');
    await said(/^1 juego cambiado\./, /^Cambiar la versión/);
  });

  it('of another format, that the save may not be found', async () => {
    const p = await change('out-no-room', 'other-format');
    expect(p).toHaveTextContent(
      'Mientras se copia, el juego no está en la tarjeta.',
    );
    expect(p).toHaveTextContent('la consola puede no encontrar tu partida');
  });

  it('the undo goes back to the earlier one', async () => {
    await change('out', 'other-version');
    await press('Sí, es esta');
    await press('Cambiar el juego');
    await said(/^1 juego cambiado\./, /^Cambiar la versión/);
    await press('Deshacer');
    await press('Sí, volver a la de antes');
    await said(
      'Deshecho. 1 juego vuelve a su versión de antes.',
      /^Volver a la versión/,
    );
  });
});
