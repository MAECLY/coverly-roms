import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import App from '@/App';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, type MockBackend } from '@/ipc/mock/mockBackend';
import type { MockDevicesScenario } from '@/ipc/mock/mockDevices';
import type { DeviceDraft } from '@/ipc/types';
import {
  resetDeviceChoiceStore,
  useDeviceChoiceStore,
} from '@/stores/deviceChoiceStore';
import { resetDevicesStore, useDevicesStore } from '@/stores/devicesStore';
import { resetLibraryStore } from '@/stores/libraryStore';
import { resetMyLibraryStore } from '@/stores/myLibraryStore';
import { resetNavStore, useNavStore } from '@/stores/navStore';
import { stubLayout } from '@/test/layout';

let unstub: () => void;
let b: MockBackend;
let drafts: DeviceDraft[];
const user = userEvent.setup();
const devices = useDevicesStore.getState;

function reset() {
  resetNavStore();
  resetDevicesStore();
  resetDeviceChoiceStore();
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

async function open(scenario: MockDevicesScenario = 'two') {
  b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    storage: null,
    devices: scenario,
  });
  drafts = [];
  const take = b.takeDeviceDraft.bind(b);
  b.takeDeviceDraft = (id, draft) => {
    drafts.push(draft);
    return take(id, draft);
  };
  setBackend(b);
  useNavStore.getState().openDevice('dev-1');
  render(
    <I18nProvider locale="es">
      <App />
    </I18nProvider>,
  );
  await waitFor(() => expect(devices().rows).not.toBeNull());
}

/** The games of the library that are not there: the first `n`, or all. */
async function takeOnly(n?: number) {
  await act(() => devices().setQuery({ status: 'only-library' }));
  act(() => {
    if (n === undefined) devices().tickAll(true);
    else {
      const ids = devices().rows!.rows.slice(0, n);
      devices().tick(
        ids.map((r) => r.library!.id),
        true,
      );
    }
  });
  await user.click(await screen.findByRole('button', { name: /^Llevar \d/ }));
}
const panel = async () =>
  within(await screen.findByRole('region', { name: /^Llevar|^A \d|^Qué va/ }));
const table = async () =>
  screen.findByRole('treegrid', { name: 'Uno por uno' });
const rowsOf = async () =>
  within(await table())
    .getAllByRole('row')
    .filter((r) => r.getAttribute('aria-level') === '1');
const forAll = (part: string) =>
  within(screen.getByRole('group', { name: 'Para todos' })).getByRole(
    'checkbox',
    { name: new RegExp(`^${part}`) },
  );
const add = () => screen.getByRole('button', { name: 'Añadir a la copia' });

describe('the panel of what goes with each game', () => {
  it('thirty_eight_games_in_three_clicks', async () => {
    await open();
    // The second click; the first ticked them.
    await takeOnly(38);
    expect(
      await screen.findByRole('heading', { name: 'Llevar 38 juegos' }),
    ).toBeVisible();
    // It takes the place of the table, and shows what there is to decide.
    expect(screen.queryByRole('grid')).toBeNull();
    expect(
      screen.getByRole('radio', { name: /^Con actualización o DLC/ }),
    ).toBeChecked();
    await user.click(add());
    expect(
      await screen.findByText(/^38 juegos se copiarán a Mi Anbernic\./),
    ).toBeVisible();
    expect(drafts).toEqual([
      { games: expect.any(Array), all: [], own: [], next: false, keep: false },
    ]);
    expect(await screen.findByRole('grid')).toBeVisible();
  });

  it('it does not open when no game has an update or a DLC', async () => {
    await open();
    await act(() => devices().setQuery({ status: 'only-library' }));
    const bare = devices().rows!.rows.find(
      (r) => r.brings.updates + r.brings.dlc === 0 && r.stays.length === 0,
    )!;
    act(() => devices().tick([bare.library!.id], true));
    await user.click(await screen.findByRole('button', { name: /^Llevar 1/ }));
    expect(
      await screen.findByText(/^1 juego se copiará a Mi Anbernic\./),
    ).toBeVisible();
    expect(drafts).toEqual([]);
  });

  it('a_half_tick_is_said_with_words', async () => {
    await open();
    await takeOnly(1);
    const dlc = await waitFor(() => forAll('DLC'));
    expect(dlc).toHaveAccessibleName('DLC, 2 de 2 elegidos');
    expect(dlc).toBeChecked();
    const row = (await rowsOf()).find((r) =>
      /DLC: 2 de 2/.test(r.textContent!),
    )!;
    await user.click(within(row).getByRole('button', { name: /^Qué va con/ }));
    await user.click(
      within(await table()).getByRole('checkbox', { name: /^DLC: Soundtrack/ }),
    );
    expect(forAll('DLC')).toHaveAccessibleName('DLC, 1 de 2 elegidos');
    expect(forAll('DLC')).toBePartiallyChecked();
    expect(screen.getByText('1 juego con su propia elección')).toBeVisible();
    await user.click(
      screen.getByRole('button', { name: 'Aplicar lo de todos también a ese' }),
    );
    expect(forAll('DLC')).toBeChecked();
  });

  it('the bar shows the draft and cancel_changes_nothing', async () => {
    await open();
    const space = vi.spyOn(b, 'deviceDraftSpace');
    await takeOnly(6);
    await panel();
    await waitFor(() =>
      expect(screen.getByText('Quedarán libres')).toBeVisible(),
    );
    await user.click(forAll('DLC'));
    await waitFor(() =>
      expect(space.mock.lastCall![1].all).toEqual([['dlc', 'no']]),
    );
    await user.click(screen.getByRole('button', { name: 'Cancelar' }));
    expect(await screen.findByRole('grid')).toBeVisible();
    expect(drafts).toEqual([]);
    // They are still ticked, to try again.
    expect(devices().ticks.ids.size).toBe(6);
    expect(devices().rows!.space.games).toBe(0);
  });

  it('for the next ones it says which systems do not change', async () => {
    await open();
    for (const { system_id } of (await b.deviceAnswers('dev-1')).systems)
      await b.setDeviceSystemRule('dev-1', system_id, 'dlc', 'no');
    await takeOnly(6);
    await panel();
    await user.click(forAll('DLC'));
    // Now they go, as the device says: nothing to use for the next ones.
    expect(screen.queryByText(/^Desde ahora/)).toBeNull();
    await user.click(forAll('DLC'));
    expect(
      screen.getByText(/No cambia en los sistemas con su propia elección\./),
    ).toBeVisible();
  });

  it('for the next ones it says what will change, and starts off', async () => {
    await open();
    await takeOnly(6);
    await panel();
    const next = () =>
      screen.queryByRole('checkbox', {
        name: /^Usarlo también para los demás/,
      });
    // While nothing differs there is nothing to use.
    expect(next()).toBeNull();
    await user.click(forAll('DLC'));
    expect(next()).not.toBeChecked();
    expect(
      screen.getByText(
        /^Desde ahora, en Mi Anbernic: los DLC no van salvo que lo digas\. /,
      ),
    ).toBeVisible();
    await user.click(next()!);
    await user.click(add());
    await waitFor(() => expect(drafts).toHaveLength(1));
    expect(drafts[0]).toMatchObject({ all: [['dlc', 'no']], next: true });
  });

  it('it says how many of the ones that go already change too', async () => {
    await open();
    await takeOnly(20);
    await user.click(add());
    await screen.findByText(/^20 juegos se copiarán/);
    const rows = devices().rows!.rows;
    const having = rows.filter((r) => r.goes === 'picked' && r.brings.dlc > 0);
    await act(() => devices().setQuery({ status: 'only-library' }));
    const more = devices().rows!.rows.filter((r) => r.goes === 'no');
    act(() => devices().tick([more[0]!.library!.id], true));
    await user.click(await screen.findByRole('button', { name: /^Llevar 1/ }));
    await panel();
    await user.click(forAll('DLC'));
    expect(
      await screen.findByText(
        new RegExp(
          `También cambian ${having.length} juegos que ya van y no tienen su propia elección\\.$`,
        ),
      ),
    ).toBeVisible();
  });

  it('one with an answer of before is stored as it is shown', async () => {
    await open();
    await act(() => devices().setQuery({ status: 'only-library' }));
    const rows = devices().rows!.rows.slice(0, 38);
    const id = rows.find((r) => r.brings.dlc > 1)!.library!.id;
    await b.setDeviceRule('dev-1', id, 'art', 'no');
    await takeOnly(38);
    await panel();
    await user.click(forAll('DLC'));
    expect(forAll('DLC')).toBePartiallyChecked();
    await user.click(add());
    // Said at the end, as the core does.
    expect(
      await screen.findByText(/1 sigue con su propia elección/),
    ).toBeVisible();
    const kept = devices().rows!.rows.find((r) => r.library?.id === id)!;
    expect(kept.brings.dlc).toBe(2);
  });

  it('the keys stay on the page when a button goes', async () => {
    await open();
    await takeOnly(1);
    const heading = await screen.findByRole('heading', {
      name: 'Llevar 1 juego',
    });
    const row = (await rowsOf())[0]!;
    await user.click(within(row).getByRole('button', { name: /^Qué va con/ }));
    await user.click(
      within(await table()).getByRole('checkbox', { name: /^DLC: Soundtrack/ }),
    );
    await user.click(screen.getByRole('button', { name: 'Verlo' }));
    await user.click(
      screen.getByRole('button', { name: 'Aplicar lo de todos también a ese' }),
    );
    expect(heading).toHaveFocus();
    // «Con su propia elección» has nobody left: every game is shown.
    expect(screen.queryByText('Ningún juego coincide.')).toBeNull();
    expect(await rowsOf()).toHaveLength(1);
    await user.click(screen.getByRole('button', { name: 'Cancelar' }));
    expect(await screen.findByRole('grid')).toHaveFocus();
    await user.click(await screen.findByRole('button', { name: /^Llevar 1/ }));
    await panel();
    await user.click(add());
    await waitFor(() => expect(screen.getByRole('grid')).toHaveFocus());
  });

  it('a game ticked while the panel is asked for stays ticked', async () => {
    await open();
    await act(() => devices().setQuery({ status: 'only-library' }));
    const ids = devices().rows!.rows.map((r) => r.library!.id);
    const bare = devices().rows!.rows.find(
      (r) => r.brings.updates + r.brings.dlc + r.stays.length === 0,
    )!.library!.id;
    const other = ids.find((i) => i !== bare && i !== ids[0])!;
    const real = b.deviceChoice.bind(b);
    let go = () => {};
    b.deviceChoice = async (id, of) => {
      await new Promise<void>((done) => (go = done));
      return real(id, of);
    };
    const pick = vi.spyOn(b, 'pickDeviceGames');
    // With nothing to choose of it, and with the panel.
    for (const first of [bare, ids[0]!]) {
      act(() => {
        devices().tickAll(false);
        devices().tick([first], true);
      });
      await user.click(
        await screen.findByRole('button', { name: /^Llevar 1/ }),
      );
      act(() => devices().tick([other], true));
      await act(async () => go());
      if (first === bare)
        await waitFor(() =>
          expect(pick).toHaveBeenCalledWith('dev-1', {
            games: [bare],
            take: true,
          }),
        );
      else {
        await screen.findByRole('heading', { name: 'Llevar 1 juego' });
        await user.click(add());
        await waitFor(() => expect(drafts).toHaveLength(1));
        expect(drafts[0]!.games).toEqual([first]);
      }
      await waitFor(() => expect([...devices().ticks.ids]).toEqual([other]));
    }
  });

  it('it is not opened for a device that was left', async () => {
    await open();
    const real = b.deviceComparison.bind(b);
    let go = () => {};
    b.deviceComparison = async (id, query) => {
      await new Promise<void>((done) => (go = done));
      return real(id, query);
    };
    const ask = vi.spyOn(b, 'deviceChoice');
    await user.click(
      await screen.findByRole('button', { name: 'Elegir qué añadir' }),
    );
    act(() => useNavStore.getState().closeDevice());
    await act(async () => go());
    expect(ask).not.toHaveBeenCalled();
    expect(useDeviceChoiceStore.getState().panel).toBeNull();
  });

  it('when the table fails there is a reason and a way out', async () => {
    await open();
    await takeOnly(4);
    await panel();
    b.deviceComparison = () =>
      Promise.reject(Object.assign(new Error('x'), { code: 'db-busy' }));
    act(() => useDevicesStore.setState({ rows: null }));
    await act(() => devices().refresh());
    expect(await screen.findByRole('alert')).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Cancelar' }));
    expect(useDeviceChoiceStore.getState().panel).toBeNull();
  });

  it('what was there already starts with nothing ticked', async () => {
    await open();
    await user.click(
      await screen.findByRole('button', { name: 'Elegir qué añadir' }),
    );
    const n = devices().rows!.lacking;
    expect(
      await screen.findByRole('heading', {
        name: `A ${n} juegos les falta algo`,
      }),
    ).toBeVisible();
    for (const r of await rowsOf())
      expect(within(r).getByRole('checkbox')).not.toBeChecked();
    expect(add()).toBeDisabled();
    expect(forAll('DLC')).not.toBeChecked();
    await user.click(forAll('DLC'));
    expect(add()).toBeEnabled();
    // Its cover is not offered: a game that is there gets none.
    expect(
      within(screen.getByRole('group', { name: 'Para todos' })).queryByText(
        'Carátula',
      ),
    ).toBeNull();
  });

  it('a game that is left out says so', async () => {
    await open();
    await takeOnly(4);
    const [first] = await rowsOf();
    await user.click(within(first!).getByRole('checkbox'));
    expect(first).toHaveTextContent('No se llevará');
    expect(
      screen.getByRole('heading', { name: 'Llevar 3 juegos' }),
    ).toBeVisible();
  });

  it('arrows_space_shift_and_right_left', async () => {
    await open();
    await takeOnly(12);
    const tree = await table();
    act(() => tree.focus());
    const active = () =>
      document.getElementById(tree.getAttribute('aria-activedescendant')!)!;
    const first = active();
    expect(first).toHaveAttribute('aria-level', '1');
    await user.keyboard('{ArrowRight}');
    expect(first).toHaveAttribute('aria-expanded', 'true');
    await user.keyboard('{ArrowDown}');
    expect(active()).toHaveAttribute('aria-level', '2');
    await user.keyboard(' ');
    expect(within(active()).getByRole('checkbox')).not.toBeChecked();
    // Left goes to its game, and then closes it.
    await user.keyboard('{ArrowLeft}');
    expect(active()).toBe(first);
    await user.keyboard('{ArrowLeft}');
    expect(first).toHaveAttribute('aria-expanded', 'false');
    // Space leaves it out; with Shift, the same for a range.
    await user.keyboard(' ');
    expect(useDeviceChoiceStore.getState().panel!.left.size).toBe(1);
    await user.keyboard('{Shift>}{ArrowDown}{ArrowDown}{/Shift}');
    expect(useDeviceChoiceStore.getState().panel!.left.size).toBe(3);
  });

  it('four_thousand_games_are_a_virtual_list', async () => {
    await open('12000');
    await takeOnly();
    await screen.findByRole('heading', { name: 'Llevar 4000 juegos' });
    await user.click(screen.getByRole('radio', { name: /^Todos/ }));
    expect((await rowsOf()).length).toBeLessThan(60);
    expect(await table()).toHaveAttribute('aria-rowcount', '4000');
  });

  it('a search finds one, and says when there is none', async () => {
    await open();
    await takeOnly(30);
    const box = within(await panel().then(() => document.body)).getByRole(
      'searchbox',
      { name: 'Buscar un juego' },
    );
    await user.type(box, 'zzzz');
    expect(await screen.findByText('Ningún juego coincide.')).toBeVisible();
  });

  it('why the covers do not go is said with a dash', async () => {
    await open();
    await takeOnly(4);
    await panel();
    const group = within(screen.getByRole('group', { name: 'Para todos' }));
    expect(group.queryByRole('checkbox', { name: /^Carátula/ })).toBeNull();
    expect(
      group.getByText(/^Carátulas: todavía no sabemos dónde/),
    ).toBeVisible();
  });
});
