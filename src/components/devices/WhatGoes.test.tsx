import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import App from '@/App';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, type MockBackend } from '@/ipc/mock/mockBackend';
import type { MockDevicesScenario } from '@/ipc/mock/mockDevices';
import { resetDeviceAnswersStore } from '@/stores/deviceAnswersStore';
import { resetDeviceChoiceStore } from '@/stores/deviceChoiceStore';
import { resetDevicesStore, useDevicesStore } from '@/stores/devicesStore';
import { resetLibraryStore } from '@/stores/libraryStore';
import { resetMyLibraryStore } from '@/stores/myLibraryStore';
import { resetNavStore, useNavStore } from '@/stores/navStore';
import { stubLayout } from '@/test/layout';

let unstub: () => void;
let b: MockBackend;
const user = userEvent.setup();
const rows = () => useDevicesStore.getState().rows!;

function reset() {
  resetNavStore();
  resetDevicesStore();
  resetDeviceChoiceStore();
  resetDeviceAnswersStore();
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

async function open(
  scenario: MockDevicesScenario = 'two',
  before?: (b: MockBackend) => Promise<unknown>,
) {
  b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    storage: null,
    devices: scenario,
    library: 'two-roots',
  });
  setBackend(b);
  await before?.(b);
  useNavStore.getState().openDevice('dev-1');
  render(
    <I18nProvider locale="es">
      <App />
    </I18nProvider>,
  );
  await waitFor(() => expect(rows()).not.toBeNull());
  await user.click(screen.getByRole('button', { name: 'Qué se lleva' }));
  await screen.findByRole('heading', { name: 'Qué se lleva' });
  await tick('DLC');
}
const tick = (part: string) =>
  screen.findByRole('checkbox', { name: new RegExp(`^${part}:`) });
const button = (name: string | RegExp) => screen.getByRole('button', { name });
/** The first games of the library that are not on the device. */
const some = async (n: number) => {
  const query = {
    status: 'only-library' as const,
    todo: null,
    chosen: false,
    there: false,
    system: null,
    text: '',
    by_size: false,
    offset: 0,
    limit: n,
  };
  const { rows } = await b.deviceComparison('dev-1', query);
  return rows.map((r) => r.library!);
};

describe('what goes on a device', () => {
  it('the origin is in the accessible name', async () => {
    await open();
    const dlc = await tick('DLC');
    expect(dlc).toHaveAccessibleName('DLC: sí, lo normal en Coverly');
    await user.click(dlc);
    await waitFor(() =>
      expect(dlc).toHaveAccessibleName('DLC: no, elegido aquí'),
    );
    expect(dlc).not.toBeChecked();
    expect(await tick('Actualizaciones')).toHaveAccessibleName(
      'Actualizaciones: la última, lo normal en Coverly',
    );
  });

  it('back to the normal deletes the answer', async () => {
    await open();
    await user.click(await tick('DLC'));
    const set = vi.spyOn(b, 'setDeviceRule');
    await user.click(
      await screen.findByRole('button', { name: 'DLC: volver a lo normal' }),
    );
    expect(set).toHaveBeenCalledWith('dev-1', null, 'dlc', null);
    await waitFor(async () =>
      expect(await tick('DLC')).toHaveAccessibleName(/lo normal en Coverly$/),
    );
    expect(screen.queryByRole('button', { name: /volver a lo normal/ })).toBe(
      null,
    );
  });

  it('no click is lost while another one is being stored', async () => {
    await open('chosen');
    const real = b.setDeviceRule.bind(b);
    const go: (() => void)[] = [];
    const said: unknown[] = [];
    b.setDeviceRule = async (...args) => {
      said.push(args.slice(2));
      await new Promise<void>((done) => go.push(done));
      return real(...args);
    };
    await user.click(await tick('DLC'));
    // It is drawn at once, so that the next click says the opposite.
    expect(await tick('DLC')).not.toBeChecked();
    await user.click(await tick('Carátulas'));
    await user.click(await tick('DLC'));
    for (let i = 0; i < 3; i += 1) {
      await waitFor(() => expect(go).toHaveLength(i + 1));
      await act(async () => go[i]!());
    }
    expect(said).toEqual([
      ['dlc', 'no'],
      ['art', 'no'],
      ['dlc', 'all'],
    ]);
    await waitFor(async () =>
      expect(await tick('DLC')).toHaveAccessibleName(/lo normal en Coverly$/),
    );
    expect(await tick('DLC')).toBeChecked();
    expect(await tick('Carátulas')).not.toBeChecked();
  });

  it('the keys stay where a button was', async () => {
    await open('two', async (b) => {
      for (const g of await some(2))
        await b.setDeviceRule('dev-1', g.id, 'dlc', 'no');
    });
    await user.click(await tick('DLC'));
    await user.click(
      await screen.findByRole('button', { name: 'DLC: volver a lo normal' }),
    );
    await waitFor(() =>
      expect(screen.queryByRole('button', { name: /lo normal$/ })).toBeNull(),
    );
    expect(await tick('DLC')).toHaveFocus();
    await user.click(button('Verlos'));
    const backs = () =>
      screen.queryAllByRole('button', { name: /volver a lo/ });
    await user.click(backs()[0]!);
    await waitFor(() => expect(backs()).toHaveLength(1));
    expect(backs()[0]).toHaveFocus();
    await user.click(backs()[0]!);
    await waitFor(() => expect(backs()).toHaveLength(0));
    expect(screen.getByRole('heading', { name: 'Qué se lleva' })).toHaveFocus();
  });

  it('a double click on the way back does not leave the device', async () => {
    await open();
    await user.dblClick(button('Volver a Mi Anbernic'));
    expect(await screen.findByRole('grid')).toBeVisible();
    expect(useNavStore.getState().deviceId).toBe('dev-1');
  });

  it('changing the device leaves the exceptions and counts them', async () => {
    let title = '';
    await open('two', async (b) => {
      const [game] = await some(1);
      title = game!.title;
      await b.setDeviceRule('dev-1', game!.id, 'dlc', 'no');
    });
    expect(screen.getByText('1 juego con su propia elección')).toBeVisible();
    await user.click(await tick('DLC'));
    await waitFor(async () => expect(await tick('DLC')).not.toBeChecked());
    await user.click(await tick('DLC'));
    await waitFor(async () => expect(await tick('DLC')).toBeChecked());
    await user.click(button('Verlo'));
    const own = within(screen.getByRole('list', { name: /propia elección/ }));
    expect(own.getByText(title)).toBeVisible();
    expect(own.getByText('DLC: no')).toBeVisible();
    await user.click(
      own.getByRole('button', { name: `${title}: volver a lo de Mi Anbernic` }),
    );
    await waitFor(() =>
      expect(screen.queryByText(/con su propia elección/)).toBeNull(),
    );
  });

  it('the whole library asks first with its space', async () => {
    await open();
    const take = vi.spyOn(b, 'takeWholeLibrary');
    const then = await b.wholeLibrarySpace('dev-1');
    await user.click(screen.getByRole('radio', { name: 'Toda la biblioteca' }));
    const ask = within(await screen.findByRole('alertdialog'));
    expect(
      ask.getByText(`Hay ${then.games} juegos con algo por copiar.`),
    ).toBeVisible();
    expect(ask.getByRole('img', { name: /por copiar, de/ })).toBeVisible();
    expect(take).not.toHaveBeenCalled();
    await user.click(ask.getByRole('button', { name: 'Cancelar' }));
    expect(take).not.toHaveBeenCalled();
    expect(
      screen.getByRole('radio', { name: 'Solo lo que elija' }),
    ).toBeChecked();

    await user.click(screen.getByRole('radio', { name: 'Toda la biblioteca' }));
    await user.click(
      await screen.findByRole('button', { name: 'Llevar toda la biblioteca' }),
    );
    await waitFor(() => expect(rows().space.games).toBe(then.games));
    expect(
      screen.getByRole('radio', { name: 'Toda la biblioteca' }),
    ).toBeChecked();
    // The other way there is nothing to be asked.
    await user.click(screen.getByRole('radio', { name: 'Solo lo que elija' }));
    await waitFor(() => expect(rows().space.games).toBe(0));
  });

  it('a dash gives its reason, without having to point at it', async () => {
    // This one keeps the covers in a place that is not known.
    await open('two');
    expect(screen.queryByRole('checkbox', { name: /^Carátulas/ })).toBeNull();
    expect(
      screen.getByText(/todavía no sabemos dónde las guarda esta consola/),
    ).toBeVisible();
  });

  it('saves cannot be chosen', async () => {
    await open();
    expect(screen.queryByRole('checkbox', { name: /^Partidas/ })).toBeNull();
    expect(screen.getByText('Llegará con las partidas.')).toBeVisible();
  });

  it('what is not copied yet says so', async () => {
    await open();
    expect(
      screen.getByText(
        'Coverly guarda lo que digas aquí, pero todavía no copia ni cuenta los trucos ni los extras. Los mods se eligen uno a uno en la ficha de cada juego.',
      ),
    ).toBeVisible();
    await user.click(button('Extras'));
    await user.click(await tick('Manuales'));
    await waitFor(async () =>
      expect(await tick('Manuales')).toHaveAccessibleName(
        'Manuales: sí, elegido aquí',
      ),
    );
  });

  it('a system without an emulator can be told', async () => {
    await open('chosen');
    const update = vi.spyOn(b, 'updateDevice');
    const which = screen.getByRole('combobox', { name: /^Emulador de/ });
    expect(screen.getByText(/^3 juegos/)).toBeVisible();
    await user.selectOptions(which, 'Eden');
    expect(update).toHaveBeenCalledWith('dev-1', {
      systems: [
        { system_id: 'switch', accepted: null, emulator: 'eden', folder: null },
      ],
    });
    await waitFor(() => expect(screen.queryByText(/^3 juegos/)).toBeNull());
    expect(which).toHaveValue('eden');
  });

  it('the collections are chosen together', async () => {
    await open();
    await user.click(button('Cambiar…'));
    const ask = within(await screen.findByRole('dialog'));
    await user.click(
      await ask.findByRole('checkbox', { name: 'Para la Anbernic' }),
    );
    // Hidden ones never go by themselves.
    expect(ask.queryByRole('checkbox', { name: 'Ocultos' })).toBeNull();
    const follow = vi.spyOn(b, 'followDeviceCollections');
    await user.click(ask.getByRole('button', { name: 'Guardar' }));
    expect(follow).toHaveBeenCalledWith('dev-1', ['c-anbernic']);
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(await screen.findByText('Para la Anbernic')).toBeVisible();
    await waitFor(() => expect(rows().space.games).toBeGreaterThan(0));
  });

  it('goes back to the table, and an error is said', async () => {
    await open();
    b.setDeviceRule = () =>
      Promise.reject(Object.assign(new Error('x'), { code: 'db-busy' }));
    await user.click(await tick('DLC'));
    expect(await screen.findByRole('alert')).toBeVisible();
    expect(await tick('DLC')).toBeChecked();
    await user.click(button('Volver a Mi Anbernic'));
    expect(await screen.findByRole('grid')).toBeVisible();
  });

  describe('by system', () => {
    const cell = (name: string | RegExp) =>
      screen.findByRole('checkbox', { name });

    it('a cell says where its value comes from, and goes back', async () => {
      await open('chosen');
      const dlc = await cell(
        'DLC en Game Boy Advance: sí, como en Mi Anbernic',
      );
      await user.click(dlc);
      await waitFor(() =>
        expect(dlc).toHaveAccessibleName(
          'DLC en Game Boy Advance: no, elegido aquí',
        ),
      );
      expect(dlc).not.toBeChecked();
      // The keys stay on the cell when the way back goes.
      await user.click(button('Volver a lo de Mi Anbernic'));
      await waitFor(() =>
        expect(dlc).toHaveAccessibleName(
          'DLC en Game Boy Advance: sí, como en Mi Anbernic',
        ),
      );
      expect(dlc).toHaveFocus();
      expect(
        screen.queryByRole('button', { name: 'Volver a lo de Mi Anbernic' }),
      ).toBeNull();
    });

    it('a system follows the device until it says something', async () => {
      await open('chosen');
      await user.click(await cell(/^DLC en Super Nintendo/));
      await user.click(await tick('DLC'));
      expect(
        await cell('DLC en Game Boy Advance: no, como en Mi Anbernic'),
      ).not.toBeChecked();
      await user.click(await tick('DLC'));
      expect(
        await cell('DLC en Game Boy Advance: sí, como en Mi Anbernic'),
      ).toBeChecked();
      expect(
        await cell('DLC en Super Nintendo: no, elegido aquí'),
      ).not.toBeChecked();
    });

    it('a system that does not go takes no space', async () => {
      await open('two');
      await user.click(
        screen.getByRole('radio', { name: 'Toda la biblioteca' }),
      );
      await user.click(
        await screen.findByRole('button', {
          name: 'Llevar toda la biblioteca',
        }),
      );
      const row = await screen.findByRole('row', { name: /^Game Boy Advance/ });
      await waitFor(() => expect(row).toHaveTextContent(/[MG]B/));
      await user.click(
        await cell('Juegos de Game Boy Advance: van, como en Mi Anbernic.'),
      );
      await waitFor(() => expect(row).not.toHaveTextContent(/[MG]B/));
      expect(
        screen.getByText(/no van, elegido aquí. Solo irán los que elijas/),
      ).toBeVisible();
      expect(
        screen.getByText('1 sistema con su propia elección'),
      ).toBeVisible();
      await user.click(button('Verlo'));
      const own = within(screen.getByRole('list', { name: /propia elección/ }));
      expect(own.getByText('No se lleva')).toBeVisible();
      await user.click(
        own.getByRole('button', { name: /^Game Boy Advance: volver/ }),
      );
      await waitFor(() => expect(row).toHaveTextContent(/[MG]B/));
    });

    it('with only what I choose, a system does not say that all go', async () => {
      await open('chosen');
      expect(
        await cell(
          'Juegos de Game Boy Advance: van los que elijas, como en Mi Anbernic.',
        ),
      ).toBeChecked();
    });

    it('one stop for Tab, and the arrows go through the cells', async () => {
      await open('chosen');
      const grid = screen.getByRole('grid');
      expect(grid.querySelectorAll('[tabindex="0"]')).toHaveLength(1);
      act(() => within(grid).getAllByRole('checkbox')[0]!.focus());
      await user.keyboard('{ArrowRight}');
      expect(await tick('DLC')).toHaveFocus();
      await user.keyboard('{ArrowDown}');
      const at = document.activeElement!.getAttribute('aria-label');
      expect(at).toMatch(/^DLC en/);
      await user.keyboard('{Home}');
      expect(document.activeElement).toHaveAccessibleName(/^Juegos de/);
      expect(grid.querySelectorAll('[tabindex="0"]')).toHaveLength(1);
    });

    it('two answers in a row are both kept', async () => {
      await open('chosen');
      const dlc = await cell(/^DLC en Game Boy Advance/);
      await user.dblClick(dlc);
      await waitFor(async () =>
        expect(
          (await b.deviceAnswers('dev-1')).systems.flatMap((s) => s.own),
        ).toEqual([]),
      );
      expect(dlc).toHaveAccessibleName(
        'DLC en Game Boy Advance: sí, como en Mi Anbernic',
      );
    });
  });
});
