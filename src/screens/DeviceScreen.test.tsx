import {
  act,
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import App from '@/App';
import { translate, type TranslateVars } from '@/i18n/core';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, type MockBackend } from '@/ipc/mock/mockBackend';
import type { MockDevicesScenario } from '@/ipc/mock/mockDevices';
import type { DeviceRow, DeviceRows, DevicesView } from '@/ipc/types';
import { resetDevicesStore, useDevicesStore } from '@/stores/devicesStore';
import { takenText, tickCount } from '@/lib/deviceChoice';
import { resetLibraryStore } from '@/stores/libraryStore';
import { resetMyLibraryStore } from '@/stores/myLibraryStore';
import { resetNavStore, useNavStore } from '@/stores/navStore';
import { stubLayout } from '@/test/layout';

let unstub: () => void;
let b: MockBackend;

function reset() {
  resetNavStore();
  resetDevicesStore();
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
  devices: MockDevicesScenario = 'two',
  { view = (v: DevicesView) => v, rows = (r: DeviceRows) => r } = {},
) {
  b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    storage: null,
    devices,
  });
  const list = b.listDevices.bind(b);
  b.listDevices = async () => view(await list());
  const table = b.deviceComparison.bind(b);
  b.deviceComparison = async (...a) => rows(await table(...a));
  setBackend(b);
  useNavStore.getState().openDevice('dev-1');
  render(
    <I18nProvider locale="es">
      <App />
    </I18nProvider>,
  );
  await waitFor(() => expect(useDevicesStore.getState().rows).not.toBeNull());
}
const grid = () =>
  screen.findByRole('grid', {
    name: 'Comparación de Mi Anbernic con la biblioteca',
  });
const button = (name: string | RegExp) => screen.getByRole('button', { name });

/** One row only, with what it says. */
const only =
  (over: Partial<DeviceRow>, like: (r: DeviceRow) => boolean) =>
  (r: DeviceRows): DeviceRows => {
    const row = { ...r.rows.find(like)!, ...over };
    return { ...r, rows: [row], total: 1, counts: { [row.status]: 1 } };
  };
const same = (r: DeviceRow) => r.status === 'same';
async function openRow() {
  const table = await grid();
  await userEvent.click(
    within(table).getByRole('button', { name: /^Detalles/ }),
  );
  return within(table);
}

it('a game whose system does not go says so', async () => {
  await open('two', {
    rows: only(
      { goes: 'system-no', will: 'nothing', system_id: 'gba' },
      (r) => r.status === 'only-library',
    ),
  });
  const table = await openRow();
  expect(table.getByText('Nada: su sistema no se lleva')).toBeVisible();
  expect(
    table.getByText(
      /dijiste que los juegos de (Game Boy Advance|gba) no van\.$/,
    ),
  ).toBeVisible();
});

it('a «no» to a game whose system does not go is told', async () => {
  await open('two');
  await b.takeWholeLibrary('dev-1', true);
  const { rows } = await b.deviceComparison('dev-1', {
    status: 'only-library',
    todo: null,
    chosen: false,
    there: false,
    system: null,
    text: '',
    by_size: false,
    offset: 0,
    limit: 50,
  });
  const row = rows.find((r) => r.goes === 'everything')!;
  await b.setDeviceSystemGoes('dev-1', row.system_id, false);
  const games = [row.library!.id];
  const no = () => b.pickDeviceGames('dev-1', { games, take: false });
  const told = await no();
  expect(told).toMatchObject({ games: 0, refused: 1 });
  expect(await no()).toMatchObject({ games: 0, refused: 0 });
  const t = (key: string, vars?: TranslateVars) => translate('es', key, vars);
  expect(takenText(t, { ...told, take: false }, 'Mi Anbernic', 'es')).toBe(
    '1 juego no iba por su sistema. Ahora tampoco irá si su sistema vuelve a ir.',
  );
});

describe('the filters', () => {
  it('show their counts, and «Solo en la biblioteca» is in sight', async () => {
    await open();
    const filters = within(
      await screen.findByRole('radiogroup', { name: 'Mostrar' }),
    );
    const counts = useDevicesStore.getState().rows!.counts;
    for (const [name, status] of [
      ['Solo en la biblioteca', 'only-library'],
      ['Solo en Mi Anbernic', 'only-device'],
      ['Al día', 'same'],
      ['Otra versión', 'other-version'],
    ] as const)
      expect(
        filters.getByRole('radio', { name: `${name} ${counts[status]}` }),
      ).toBeInTheDocument();
    await userEvent.click(filters.getByRole('radio', { name: /^Al día/ }));
    await waitFor(() =>
      expect(useDevicesStore.getState().rows!.total).toBe(counts.same),
    );
  });

  it('the others are under «Más»', async () => {
    await open();
    await userEvent.click(await screen.findByRole('button', { name: 'Más' }));
    for (const name of [
      /^Otro formato \d/,
      /^Puede ser el mismo \d/,
      /^Parece incompleto \d/,
      /^Sin comprobar \d/,
    ])
      expect(
        await screen.findByRole('menuitemradio', { name }),
      ).toBeInTheDocument();
    await userEvent.click(
      screen.getByRole('menuitemradio', { name: /^Parece incompleto/ }),
    );
    await waitFor(() =>
      expect(useDevicesStore.getState().query.status).toBe('incomplete'),
    );
    const table = within(await grid());
    for (const row of (await table.findAllByRole('row')).slice(1))
      expect(row).toHaveAccessibleName(/Parece incompleto en Mi Anbernic$/);
  });

  it('with nothing that matches they can be taken off', async () => {
    await open();
    await userEvent.type(
      await screen.findByRole('searchbox', { name: 'Buscar un juego' }),
      'zzzz',
    );
    expect(await screen.findByText('Ningún juego coincide')).toBeVisible();
    await userEvent.click(button('Quitar filtros'));
    expect(await grid()).toBeInTheDocument();
    expect(screen.getByRole('searchbox')).toHaveValue('');
  });

  it('nothing on the screen copies', async () => {
    await open('chosen');
    await grid();
    // «Copiar y traer…» only opens its list.
    expect(
      screen.queryByRole('button', {
        name: /^(Copiar(?! y traer…$)|Sincronizar)/,
      }),
    ).toBeNull();
  });
});

describe('what it says of the device', () => {
  it('«Comparar ahora» reads and then says when it was compared', async () => {
    await open('two', {
      view: (v) => ({
        ...v,
        devices: v.devices.map((d) => ({
          ...d,
          last_read_at: Math.floor(Date.now() / 1000) - 60,
          connected_since: d.path ? 1 : null,
        })),
      }),
    });
    const read = vi.spyOn(b, 'readDevice');
    await userEvent.click(button('Comparar ahora'));
    expect(read).toHaveBeenCalledWith('dev-1', false);
    await waitFor(() =>
      expect(useDevicesStore.getState().view!.devices[0]!.state).toBe(
        'connected',
      ),
    );
    expect(await screen.findByText(/^Comparado /)).toBeInTheDocument();
  });

  it('while it reads there is a line with how far, and it can stop', async () => {
    await open();
    const stop = vi.spyOn(b, 'stopDeviceRead');
    act(() =>
      useDevicesStore.setState({
        reading: {
          'dev-1': {
            id: 'dev-1',
            step: 'games',
            system: 'snes',
            done: 2,
            total: 14,
          },
        },
      }),
    );
    expect(
      screen.getByText(/^Leyendo .+, 3 de 14 sistemas$/),
    ).toBeInTheDocument();
    expect(await grid()).toBeInTheDocument();
    expect(button('Comparar ahora')).toBeDisabled();
    await userEvent.click(button('Parar'));
    expect(stop).toHaveBeenCalledWith('dev-1');
  });

  it('a read that was already going can be stopped before it says more', async () => {
    await open('two', {
      view: (v) => ({
        ...v,
        devices: v.devices.map((d) =>
          d.id === 'dev-1' ? { ...d, state: 'reading' as const } : d,
        ),
      }),
    });
    expect(
      await screen.findByText('Mirando qué hay en la tarjeta'),
    ).toBeInTheDocument();
    expect(button('Parar')).toBeEnabled();
  });

  it('not connected: what it had, with its date, and no button to compare', async () => {
    await open('offline');
    expect(
      await screen.findByText(/^Esto es lo que había el \d+ \w+ \d{4}\.$/),
    ).toBeInTheDocument();
    expect(screen.getByText('Sin conectar')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Comparar ahora' })).toBeNull();
    await userEvent.click(screen.getByRole('radio', { name: /^Al día/ }));
    const table = within(await grid());
    expect(
      (
        await table.findAllByRole('row', {
          name: /, Igual que en la última lectura$/,
        })
      ).length,
    ).toBeGreaterThan(0);
  });

  it('everything is up to date', async () => {
    await open('up-to-date');
    expect(
      await screen.findByText('Mi Anbernic está al día.'),
    ).toBeInTheDocument();
    expect(screen.getByText('320 juegos')).toBeInTheDocument();
  });

  it('a card with no games', async () => {
    await open('empty');
    expect(
      await screen.findByText('Mi Anbernic no tiene juegos todavía.'),
    ).toBeInTheDocument();
  });

  it('a library with no games', async () => {
    await open('two', {
      rows: only({}, (r) => r.status === 'only-device'),
    });
    expect(
      await screen.findByText(
        'Tu biblioteca no tiene juegos. Puedes traer los de Mi Anbernic.',
      ),
    ).toBeInTheDocument();
  });

  it('it could not all be read: which folders, and again', async () => {
    await open('incomplete');
    expect(
      await screen.findByText(
        'No pudimos leer 2 carpetas de la tarjeta. No sacamos conclusiones de lo que falta.',
      ),
    ).toBeInTheDocument();
    expect(screen.queryByText('Roms/PS')).toBeNull();
    await userEvent.click(button('Ver carpetas'));
    expect(screen.getByText('Roms/PS')).toBeInTheDocument();
    const read = vi.spyOn(b, 'readDevice');
    await userEvent.click(button('Reintentar'));
    expect(read).toHaveBeenCalledWith('dev-1', false);
  });

  it.each([
    [[], null],
    [['Roms/PS'], '«Roms/PS» es un enlace a otro lugar.'],
    [['Roms/PS', 'Roms/GBA'], '2 de ellas son enlaces a otro lugar.'],
  ])(
    'says when a link is why a folder was not read: %j',
    async (links, text) => {
      const detail = { folders: ['Roms/PS', 'Roms/GBA'], links };
      await open('incomplete', {
        view: (v) => ({
          ...v,
          devices: v.devices.map((d) => ({
            ...d,
            problem: { code: 'device-incomplete' as const, detail },
          })),
        }),
      });
      await screen.findByText(/^No pudimos leer 2 carpetas/);
      const said = screen.queryByText(/no sigue los enlaces de una tarjeta\.$/);
      expect(said?.textContent ?? null).toBe(
        text && `${text} Coverly no sigue los enlaces de una tarjeta.`,
      );
    },
  );

  it.each([
    [
      'only-library',
      [null, 'Roms/GBA/Z.gba'],
      /Puede que esté en Mi Anbernic con otro nombre: no se ha terminado de leer Roms\/GBA\/Z\.gba\./,
    ],
    [
      'only-device',
      ['gba/Z.gba', null],
      /Puede que esté en la biblioteca con otro nombre: no se ha terminado de leer gba\/Z\.gba\./,
    ],
    [
      'same',
      ['gba/Z.gba', 'Roms/GBA/Z.gba'],
      /Todavía no se ha terminado de leer gba\/Z\.gba y Roms\/GBA\/Z\.gba\./,
    ],
    [
      'same',
      [null, null],
      /Coverly todavía no ha leído el contenido de alguno de los dos\./,
    ],
  ] as const)(
    'says which file an unchecked row waits for: %s %j',
    async (like, [unread_library, unread_device], text) => {
      const over = {
        status: 'unchecked' as const,
        proof: null,
        unread_library,
        unread_device,
      };
      await open('two', { rows: only(over, (r) => r.status === like) });
      const table = await openRow();
      expect(table.getByText(text)).toBeInTheDocument();
    },
  );

  it.each([
    [
      ['Roms/GBA'],
      'No se ha leído «Roms/GBA» porque es un enlace. Lo que haya en él puede salir como «Solo en la biblioteca».',
    ],
    [
      ['a', 'b', 'c', 'd', 'e', 'f', 'g'],
      'No se han leído 7 carpetas o archivos porque son enlaces: a, b, c, d, e y 2 más. Lo que haya en ellos puede salir como «Solo en la biblioteca».',
    ],
  ])('says which links it went past: %j', async (skipped_links, text) => {
    await open('links', {
      view: (v) => ({
        ...v,
        devices: v.devices.map((d) => ({ ...d, skipped_links })),
      }),
    });
    expect(await screen.findByText(text)).toBeInTheDocument();
  });

  it('names the files that could not be read, on each side', async () => {
    await open('unread');
    expect(
      await screen.findByText(/^No pudimos leer 2 archivos de la tarjeta/),
    ).toBeInTheDocument();
    expect(
      screen.getByText(/^No pudimos leer un archivo de tu biblioteca/),
    ).toBeInTheDocument();
    expect(screen.queryByText('PS1/Juego 03.chd')).toBeNull();
    const [card, library] = screen.getAllByRole('button', {
      name: 'Ver archivos',
    });
    await userEvent.click(card!);
    expect(screen.getByText('Roms/PS/Juego 02.chd')).toBeInTheDocument();
    await userEvent.click(library!);
    expect(screen.getByText('PS1/Juego 03.chd')).toBeInTheDocument();
  });

  it('many are missing: it asks before believing it', async () => {
    await open('many-missing');
    expect(
      await screen.findByText(
        'Faltan 60 de los 210 juegos que había. ¿Los quitaste tú?',
      ),
    ).toBeInTheDocument();
    const answer = vi.spyOn(b, 'answerDevice');
    expect(button('No, mirar otra vez')).toBeEnabled();
    await userEvent.click(button('Sí, los quité'));
    expect(answer).toHaveBeenCalledWith('dev-1', 'accept-missing');
  });

  it('it changed a lot: the question is above the last table', async () => {
    await open('changed');
    expect(
      await screen.findByText(
        /solo 12 siguen igual\. ¿Es la tarjeta de Mi Anbernic\?/,
      ),
    ).toBeInTheDocument();
    expect(await grid()).toBeInTheDocument();
    expect(button('Comparar ahora')).toBeDisabled();
  });

  it('which card is it: one button for each', async () => {
    await open('alike');
    const answer = vi.spyOn(b, 'answerDevice');
    expect(
      await screen.findByRole('button', { name: 'Es Mi Ayaneo' }),
    ).toBeInTheDocument();
    await userEvent.click(button('Es Mi Anbernic'));
    expect(answer).toHaveBeenCalledWith('dev-1', 'it-is');
  });

  it.each([
    ['No era esta tarjeta', 'it-was-not'],
    ['Sí, es esta', 'confirm'],
  ] as const)('read after an answer: «%s»', async (name, said) => {
    await open('answered');
    expect(
      await screen.findByText('Has dicho que es Mi Anbernic.'),
    ).toBeInTheDocument();
    const answer = vi.spyOn(b, 'answerDevice');
    await userEvent.click(button(name));
    expect(answer).toHaveBeenCalledWith('dev-1', said);
  });

  it('folders without a system are one line, and can be told', async () => {
    await open();
    expect(
      await screen.findByText('Hay 2 carpetas que no reconocemos'),
    ).toBeInTheDocument();
    await userEvent.click(button('Decir qué sistema es cada una'));
    expect(
      await screen.findByRole('combobox', { name: 'Sistema de Homebrew' }),
    ).toBeInTheDocument();
  });

  it('a device that is gone says so', async () => {
    await open('two', { view: (v) => ({ ...v, devices: [] }) });
    expect(
      await screen.findByText('Este dispositivo ya no está en Coverly.'),
    ).toBeInTheDocument();
  });
});

describe('the menu', () => {
  const menu = async () => {
    await screen.findByRole('heading', { name: 'Mi Anbernic' });
    await userEvent.click(button('Acciones de Mi Anbernic'));
  };
  it('«Leer todo otra vez»', async () => {
    await open();
    await menu();
    const read = vi.spyOn(b, 'readDevice');
    await userEvent.click(
      await screen.findByRole('menuitem', { name: 'Leer todo otra vez' }),
    );
    expect(read).toHaveBeenCalledWith('dev-1', true);
  });

  it.each([
    ['Cambiar nombre o icono…', 'Nombre e icono'],
    ['Cambiar qué usa…', 'Qué usa'],
    ['Cambiar carpetas…', 'Carpetas'],
    ['Elegir sistemas…', 'Sistemas'],
  ])('«%s»', async (item, title) => {
    await open();
    await menu();
    await userEvent.click(await screen.findByRole('menuitem', { name: item }));
    expect(
      await screen.findByRole('dialog', { name: title }),
    ).toBeInTheDocument();
  });

  it('«Olvidar…» goes back to Inicio', async () => {
    await open();
    await menu();
    await userEvent.click(
      await screen.findByRole('menuitem', { name: 'Olvidar…' }),
    );
    await userEvent.click(
      await screen.findByRole('button', { name: 'Olvidar dispositivo' }),
    );
    await waitFor(() => expect(useNavStore.getState().screen).toBe('main'));
  });
});

describe('an opened row', () => {
  it('has both sides, and what can be done', async () => {
    await open('two', {
      rows: only({ proof: 'prefix', read_at: FIXTURE_NOW }, same),
    });
    const row = await openRow();
    const detail = within(
      row
        .getByText('No son el mismo juego')
        .closest('[role=gridcell]') as HTMLElement,
    );
    expect(detail.getByText('En la biblioteca')).toBeInTheDocument();
    expect(detail.getByText('En Mi Anbernic')).toBeInTheDocument();
    expect(
      detail.getByText(/Tienen el mismo tamaño y el mismo comienzo/),
    ).toBeInTheDocument();
    const check = vi.spyOn(b, 'checkDeviceGame');
    await userEvent.click(
      detail.getByRole('button', { name: 'Comprobar del todo' }),
    );
    expect(check).toHaveBeenCalledWith(
      'dev-1',
      useDevicesStore.getState().rows!.rows[0]!.device!.id,
    );
  });

  it('the columns of the wide window are hidden by width, never the row', async () => {
    await open('two', { rows: only({}, same) });
    const row = await openRow();
    for (const name of ['En la biblioteca', 'En Mi Anbernic']) {
      expect(row.getByRole('columnheader', { name })).toHaveClass(
        'device-wide',
      );
      expect(row.getByText(name, { selector: 'dt' })).toBeInTheDocument();
    }
  });

  it('one that is cut says on which side and how much', async () => {
    await open('two', {
      rows: only({}, (r) => r.status === 'incomplete'),
    });
    const row = await openRow();
    expect(
      row.getByText(
        /Parece incompleto en Mi Anbernic: tiene .+ y el otro .+\./,
      ),
    ).toBeInTheDocument();
  });

  it('«No son el mismo juego» parts them', async () => {
    await open('two', { rows: only({}, same) });
    const pair = vi.spyOn(b, 'pairDeviceGame');
    const row = await openRow();
    const id = useDevicesStore.getState().rows!.rows[0]!.device!.id;
    await userEvent.click(
      row.getByRole('button', { name: 'No son el mismo juego' }),
    );
    expect(pair).toHaveBeenCalledWith(id, null);
  });

  it('«Son el mismo juego que…» offers the library’s of its system', async () => {
    await open();
    await userEvent.click(
      await screen.findByRole('radio', { name: /^Solo en Mi Anbernic/ }),
    );
    await waitFor(() =>
      expect(
        useDevicesStore
          .getState()
          .rows!.rows.every((r) => r.status === 'only-device'),
      ).toBe(true),
    );
    const pair = vi.spyOn(b, 'pairDeviceGame');
    const first = useDevicesStore.getState().rows!.rows[0]!;
    await userEvent.click(
      within(await grid()).getAllByRole('button', { name: /^Detalles/ })[0]!,
    );
    await userEvent.click(button('Son el mismo juego que…'));
    const dialog = within(
      await screen.findByRole('dialog', {
        name: `¿Qué juego de la biblioteca es ${first.device!.title}?`,
      }),
    );
    const games = await dialog.findAllByRole('radio');
    const submit = dialog.getByRole('button', {
      name: 'Son el mismo juego',
    });
    expect(submit).toBeDisabled();
    await userEvent.click(games[0]!);
    await userEvent.click(submit);
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(pair).toHaveBeenCalledWith(
      first.device!.id,
      expect.stringMatching(/^l-/),
    );
  });

  it.each([
    [{ odd_sheet: true }, /Su lista de discos no cuadra/],
    [
      { library_offline: true },
      /Está en un disco de la biblioteca sin conectar/,
    ],
    [{ also_on: ['Mi SP'] }, /También está en Mi SP\./],
    [{ by_user: true }, /Tú los emparejaste\./],
    [{ proof: 'full', whole: false }, /no puede saber si el original/],
  ] as const)('%o is explained', async (over, text) => {
    await open('two', {
      rows: only(over as unknown as Partial<DeviceRow>, same),
    });
    const row = await openRow();
    expect(row.getByText(text)).toBeInTheDocument();
  });
});

describe('the keyboard', () => {
  it('arrows move, Enter opens, Escape closes, and the row is read whole', async () => {
    await open();
    const table = await grid();
    act(() => table.focus());
    const current = () =>
      document.getElementById(table.getAttribute('aria-activedescendant')!)!;
    const first = current();
    await userEvent.keyboard('{ArrowDown}');
    expect(current()).not.toBe(first);
    const row = useDevicesStore.getState().rows!.rows[1]!;
    expect(current()).toHaveAccessibleName(
      new RegExp(`^${(row.library ?? row.device)!.title}, .+`),
    );
    await userEvent.keyboard('{Enter}');
    expect(
      within(current()).getByText('En la biblioteca', { selector: 'dt' }),
    ).toBeInTheDocument();
    await userEvent.keyboard('{Escape}');
    expect(within(current()).queryByText('En la biblioteca')).toBeNull();
    expect(table).toHaveFocus();
  });
});

it('12,000 games draw fewer than 80 rows', async () => {
  await open('12000');
  const table = await grid();
  expect(table).toHaveAttribute('aria-rowcount', '12001');
  const drawn = within(table).getAllByRole('row').length;
  expect(drawn).toBeGreaterThan(10);
  expect(drawn).toBeLessThan(80);
});

describe("the card's own file", () => {
  it.each([
    [
      'file-ask',
      'Guardar una ficha para no leer todos los juegos cada vez',
      'Guardarla',
      'No',
    ],
    [
      'file-gone',
      'La ficha ya no está en la tarjeta.',
      'Crearla otra vez',
      'No usar ficha',
    ],
  ] as const)(
    '%s: one line that either button ends',
    async (s, text, ...how) => {
      for (const [i, action] of (['create', 'off'] as const).entries()) {
        await open(s);
        const act = vi.spyOn(b, 'deviceCardFile');
        expect(await screen.findByText(text)).toBeInTheDocument();
        await userEvent.click(button(how[i]!));
        expect(act).toHaveBeenCalledWith('dev-1', action);
        await waitFor(() => expect(screen.queryByText(text)).toBeNull());
        cleanup();
        reset();
      }
    },
  );

  it('one that is wanted and was not written is offered again', async () => {
    // Its first read was stopped, or the card left.
    await open('file-unwritten');
    expect(
      await screen.findByText(
        'Guardar una ficha para no leer todos los juegos cada vez',
      ),
    ).toBeInTheDocument();
    const act = vi.spyOn(b, 'deviceCardFile');
    await userEvent.click(button('Guardarla'));
    expect(act).toHaveBeenCalledWith('dev-1', 'create');
  });

  it('one that keeps no file is not asked again', async () => {
    await open('up-to-date');
    await grid();
    expect(screen.queryByText(/ficha/)).toBeNull();
  });

  it('it is in the menu, and the focus goes back there', async () => {
    await open();
    const menu = await screen.findByRole('button', {
      name: 'Acciones de Mi Anbernic',
    });
    await userEvent.click(menu);
    await userEvent.click(
      await screen.findByRole('menuitem', { name: 'Ficha de la tarjeta…' }),
    );
    await screen.findByRole('dialog', { name: 'Ficha de la tarjeta' });
    await userEvent.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(menu).toHaveFocus();
  });

  it('a game that another computer read can be checked here', async () => {
    await open('two', {
      rows: only({ from_card: true, proof: 'full', whole: true }, same),
    });
    const table = await openRow();
    expect(
      table.getAllByText('Al día, según la ficha de la tarjeta')[0],
    ).toBeInTheDocument();
    expect(
      table.getByText(/Lo leyó otro ordenador con Coverly\./),
    ).toBeInTheDocument();
    expect(table.queryByText(/comprobado/i)).toBeNull();
    expect(
      table.getByRole('button', { name: 'Comprobar del todo' }),
    ).toBeEnabled();
  });
});

describe('choosing what goes', () => {
  const user = userEvent.setup();
  const rowsNow = () => useDevicesStore.getState().rows!;
  const ticked = () => tickCount(useDevicesStore.getState().ticks);
  const pickAll = () =>
    screen.findByRole('checkbox', {
      name: 'Elegir todos los de este filtro',
    });
  /** The first `n` rows on the screen that can be ticked. */
  const ticksOf = async () =>
    within(await grid()).getAllByRole('checkbox', {
      name: /^Elegir (?!todos)/,
    });
  const foot = () =>
    within(screen.getByRole('group', { name: 'Juegos elegidos' }));
  const show = (name: RegExp) =>
    user.click(screen.getByRole('radio', { name }));

  it('the header tick takes the whole filter and says so', async () => {
    await open('12000');
    await grid();
    await show(/^Solo en la biblioteca/);
    await waitFor(() => expect(rowsNow().total).toBe(4000));
    await user.click(await pickAll());
    expect(foot().getByText('Elegidos los 4000 de este filtro')).toBeVisible();
    expect(rowsNow().rows.length).toBeLessThan(4000);
    // One less, without having read them all.
    await user.click((await ticksOf())[0]!);
    expect(foot().getByText('3999 juegos elegidos')).toBeVisible();
    const ask = vi.spyOn(b, 'deviceChoice');
    const take = vi.spyOn(b, 'takeDeviceDraft');
    await user.click(
      foot().getByRole('button', { name: 'Llevar 3999 juegos' }),
    );
    await user.click(
      await screen.findByRole('button', { name: 'Añadir a la copia' }),
    );
    await screen.findByRole('group', { name: 'Juegos elegidos' });
    expect(
      await foot().findByText(
        '3999 juegos se copiarán a Mi Anbernic. Todavía no se ha copiado nada.',
      ),
    ).toBeVisible();
    expect(ask.mock.calls[0]![1]).toMatchObject({
      filter: { query: { status: 'only-library' }, except: ['l-0'] },
    });
    expect(take).toHaveBeenCalledOnce();
    expect(take.mock.calls[0]![1].games).toHaveLength(3999);
    await waitFor(() => expect(rowsNow().to_copy).toBe(3999));
    expect(ticked()).toBe(0);
  });

  it('only what is in the library is counted and ticked', async () => {
    await open();
    await grid();
    await user.click(await pickAll());
    const { total, counts } = rowsNow();
    expect(ticked()).toBe(total - counts['only-device']!);
    await user.click(await pickAll());
    expect(ticked()).toBe(0);
    await show(/^Solo en Mi Anbernic/);
    await waitFor(() => expect(rowsNow().total).toBe(counts['only-device']));
    expect(await pickAll()).toBeDisabled();
  });

  it('shift extends the range', async () => {
    await open();
    await grid();
    await show(/^Solo en la biblioteca/);
    await waitFor(() =>
      expect(rowsNow().total).toBe(rowsNow().counts['only-library']),
    );
    const boxes = await ticksOf();
    await user.click(boxes[1]!);
    await user.keyboard('{Shift>}');
    await user.click(boxes[4]!);
    await user.keyboard('{/Shift}');
    expect(ticked()).toBe(4);
    await user.keyboard('{Shift>}{ArrowDown}{/Shift}');
    expect(ticked()).toBe(5);
  });

  it('space ticks and enter still opens', async () => {
    await open();
    const table = await grid();
    await show(/^Solo en la biblioteca/);
    await waitFor(() =>
      expect(rowsNow().total).toBe(rowsNow().counts['only-library']),
    );
    act(() => table.focus());
    await user.keyboard(' ');
    expect(ticked()).toBe(1);
    await user.keyboard('{Enter}');
    expect(ticked()).toBe(1);
    expect(
      within(table).getByRole('button', { name: /^Detalles/, expanded: true }),
    ).toBeInTheDocument();
    await user.keyboard(' ');
    expect(ticked()).toBe(0);
  });

  it('a new filter clears the ticks, and another order does not', async () => {
    await open();
    await grid();
    await user.click((await ticksOf())[0]!);
    await user.click(button('Tamaño'));
    await waitFor(() =>
      expect(useDevicesStore.getState().query.by_size).toBe(true),
    );
    expect(ticked()).toBe(1);
    await show(/^Al día/);
    expect(ticked()).toBe(0);
    expect(screen.queryByRole('group', { name: 'Juegos elegidos' })).toBeNull();
  });

  it('a filter that changed is not taken, and it says why', async () => {
    await open();
    await grid();
    await user.click(await pickAll());
    const changed = () =>
      Promise.reject(
        Object.assign(new Error('x'), { code: 'device-choice-changed' }),
      );
    b.deviceChoice = changed;
    b.pickDeviceGames = changed;
    await user.click(foot().getByRole('button', { name: /^Llevar/ }));
    expect(
      await screen.findByText(/^Los juegos de este filtro han cambiado/),
    ).toBeVisible();
    expect(ticked()).toBe(0);
  });

  it('a chosen one can stop going', async () => {
    await open('chosen');
    await grid();
    await show(/^Por copiar/);
    await waitFor(() => expect(rowsNow().total).toBe(rowsNow().to_copy));
    const before = rowsNow().to_copy;
    await user.click((await ticksOf())[0]!);
    expect(foot().queryByRole('button', { name: /^Llevar/ })).toBeNull();
    await user.click(foot().getByRole('button', { name: 'No llevarlo' }));
    expect(
      await screen.findByText(
        '1 juego ya no se llevará a Mi Anbernic. No se ha borrado nada.',
      ),
    ).toBeVisible();
    await waitFor(() => expect(rowsNow().to_copy).toBe(before - 1));
  });

  it('what is missing is offered apart, with nothing ticked', async () => {
    await open();
    await grid();
    const { lacking } = rowsNow();
    expect(rowsNow().to_update).toBe(0);
    expect(
      screen.getByText(`A ${lacking} juegos les falta algo.`),
    ).toBeVisible();
    await user.click(button('Verlo'));
    await waitFor(() => expect(rowsNow().total).toBe(lacking));
    expect(ticked()).toBe(0);
    for (const row of within(await grid()).getAllByText(/^Nada\. Le falta/))
      expect(row).toHaveTextContent(/actualizaci|DLC/);
    await user.click(await pickAll());
    await user.click(foot().getByRole('button', { name: /^Llevar/ }));
    await user.click(
      await screen.findByRole('button', { name: 'Añadir a la copia' }),
    );
    // What is there in another format waits: it is counted, and said.
    await waitFor(() => expect(rowsNow().lacking).toBe(0));
    const { to_update, to_decide, space } = rowsNow();
    expect(to_decide).toBeGreaterThan(0);
    expect(to_update + to_decide).toBe(lacking);
    expect(space.waiting).toBe(to_decide);
    expect(
      screen.getByText(
        `A ${to_update} se les añadirá lo que les falta en Mi Anbernic. ${to_decide} esperan una decisión. Todavía no se ha copiado nada.`,
      ),
    ).toBeVisible();
    expect(
      screen.getByText(
        `${to_decide} juegos elegidos esperan una decisión y no están en la cifra.`,
      ),
    ).toBeVisible();
    // Nothing matches any more, and there is a way back.
    await user.click(await screen.findByRole('button', { name: 'Ver todos' }));
    expect(await grid()).toBeInTheDocument();
  });

  it('what waits for a decision has its filter', async () => {
    await open('chosen');
    await grid();
    const { to_decide } = rowsNow();
    await show(new RegExp(`^Por decidir ${to_decide}`));
    await waitFor(() => expect(rowsNow().total).toBe(to_decide));
    expect(
      within(await grid()).getAllByText('Por decidir').length,
    ).toBeGreaterThan(0);
  });

  it('is never «nothing to copy» while something waits', async () => {
    await open('chosen', {
      rows: (r) => ({
        ...r,
        chosen: 3,
        space: { ...r.space, games: 0, adds: 0, art: 0, waiting: 3 },
      }),
    });
    await grid();
    expect(screen.queryByText('Nada por copiar.')).toBeNull();
    expect(
      screen.getByText(
        '3 juegos elegidos esperan una decisión y no están en la cifra.',
      ),
    ).toBeVisible();
  });

  it('what was not compared yet counts, and the figure is not sure', async () => {
    await open('chosen');
    expect(screen.getByText('La cifra es aproximada.')).toBeVisible();
    await user.click(button('Más'));
    await user.click(
      screen.getByRole('menuitemradio', { name: /^Sin comprobar/ }),
    );
    await waitFor(() => expect(rowsNow().total).toBeLessThan(10));
    const row = rowsNow().rows.find((r) => !r.device)!;
    expect([row.status, row.goes, row.will]).toEqual([
      'unchecked',
      'picked',
      'copy',
    ]);
    await user.click(button(`Detalles de ${row.library!.title}`));
    expect(
      screen.getByText(/Por ahora cuenta como si no estuviera\./),
    ).toBeVisible();
    expect(screen.queryByText(/Se quedan los dos como están/)).toBeNull();
  });

  it('the foot promises only what goes, and says what stays', async () => {
    await open();
    await grid();
    await show(/^Solo en la biblioteca/);
    await waitFor(() =>
      expect(rowsNow().total).toBe(rowsNow().counts['only-library']),
    );
    const { library } = rowsNow().rows.find(
      (r) => r.brings.updates + r.brings.dlc === 0 && r.stays.length > 0,
    )!;
    act(() => useDevicesStore.getState().tick([library!.id], true));
    expect(foot().getByText('Va solo el juego, sin nada más.')).toBeVisible();
    expect(
      foot().getByText(
        'Se queda en la biblioteca: 1 actualización. Se instala dentro del emulador.',
      ),
    ).toBeVisible();
    // All of the filter, in every page.
    await user.click(await pickAll());
    const { stays, all_updates } = rowsNow();
    expect(
      foot().getByText(
        `Se queda en la biblioteca: ${stays['installed-in-emulator']!.updates} actualizaciones. Se instala dentro del emulador.`,
      ),
    ).toBeVisible();
    expect(
      foot().getByText(
        `De ${all_updates} juegos van todas las actualizaciones: no se sabe cuál es la última.`,
      ),
    ).toBeVisible();
  });

  it('an update without its game is only ticked by hand', async () => {
    await open('chosen');
    await grid();
    await show(/^Solo en la biblioteca/);
    await waitFor(() =>
      expect(rowsNow().total).toBe(rowsNow().counts['only-library']),
    );
    const { total, takeable, held, rows } = rowsNow();
    // Nor what was removed there.
    expect(takeable).toBe(total - held - 1);
    await user.type(
      screen.getByRole('searchbox', { name: 'Buscar un juego' }),
      rows.find((r) => r.alone)!.library!.title,
    );
    await waitFor(() => expect(rowsNow().rows.some((r) => r.alone)).toBe(true));
    await waitFor(() => expect(rowsNow().total).toBeLessThan(5));
    const { title } = rowsNow().rows.find((r) => r.alone)!.library!;
    const box = () => screen.getByRole('checkbox', { name: `Elegir ${title}` });
    await user.click(box());
    expect([ticked(), box().getAttribute('aria-checked')]).toEqual([1, 'true']);
  });

  it('shift and an arrow start at the row that has the focus', async () => {
    await open();
    const table = await grid();
    await show(/^Solo en la biblioteca/);
    await waitFor(() =>
      expect(rowsNow().total).toBe(rowsNow().counts['only-library']),
    );
    await user.click((await ticksOf())[0]!);
    await user.keyboard('{ArrowDown}{ArrowDown}{ArrowDown}{ArrowDown}');
    await user.keyboard('{Shift>}{ArrowDown}{/Shift}');
    // The first one, the fifth and the sixth.
    expect(ticked()).toBe(3);
    // Another filter: where the range began is no longer there.
    await show(/^Al día/);
    await waitFor(() => expect(rowsNow().total).toBe(rowsNow().counts['same']));
    act(() => table.focus());
    await user.keyboard('{Shift>}{ArrowDown}{/Shift}');
    expect(ticked()).toBe(2);
  });

  it('nothing chosen is said, and how to begin', async () => {
    await open();
    await grid();
    expect(
      screen.getByText(/^Todavía no has elegido qué llevar\./),
    ).toBeVisible();
  });

  it('the bar says how much is missing', async () => {
    await open('no-room');
    await grid();
    expect(await screen.findByText(/^No cabe: faltan .+ GB\.$/)).toBeVisible();
    expect(screen.getByText(/^Lo que más ocupa: .+ GB/)).toBeVisible();
    expect(screen.queryByText('Quedarán libres')).toBeNull();
  });

  it('without its free space the bar is not drawn', async () => {
    await open('space-unknown');
    await grid();
    expect(
      screen.getByText('No se sabe cuánto espacio libre tiene Mi Anbernic.'),
    ).toBeVisible();
    expect(screen.queryByRole('img', { name: /por copiar, de/ })).toBeNull();
  });

  it('the dash of the covers gives its reason', async () => {
    await open();
    await grid();
    await user.click((await ticksOf())[0]!);
    expect(foot().getByText(/^Con cada juego: .+ sus DLC\.$/)).toBeVisible();
    expect(
      foot().getByText(/^Carátulas: todavía no sabemos dónde las guarda/),
    ).toBeVisible();
  });
});

describe('the followed collections', () => {
  it('a row says which one takes it, and it can be stopped', async () => {
    await open('followed');
    const store = useDevicesStore.getState;
    act(() => void store().setQuery({ todo: 'to-copy' }));
    await waitFor(() => expect(store().rows!.rows[0]!.goes).toBe('collection'));
    const first = within(await grid()).getAllByRole('button', {
      name: /^Detalles/,
    })[0]!;
    await userEvent.click(first);
    expect(
      screen.getByText(/Va por la colección «Para la Anbernic»\./),
    ).toBeInTheDocument();
    await userEvent.click(within(await grid()).getAllByRole('checkbox')[1]!);
    expect(button('No llevarlo')).toBeEnabled();
    await userEvent.click(button('No llevarlo'));
    expect(
      await screen.findByText(/^1 juego ya no se llevará a Mi Anbernic/),
    ).toBeInTheDocument();
  });

  it('what one of them does not know yet is said', async () => {
    await open('followed');
    expect(
      await screen.findByText(
        'Todavía estamos mirando qué juegos hay en «SNES sin portada».',
      ),
    ).toBeInTheDocument();
    act(() => resetDevicesStore());
    cleanup();
    await open('followed', {
      rows: (r) => ({
        ...r,
        followed: r.followed.map((c) => ({
          ...c,
          pending: false,
          unknown: c.pending ? 3 : 0,
        })),
      }),
    });
    expect(
      await screen.findByText(
        'De 3 juegos no se sabe si están en «SNES sin portada»: su disco no está conectado o no se pudo leer.',
      ),
    ).toBeInTheDocument();
  });
});

describe('what waits for the user', () => {
  const user = userEvent.setup();
  const rowsNow = () => useDevicesStore.getState().rows!;
  const deciding = (r: DeviceRow) => r.will === 'decide';
  const show = (name: RegExp) =>
    user.click(screen.getByRole('radio', { name }));
  const one = (over: Partial<DeviceRow>, like = deciding) =>
    open('chosen', { rows: only(over, like) });

  it('another version can be changed for the one of the library', async () => {
    await one(
      { both: 'yes', library_offline: false },
      (r) => r.status === 'other-version' && r.will === 'decide',
    );
    const row = await openRow();
    expect(
      row.getByRole('button', { name: 'Quedarme con el que hay' }),
    ).toBeEnabled();
    expect(row.getByRole('button', { name: 'Tener los dos' })).toBeEnabled();
    const plan = vi.spyOn(b, 'planDeviceChange');
    const id = rowsNow().rows[0]!.device!.id;
    await user.click(
      row.getByRole('button', { name: 'Cambiar por el de la biblioteca…' }),
    );
    expect(plan).toHaveBeenCalledWith('dev-1', [id]);
  });

  it('one that may be the same is not changed before it is checked', async () => {
    await one(
      { status: 'unsure', both: 'check-first' },
      (r) => r.status === 'other-version' && r.will === 'decide',
    );
    const row = await openRow();
    expect(
      row.getByText(/antes hay que comprobarlos del todo\./),
    ).toBeVisible();
    expect(row.queryByRole('button', { name: /^Cambiar por/ })).toBeNull();
  });

  it.each([
    ['same-name', /No pueden estar los dos: se llaman igual\./],
    ['check-first', /Compruébalo del todo antes de tener los dos\./],
    ['broken', /La copia de la biblioteca parece incompleta/],
  ] as const)('it says why both cannot be: %s', async (both, why) => {
    await one({ both });
    const row = await openRow();
    expect(row.getByText(why)).toBeVisible();
    expect(row.queryByRole('button', { name: 'Tener los dos' })).toBeNull();
    expect(
      row.getByRole('button', { name: 'Quedarme con el que hay' }),
    ).toBeEnabled();
  });

  it('one is decided from its row, and the keys stay in the table', async () => {
    await one({});
    const row = await openRow();
    const decide = vi.spyOn(b, 'decideDeviceGames');
    const id = rowsNow().rows[0]!.library!.id;
    await user.click(
      row.getByRole('button', { name: 'Quedarme con el que hay' }),
    );
    expect(decide).toHaveBeenCalledWith('dev-1', {
      games: [id],
      decision: 'keep-theirs',
    });
    expect(await grid()).toHaveFocus();
    expect(
      await screen.findByText('1 juego se queda en Mi Anbernic como está.'),
    ).toBeVisible();
  });

  it('several can be decided at once', async () => {
    await open('chosen');
    await grid();
    await show(/^Por decidir \d/);
    await waitFor(() => expect(rowsNow().rows.every(deciding)).toBe(true));
    const { total, rows } = rowsNow();
    const can = rows.filter((r) => r.both === 'yes').length;
    expect(can).toBeGreaterThan(1);
    expect(can).toBeLessThan(total);
    const all = () =>
      user.click(
        screen.getByRole('checkbox', {
          name: 'Elegir todos los de este filtro',
        }),
      );
    await all();
    const foot = () =>
      within(screen.getByRole('group', { name: 'Juegos elegidos' }));
    expect(foot().queryByRole('button', { name: /^Llevar/ })).toBeNull();
    await user.click(foot().getByRole('button', { name: 'Tener los dos' }));
    await waitFor(() => expect(rowsNow().total).toBe(total - can));
    expect(foot().getByRole('status')).toHaveTextContent(
      new RegExp(
        `^${can} juegos se copiarán a Mi Anbernic junto al que ya hay\\. ${total - can} no se pueden resolver así`,
      ),
    );
    await all();
    await user.click(
      foot().getByRole('button', { name: 'Quedarme con el que hay' }),
    );
    await waitFor(() => expect(rowsNow().to_decide).toBe(0));
  });

  it('a removed game has its two actions', async () => {
    await open('chosen');
    await grid();
    const { held } = rowsNow();
    expect(held).toBeGreaterThan(1);
    // It is not among the others.
    expect(rowsNow().rows.some((r) => r.will === 'held')).toBe(false);
    await show(new RegExp(`^Lo quitaste ${held}`));
    await waitFor(() => expect(rowsNow().total).toBe(held));
    const details = async () => {
      const table = within(await grid());
      await user.click(table.getAllByRole('button', { name: /^Detalles/ })[0]!);
      return table;
    };
    let row = await details();
    expect(
      row.getByText(/No se vuelve a copiar si no lo pides\./),
    ).toBeVisible();
    expect(row.getByRole('button', { name: 'No llevarlo más' })).toBeEnabled();
    const pick = vi.spyOn(b, 'pickDeviceGames');
    await user.click(row.getByRole('button', { name: 'Volver a copiarlo' }));
    await waitFor(() => expect(rowsNow().total).toBe(held - 1));
    expect(pick.mock.calls[0]![1]).toMatchObject({ take: true });
    row = await details();
    await user.click(row.getByRole('button', { name: 'No llevarlo más' }));
    await waitFor(() => expect(rowsNow().held).toBe(held - 2));
    expect(pick.mock.calls[1]![1]).toMatchObject({ take: false });
  });

  const allOf = () =>
    user.click(
      screen.getByRole('checkbox', { name: 'Elegir todos los de este filtro' }),
    );
  const foot = () =>
    within(screen.getByRole('group', { name: 'Juegos elegidos' }));
  const said = () => foot().getByRole('status');
  /** The number that the foot gives. */
  const count = () => Number(/\d+/.exec(said().textContent)![0]);
  const idle = () =>
    waitFor(() => expect(useDevicesStore.getState().taking).toBe(false));
  const openTitle = async (title: string) => {
    const table = within(await grid());
    await user.click(
      table.getByRole('button', { name: `Detalles de ${title}` }),
    );
    return table;
  };
  const byWill = async (name: RegExp, will: DeviceRow['will']) => {
    await open('chosen');
    await grid();
    await show(name);
    await waitFor(() =>
      expect(rowsNow().rows.every((r) => r.will === will)).toBe(true),
    );
  };

  it('one is decided with the whole filter ticked, and then the rest', async () => {
    await byWill(/^Por decidir \d/, 'decide');
    const { to_decide } = rowsNow();
    await allOf();
    const row = await openTitle(rowsNow().rows[0]!.library!.title);
    const keep = 'Quedarme con el que hay';
    await user.click(row.getByRole('button', { name: keep }));
    await waitFor(() => expect(rowsNow().to_decide).toBe(to_decide - 1));
    await idle();
    // What was done is said beside what is still ticked.
    expect(count()).toBe(to_decide - 1);
    expect(said()).toHaveTextContent('1 juego se queda en Mi Anbernic');
    await user.click(foot().getByRole('button', { name: keep }));
    await waitFor(() => expect(rowsNow().to_decide).toBe(0));
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('one that was left out is not counted once it goes', async () => {
    await byWill(/^Por decidir \d/, 'decide');
    const { to_decide, rows } = rowsNow();
    await allOf();
    const { title } = rows[0]!.library!;
    const table = within(await grid());
    await user.click(table.getByRole('checkbox', { name: `Elegir ${title}` }));
    expect(count()).toBe(to_decide - 1);
    const row = await openTitle(title);
    await user.click(
      row.getByRole('button', { name: 'Quedarme con el que hay' }),
    );
    await waitFor(() => expect(rowsNow().to_decide).toBe(to_decide - 1));
    await idle();
    expect(count()).toBe(to_decide - 1);
  });

  it('what changed from elsewhere is still refused', async () => {
    await byWill(/^Por decidir \d/, 'decide');
    const { rows, to_decide } = rowsNow();
    await allOf();
    const games = [rows[1]!.library!.id];
    await b.decideDeviceGames('dev-1', { games, decision: 'keep-theirs' });
    const row = await openTitle(rowsNow().rows[0]!.library!.title);
    const keep = 'Quedarme con el que hay';
    await user.click(row.getByRole('button', { name: keep }));
    await waitFor(() => expect(rowsNow().to_decide).toBe(to_decide - 2));
    await idle();
    await user.click(foot().getByRole('button', { name: keep }));
    expect(await screen.findByRole('alert')).toBeVisible();
    expect(rowsNow().to_decide).toBe(to_decide - 2);
  });

  it('that one cannot be settled so is said with others ticked', async () => {
    await byWill(/^Por decidir \d/, 'decide');
    const yes = rowsNow().rows.filter((r) => r.both === 'yes');
    const other = rowsNow().rows.find((r) => r.both !== 'yes')!.library!.title;
    const table = within(await grid());
    await user.click(table.getByRole('checkbox', { name: `Elegir ${other}` }));
    // It changes behind the row that is open.
    const row = await openTitle(yes[0]!.library!.title);
    const games = [yes[0]!.library!.id];
    await b.decideDeviceGames('dev-1', { games, decision: 'keep-theirs' });
    await user.click(row.getByRole('button', { name: 'Tener los dos' }));
    await idle();
    expect(said()).toHaveTextContent('1 juego');
    expect(said()).toHaveTextContent('1 no se puede resolver así');
  });

  it('a removed one is not ticked with the others, and the number agrees', async () => {
    await open('chosen');
    await grid();
    await show(/^Solo en la biblioteca \d/);
    await user.type(
      screen.getByRole('searchbox', { name: 'Buscar un juego' }),
      'circuit',
    );
    await waitFor(() =>
      expect(
        rowsNow().rows.every((r) => /circuit/i.test(r.library!.title)),
      ).toBe(true),
    );
    const held = rowsNow().rows.find((r) => r.will === 'held')!;
    await allOf();
    const table = within(await grid());
    const ticked = () =>
      table
        .getAllByRole('row')
        .filter((r) => r.getAttribute('aria-selected') === 'true').length;
    const box = () =>
      table.getByRole('checkbox', { name: `Elegir ${held.library!.title}` });
    expect(box()).toBeDisabled();
    expect(ticked()).toBe(rowsNow().takeable);
    expect(count()).toBe(ticked());
    // Asked for by itself, it was not among the ticked ones.
    const row = await openTitle(held.library!.title);
    await user.click(row.getByRole('button', { name: 'Volver a copiarlo' }));
    await waitFor(() =>
      expect(
        rowsNow().rows.find((r) => r.library!.id === held.library!.id)!.will,
      ).toBe('copy'),
    );
    await idle();
    expect(box()).not.toBeChecked();
    expect(count()).toBe(ticked());
  });

  it('one that was chosen before it was removed can be copied again', async () => {
    await byWill(/^Lo quitaste \d/, 'held');
    const row = rowsNow().rows.find((r) => r.goes === 'picked')!;
    const table = within(await grid());
    await user.click(
      table.getByRole('checkbox', { name: `Elegir ${row.library!.title}` }),
    );
    await user.click(foot().getByRole('button', { name: /^Volver a copiar/ }));
    await waitFor(() =>
      expect(
        rowsNow().rows.some((r) => r.library!.id === row.library!.id),
      ).toBe(false),
    );
  });

  it('it says how many removed ones are no longer so', async () => {
    await byWill(/^Lo quitaste \d/, 'held');
    const { held } = rowsNow();
    await allOf();
    await user.click(foot().getByRole('button', { name: 'No llevarlos más' }));
    await waitFor(() => expect(rowsNow().held).toBe(0));
    // One of them was chosen.
    expect(said()).toHaveTextContent(
      new RegExp(
        `^1 juego ya no se llevará a Mi Anbernic\\. No se ha borrado nada\\. ${held - 1} juegos ya no salen en «Lo quitaste»`,
      ),
    );
    expect(said()).not.toHaveTextContent('no cambia nada');
  });

  it('another version that is there is said, and not that this one is cut', async () => {
    await byWill(/^Por decidir \d/, 'decide');
    const other = rowsNow().rows.filter((r) => r.instead !== null);
    const [whole, cut] = [false, true].map((c) =>
      other.find((r) => r.library!.incomplete === c)!,
    );
    let row = await openTitle(whole!.library!.title);
    expect(
      row.getByText(
        new RegExp(
          `en Mi Anbernic ya hay otra copia u otra versión de este juego: ${whole!.library!.title} \\(Europe\\)\\.`,
        ),
      ),
    ).toBeVisible();
    expect(row.queryByText(/parece incompleta/)).toBeNull();
    expect(row.getByRole('button', { name: 'Tener los dos' })).toBeEnabled();
    await user.click(row.getByRole('button', { name: 'Tener los dos' }));
    await waitFor(() =>
      expect(
        rowsNow().rows.some((r) => r.library!.id === whole!.library!.id),
      ).toBe(false),
    );
    row = await openTitle(cut!.library!.title);
    expect(row.getByText(/parece incompleta/)).toBeVisible();
    expect(row.queryByRole('button', { name: 'Tener los dos' })).toBeNull();
  });

  it('each reason is a sentence with the keyboard', async () => {
    await one({ both: 'same-name' });
    const table = await grid();
    act(() => table.focus());
    await user.keyboard('{ArrowDown}{Enter}');
    expect(await within(table).findByText(/se llaman igual\./)).toBeVisible();
    const keep = within(table).getByRole('button', {
      name: 'Quedarme con el que hay',
    });
    for (let i = 0; i < 12 && document.activeElement !== keep; i += 1)
      await user.tab();
    expect(keep).toHaveFocus();
  });
});
