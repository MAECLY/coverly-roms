import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import App from '@/App';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, type MockBackend } from '@/ipc/mock/mockBackend';
import type { MockBringScenario } from '@/ipc/mock/mockDeviceBring';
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

const store = () => useDeviceCopyStore.getState();
const view = () => store().both!.view;
const settled = () =>
  waitFor(() => {
    expect(store().busy).toBe(false);
    expect(store().both).not.toBeNull();
  });
async function open(scenario: MockBringScenario = 'both', copies = true) {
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
  if (!copies) {
    const plan = b.planDeviceBoth.bind(b);
    b.planDeviceBoth = async (...a) => {
      const v = await plan(...a);
      return {
        ...v,
        copy: {
          ...v.copy,
          games: [],
          art: { ...v.copy.art, covers: 0, others: 0 },
        },
        question: null,
      };
    };
  }
  await user.click(
    screen.getByRole('button', { name: 'Acciones de Mi Anbernic' }),
  );
  await user.click(
    await screen.findByRole('menuitem', { name: 'Copiar y traer…' }),
  );
  await settled();
}
const button = (name: string | RegExp) => screen.findByRole('button', { name });
const press = async (name: string | RegExp) => user.click(await button(name));
const kind = (name: RegExp) =>
  within(screen.getByRole('region', { name, hidden: false }));
const KEEP = /^(Dejar el de la consola|No llevarlo más)$/;
const ONLY = /^Solo en Mi Anbernic \d/;
const same = (k: ReturnType<typeof kind>) =>
  k.getByRole('checkbox', { name: /^Hacer lo mismo con/ });
const said = (text: string | RegExp) =>
  waitFor(async () =>
    expect(
      within(
        await screen.findByRole('region', { name: /^Copiar y traer/ }),
      ).getAllByRole('status')[0],
    ).toHaveTextContent(text),
  );
const of = (name: string) =>
  view().conflicts.filter((c) => c.conflict === name);

describe('the answers', () => {
  it('start at the one that changes nothing', async () => {
    await open();
    expect(view().conflicts.length).toBeGreaterThan(5);
    for (const group of screen.getAllByRole('radiogroup')) {
      const radios = within(group).getAllByRole('radio');
      expect(radios[0]).toBeChecked();
      expect(radios[0]).toHaveAccessibleName('Nada. Decidir después');
    }
    expect(view().bring.games).toHaveLength(0);
    expect(
      screen.getByRole('region', { name: 'Se traerá a la biblioteca' }),
    ).toHaveTextContent('Nada que traer.');
    expect(
      screen.getByText(/^7 juegos tienen otra carátula en Mi Anbernic\./),
    ).toBeVisible();
  });

  it('of one, and then the same for the others', async () => {
    await open();
    const k = kind(ONLY);
    await user.click(k.getByRole('radio', { name: 'Traer a la biblioteca' }));
    await settled();
    expect(view().bring.games).toHaveLength(1);
    expect(same(k)).toHaveAccessibleName(
      `Hacer lo mismo con ${of('only-device').length - 1} más`,
    );
    await user.click(same(k));
    await settled();
    expect(view().bring.games).toHaveLength(of('only-device').length);
  });

  it.each(['before', 'after'])(
    'one with its own %s the one for all keeps it',
    async (when) => {
      await open();
      const k = kind(ONLY);
      const other = of('only-device')[1]!;
      const own = async () => {
        const see = k.queryByRole('button', { name: /^Ver/ });
        if (see) await user.click(see);
        await user.selectOptions(
          k.getByRole('combobox', { name: other.title }),
          'leave',
        );
      };
      const all = async () => {
        await user.click(same(k));
        await user.click(
          k.getByRole('radio', { name: 'Traer a la biblioteca' }),
        );
      };
      if (when === 'before') await own();
      await all();
      if (when === 'after') await own();
      await settled();
      const ids = view().bring.games.map((g) => g.id);
      expect(ids).toHaveLength(of('only-device').length - 1);
      expect(ids).not.toContain(other.id);
    },
  );

  it('are there when the list is opened again', async () => {
    await open();
    const k = kind(ONLY);
    await user.click(k.getByRole('radio', { name: 'Traer a la biblioteca' }));
    await settled();
    await press('Cancelar');
    await act(() => store().openBoth('dev-1'));
    await settled();
    expect(view().bring.games).toHaveLength(1);
    expect(
      kind(ONLY).getByRole('radio', { name: 'Traer a la biblioteca' }),
    ).toBeChecked();
  });

  it('a kept version shows the name that it will have', async () => {
    await open();
    const k = kind(/^Cambiaron en Mi Anbernic/);
    await user.click(
      k.getByRole('radio', { name: 'Guardarla también en la biblioteca' }),
    );
    await settled();
    expect(k.getByText(/^Se llamará .+ \(2\)\.\w+$/)).toBeVisible();
  });

  it('a list of other answers cannot be run', async () => {
    await open('both', false);
    const k = kind(ONLY);
    await user.click(k.getByRole('radio', { name: 'Traer a la biblioteca' }));
    await settled();
    expect(await button('Traer 1 juego')).toBeEnabled();
    vi.spyOn(b, 'planDeviceBoth').mockRejectedValue(new Error('no'));
    await user.click(same(k));
    await waitFor(() => expect(store().error).not.toBeNull());
    expect(await button('Traer 1 juego')).toBeDisabled();
  });

  it('changing and removing are for later, and are not counted', async () => {
    await open('both', false);
    const k = kind(/^Otra versión/);
    await user.click(
      k.getByRole('radio', { name: 'Cambiar por el de la biblioteca…' }),
    );
    await settled();
    expect(screen.queryByRole('button', { name: /^Traer \d/ })).toBeNull();
    const change = vi.spyOn(b, 'planDeviceChange');
    const [game] = view().conflicts.filter((c) => c.answer === 'put-back');
    await press('Cambiar 1 juego…');
    expect(change).toHaveBeenCalledWith('dev-1', [game!.id]);
    expect(
      await screen.findByRole('region', { name: /^Cambiar la versión/ }),
    ).toBeVisible();
  });
});
describe('what was answered', () => {
  const GONE = /^Fuera de tu biblioteca/;
  const answerFor = (id: string) =>
    view().conflicts.find((c) => c.id === id)?.answer;
  const run = async () => {
    if (view().question) await press('Sí, es esta');
    await press(/^Copiar \d+ y traer \d+$/);
  };
  const again = async () => {
    await act(() => store().openBoth('dev-1'));
    await settled();
  };
  const bringOne = async () => {
    await user.click(
      kind(ONLY).getByRole('radio', { name: 'Traer a la biblioteca' }),
    );
    await settled();
  };
  const removeOne = async () => {
    await user.click(
      kind(GONE).getByRole('radio', { name: 'Quitar de la consola…' }),
    );
    await settled();
  };

  it('of one game is not changed for the one of its kind', async () => {
    await open('both-changed');
    const k = kind(GONE);
    await user.click(k.getByRole('radio', { name: 'Traer a la biblioteca' }));
    await user.click(same(k));
    await settled();
    const game = of('was-in-library')[1]!;
    const see = k.queryByRole('button', { name: /^Ver/ });
    if (see) await user.click(see);
    await user.selectOptions(
      k.getByRole('combobox', { name: game.title }),
      'remove',
    );
    await settled();
    const brought = view().bring.games.length;
    await run();
    await said(/^.*No se trajo nada, porque algo cambió/);
    await press('Cerrar');
    await again();
    expect(answerFor(game.id)).toBe('remove');
    expect(view().bring.games).toHaveLength(brought);
  });

  it('for later is there until it is done', async () => {
    await open();
    await removeOne();
    await bringOne();
    await run();
    await said(/1 juego traído/);
    await press('Quitar 1 juego de Mi Anbernic…');
    await waitFor(() => expect(store().out).not.toBeNull());
    await press('Cancelar');
    await again();
    expect(answerFor(of('was-in-library')[0]!.id)).toBe('remove');
    const copied = screen.queryByRole('button', { name: /^Copiar/ });
    expect(copied).toBeNull();
    await press('Quitar 1 juego de Mi Anbernic…');
    await waitFor(() => expect(store().out).not.toBeNull());
    if (screen.queryByRole('button', { name: 'Sí, es esta' }))
      await press('Sí, es esta');
    await press('Quitar 1 juego');
    await waitFor(() => expect(store().view?.state).toBe('ended'));
    await act(async () => store().close());
    await again();
    expect(view().conflicts.filter((c) => c.answer === 'remove')).toHaveLength(
      0,
    );
  });

  it('for later waits for a job that stopped', async () => {
    await open('both-slow');
    await removeOne();
    await bringOne();
    await run();
    await waitFor(() => expect(store().view?.game).toBeGreaterThan(1));
    await press('Parar');
    await said(/porque lo paraste/);
    expect(await button('Quitar 1 juego de Mi Anbernic…')).toBeDisabled();
    await press('Darlo por terminado');
    await waitFor(() => expect(store().id).toBeNull());
    await again();
    expect(answerFor(of('was-in-library')[0]!.id)).toBe('remove');
  });

  it('keeps the yes to the card, until it is connected again', async () => {
    await open();
    await press('Sí, es esta');
    await bringOne();
    expect(screen.queryByRole('button', { name: 'Sí, es esta' })).toBeNull();
    expect(await button(/^Copiar \d+ y traer 1$/)).toBeEnabled();
    act(() => {
      const { view: now } = useDevicesStore.getState();
      useDevicesStore.setState({
        view: {
          ...now!,
          devices: now!.devices.map((d) =>
            d.id === 'dev-1' ? { ...d, connected_since: FIXTURE_NOW + 1 } : d,
          ),
        },
      });
    });
    expect(await button('Sí, es esta')).toBeVisible();
    expect(await button(/^Copiar \d+ y traer 1$/)).toBeDisabled();
  });

  it('a card that is swapped while the list comes is asked about', async () => {
    await open();
    await press('Sí, es esta');
    const plan = b.planDeviceBoth.bind(b);
    b.planDeviceBoth = async (...a) => {
      const v = await plan(...a);
      const { view: now } = useDevicesStore.getState();
      useDevicesStore.setState({
        view: {
          ...now!,
          devices: now!.devices.map((d) => ({
            ...d,
            connected_since: FIXTURE_NOW + 2,
          })),
        },
      });
      return v;
    };
    await bringOne();
    expect(await button('Sí, es esta')).toBeVisible();
  });

  it('«the same» counts only the ones that will follow', async () => {
    await open();
    const k = kind(ONLY);
    const [, ...others] = of('only-device');
    const see = k.queryByRole('button', { name: /^Ver/ });
    if (see) await user.click(see);
    for (const c of others.slice(1))
      await user.selectOptions(
        k.getByRole('combobox', { name: c.title }),
        'bring',
      );
    await user.selectOptions(
      k.getByRole('combobox', { name: others[1]!.title }),
      'leave',
    );
    await settled();
    expect(same(k)).toHaveAccessibleName('Hacer lo mismo con 1 más');
    await user.click(same(k));
    await settled();
    expect(same(k)).toHaveAccessibleName('Hacer lo mismo con 1 más');
    await user.selectOptions(
      k.getByRole('combobox', { name: others[0]!.title }),
      'bring',
    );
    await settled();
    expect(same(k)).toBeChecked();
    expect(same(k)).toBeEnabled();
  });
});
describe('running both', () => {
  async function ready(scenario?: MockBringScenario) {
    await open(scenario);
    const k = kind(ONLY);
    await user.click(k.getByRole('radio', { name: 'Traer a la biblioteca' }));
    await settled();
    if (view().question) await press('Sí, es esta');
  }
  const RUN = /^Copiar \d+ y traer 1$/;

  it('with nothing on either side, it says so', async () => {
    await open('both-nothing');
    expect(screen.getByText('Nada que copiar.')).toBeVisible();
    expect(screen.getByText('Nada que traer.')).toBeVisible();
    expect(await button('Cerrar')).toBeEnabled();
  });

  it('tells both, has an undo for each and a line for each', async () => {
    await ready();
    const copies = view().copy.games.length;
    expect(copies).toBeGreaterThan(0);
    await press(RUN);
    await said(
      new RegExp(
        `^${copies} juegos copiados\\..*1 juego traído\\. Ya puedes expulsar`,
      ),
    );
    expect(await button('Deshacer la copia')).toBeEnabled();
    expect(await button('Deshacer lo que trajiste')).toBeEnabled();
    const jobs = await b.jobHistory();
    expect(
      jobs
        .filter((j) => j.device)
        .map((j) => j.kind)
        .sort(),
    ).toEqual(['bring', 'device']);
  });

  it.each([
    ['Deshacer lo que trajiste', 'Deshacer lo que trajiste de Mi Anbernic'],
    ['Deshacer la copia', 'Copiar a Mi Anbernic'],
  ])('«%s» says what it asks about', async (undo, title) => {
    await ready();
    await press(RUN);
    await said(/1 juego traído/);
    await press(undo);
    const heading = await screen.findByRole('heading', { name: title });
    await screen.findByRole('group', { name: /^¿/ });
    expect(heading).toHaveFocus();
  });

  it('when the first one stops, the second says it did not start', async () => {
    await ready('both-slow');
    await press(RUN);
    await waitFor(() => expect(store().view?.game).toBeGreaterThan(1));
    await press('Parar');
    await said(/No se trajo nada, porque lo paraste\.$/);
    expect(
      screen.queryByRole('button', { name: 'Deshacer lo que trajiste' }),
    ).toBeNull();
  });

  it('when the second one breaks, it says so and what came', async () => {
    await ready('both-broke');
    await press(RUN);
    await said(
      /^\d+ juegos copiados\..*No se pudo seguir trayendo juegos de Mi Anbernic\. No se trajo ningún juego\.$/,
    );
  });

  it('what was to be brought is still said when it did not start', async () => {
    await ready('both-changed');
    await press(RUN);
    await said(/No se trajo nada, porque algo cambió mientras se copiaba/);
    await press('Cerrar');
    await act(() => store().openBoth('dev-1'));
    await settled();
    expect(view().bring.games).toHaveLength(1);
  });

  it('an expired list keeps the answers that count, and says it', async () => {
    await open('both-expired');
    const k = kind(ONLY);
    await user.click(same(k));
    await user.click(k.getByRole('radio', { name: 'Traer a la biblioteca' }));
    await settled();
    const before = view().bring.games.length;
    if (view().question) await press('Sí, es esta');
    await press(/^Copiar \d+ y traer \d+$/);
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Mi Anbernic cambió. Esta es la lista nueva. 1 respuesta ya no vale.',
    );
    expect(view().bring.games).toHaveLength(before - 1);
  });

  it('only answers are stored, and it is said', async () => {
    await open('both', false);
    await user.click(screen.getAllByRole('radio', { name: KEEP })[0]!);
    await settled();
    b.applyDeviceBoth = vi.fn().mockResolvedValue({ kind: 'kept' });
    await press('Guardar lo decidido');
    await said('Guardado.');
  });
});
