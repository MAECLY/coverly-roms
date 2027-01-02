import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import App from '@/App';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, type MockBackend } from '@/ipc/mock/mockBackend';
import type { MockDevicesScenario } from '@/ipc/mock/mockDevices';
import type {
  OverviewCell,
  OverviewLine,
  OverviewPage,
  OverviewQuery,
} from '@/ipc/types';
import { OVERVIEW_CELLS } from '@/ipc/types';
import { useAllDevicesStore } from '@/stores/allDevicesStore';
import { resetDevicesStore, useDevicesStore } from '@/stores/devicesStore';
import { resetLibraryStore } from '@/stores/libraryStore';
import { resetMyLibraryStore } from '@/stores/myLibraryStore';
import { resetNavStore, useNavStore } from '@/stores/navStore';
import { stubLayout } from '@/test/layout';

let unstub: () => void;
let b: MockBackend;
const store = useAllDevicesStore.getState;
const DAY = 86_400;

function reset() {
  resetNavStore();
  resetDevicesStore();
  resetMyLibraryStore();
  resetLibraryStore();
  store().reset();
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
  devices: MockDevicesScenario = 'six',
  answer?: (
    q: OverviewQuery,
    offset: number,
    limit: number,
    token: number | null,
  ) => OverviewPage,
  locale: 'es' | 'en' = 'es',
) {
  b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    storage: null,
    devices,
  });
  if (answer) b.devicesOverview = async (...a) => answer(...a);
  setBackend(b);
  useNavStore.getState().openDevices();
  render(
    <I18nProvider locale={locale}>
      <App />
    </I18nProvider>,
  );
  await waitFor(() => expect(store().page).not.toBeNull());
}
const device = (id: string, last_read_at: number | null = 1, maybe = 0) => ({
  id,
  nickname: id.toUpperCase(),
  icon: '',
  last_read_at,
  maybe,
  unsettled: 0,
  skipped_links: [] as string[],
  unknown_folders: [] as string[],
  off: [] as string[],
});
const line = (n: number, cells: OverviewCell[] = ['same']): OverviewLine => ({
  game: `g${n}`,
  device_game: null,
  system_id: 'snes',
  title: `Juego ${n}`,
  cells,
});
const page = (over: Partial<OverviewPage> = {}): OverviewPage => ({
  token: 1,
  devices: [device('a')],
  rows: [line(0)],
  total: 1,
  systems: [['snes', 1]],
  ...over,
});
const grid = () => screen.findByRole('grid', { name: /dispositivos|devices/ });
const active = (g: HTMLElement) =>
  document.getElementById(g.getAttribute('aria-activedescendant')!)!;
const show = (value: string) =>
  fireEvent.change(screen.getByRole('combobox', { name: 'Mostrar' }), {
    target: { value },
  });

describe('all the devices in one table', () => {
  it.each(['es', 'en'] as const)(
    '%s: each state has its own words, for the eye and for a reader',
    async (locale) => {
      await open(
        'two',
        () =>
          page({
            rows: OVERVIEW_CELLS.map((c, i) => line(i, [c])),
            total: OVERVIEW_CELLS.length,
          }),
        locale,
      );
      const cells = within(await grid()).getAllByRole('gridcell');
      const names = cells.map((c) => c.getAttribute('aria-label')!);
      expect(new Set(names.map((n) => n.split(', ')[2])).size).toBe(
        OVERVIEW_CELLS.length,
      );
      OVERVIEW_CELLS.forEach((c, i) => {
        const said = names[i]!.split(', ')[2]!;
        expect(names[i]).toBe(`Juego ${i}, A, ${said}`);
        expect(cells[i]!.textContent).toBe(c === 'blank' ? '' : said);
      });
      const of = (c: OverviewCell) => cells[OVERVIEW_CELLS.indexOf(c)]!;
      const notThere = locale === 'es' ? 'No está' : 'Not there';
      expect(of('not-there')).toHaveTextContent(notThere);
      for (const c of ['never-read', 'compare-again', 'unsure'] as const) {
        expect(of(c)).not.toHaveTextContent(notThere);
        // Without a mark: an empty one would say that it is not there.
        expect(of(c).querySelector('svg')).toBeNull();
      }
    },
  );

  it('a head says when it was read', async () => {
    const now = Math.floor(Date.now() / 1000);
    await open('two', () =>
      page({
        devices: [
          device('a', now),
          device('b', now - 40 * DAY),
          device('c', null),
        ],
        rows: [line(0, ['same', 'same', 'never-read'])],
      }),
    );
    const heads = within(await grid()).getAllByRole('columnheader');
    expect(heads.map((h) => h.getAttribute('aria-label'))).toEqual([
      null,
      'A, Leído hoy',
      expect.stringMatching(/^B, Leído el \d+ /),
      'C, Sin leer',
    ]);
  });

  it('six devices, and only one', async () => {
    await open('six');
    expect(await grid()).toHaveAttribute('aria-colcount', '7');
    act(() => useNavStore.getState().closeDevices());
    b.devicesOverview = async () => page();
    act(() => useNavStore.getState().openDevices());
    await waitFor(async () =>
      expect(await grid()).toHaveAttribute('aria-colcount', '2'),
    );
  });

  it('the arrows move by cell and Enter opens its device on that game', async () => {
    await open('three');
    const g = await grid();
    const title = store().page!.rows[2]!.title;
    for (const key of ['ArrowDown', 'ArrowDown', 'ArrowRight', 'ArrowRight'])
      fireEvent.keyDown(g, { key });
    expect(active(g)).toHaveAccessibleName(
      expect.stringContaining(`${title}, Mi Ayaneo, `),
    );
    fireEvent.keyDown(g, { key: 'Home' });
    expect(active(g)).toHaveAttribute('role', 'rowheader');
    fireEvent.keyDown(g, { key: 'Enter' });
    expect(useNavStore.getState().screen).toBe('devices');
    fireEvent.keyDown(g, { key: 'End' });
    fireEvent.keyDown(g, { key: 'ArrowLeft' });
    fireEvent.keyDown(g, { key: 'Enter' });
    expect(useNavStore.getState()).toMatchObject({
      screen: 'device',
      deviceId: 'dev-2',
    });
    await waitFor(() =>
      expect(useDevicesStore.getState().query.text).toBe(title),
    );
    // And back, to the same cell.
    fireEvent.click(
      await screen.findByRole('button', { name: 'Todos los dispositivos' }),
    );
    expect(active(await grid())).toHaveAccessibleName(
      expect.stringContaining(`${title}, Mi Ayaneo, `),
    );
  });

  it('back from a device the keys go on from the same cell', async () => {
    await open('three');
    const g = await grid();
    act(() => g.focus());
    for (const key of ['ArrowDown', 'ArrowRight', 'Enter'])
      fireEvent.keyDown(g, { key });
    expect(useNavStore.getState().screen).toBe('device');
    fireEvent.click(
      await screen.findByRole('button', { name: 'Todos los dispositivos' }),
    );
    expect(await grid()).toHaveFocus();
  });

  it('a search that finds again keeps the keys', async () => {
    await open('three');
    act(() => (document.activeElement as HTMLElement | null)?.blur());
    const search = screen.getByRole('searchbox', { name: 'Buscar un juego' });
    act(() => search.focus());
    fireEvent.change(search, { target: { value: 'zzzz' } });
    await screen.findByText('Ningún juego coincide');
    fireEvent.change(search, { target: { value: '' } });
    await grid();
    expect(search).toHaveFocus();
  });

  it('a cell that its device does not show opens it without the search', async () => {
    await open('two', () =>
      page({
        devices: [{ ...device('dev-1'), off: ['snes'] }, device('dev-2')],
        rows: [line(0, ['system-off', 'same']), line(1, ['same', 'blank'])],
        total: 2,
      }),
    );
    const enter = async (row: number, column: number) => {
      act(() => useNavStore.getState().openDevices());
      act(() => store().setAt({ row, column }));
      fireEvent.keyDown(await grid(), { key: 'Enter' });
      const { deviceId, deviceText } = useNavStore.getState();
      return [deviceId, deviceText];
    };
    expect(await enter(0, 0)).toEqual(['dev-1', '']);
    // Of that system too, whatever the cell says.
    expect(await enter(1, 0)).toEqual(['dev-1', '']);
    expect(await enter(1, 1)).toEqual(['dev-2', '']);
    expect(await enter(0, 1)).toEqual(['dev-2', 'Juego 0']);
  });

  it('back from a device it is where it was scrolled to', async () => {
    await open('six');
    const body = (await grid()).parentElement!;
    body.scrollTop = 320;
    fireEvent.scroll(body);
    act(() => useNavStore.getState().openDevice('dev-1'));
    act(() => useNavStore.getState().closeDevice());
    expect((await grid()).parentElement!.scrollTop).toBe(320);
    // Other rows, from the first one.
    show('different');
    await waitFor(() => expect(store().scroll.top).toBe(0));
    expect((await grid()).parentElement!.scrollTop).toBe(0);
  });

  it('a search without results can be taken off', async () => {
    await open('three');
    const search = screen.getByRole('searchbox', { name: 'Buscar un juego' });
    fireEvent.change(search, { target: { value: 'zzzz' } });
    expect(await screen.findByText('Ningún juego coincide')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Quitar filtros' }));
    await grid();
    expect(screen.getByRole('searchbox')).toHaveValue('');
  });

  it('what was just typed goes with the filters', async () => {
    await open('three', (q) =>
      q.only === 'all'
        ? page({ devices: [device('a', null)] })
        : page({ devices: [device('a', null)], rows: [], total: 0 }),
    );
    show('in:a');
    const clear = await screen.findByRole('button', { name: 'Quitar filtros' });
    vi.useFakeTimers();
    try {
      fireEvent.change(screen.getByRole('searchbox'), {
        target: { value: 'zzzz' },
      });
      fireEvent.click(clear);
      expect(screen.getByRole('searchbox')).toHaveValue('');
      act(() => void vi.advanceTimersByTime(1000));
    } finally {
      vi.useRealTimers();
    }
    await grid();
    expect(store().query).toEqual({ system: null, text: '', only: 'all' });
  });

  it('«En ningún dispositivo» says what it does not know', async () => {
    await open('three', () =>
      page({
        devices: [device('a', 1, 2), device('b', 1, 0), device('c', null)],
        rows: [line(0, ['not-there', 'not-there', 'never-read'])],
      }),
    );
    await grid();
    expect(screen.queryByText('C está sin leer.')).toBeNull();
    show('nowhere');
    expect(await screen.findByText('C está sin leer.')).toBeVisible();
    expect(screen.getByText('2 juegos pueden estar en A.')).toBeVisible();
    expect(screen.queryByText(/en B\./)).toBeNull();
  });

  it('the other filters say what they leave out', async () => {
    await open('three', () =>
      page({
        devices: [
          { ...device('a', 1, 2), unsettled: 1 },
          { ...device('b', 1, 3), unsettled: 4 },
        ],
        rows: [line(0, ['same', 'same'])],
      }),
    );
    await grid();
    expect(screen.queryByText(/puede/)).toBeNull();
    show('in:b');
    expect(
      await screen.findByText('3 juegos pueden estar en B.'),
    ).toBeVisible();
    expect(screen.queryByText(/en A\./)).toBeNull();
    show('only-on-devices');
    expect(
      await screen.findByText('1 juego de A puede estar en la biblioteca.'),
    ).toBeVisible();
    expect(
      screen.getByText('4 juegos de B pueden estar en la biblioteca.'),
    ).toBeVisible();
  });

  it('the links that were not read are told in every filter', async () => {
    await open('three', () =>
      page({
        devices: [
          { ...device('a'), skipped_links: ['Roms/GBA'] },
          { ...device('b'), skipped_links: ['x', 'y'] },
          device('c'),
        ],
        rows: [line(0, ['not-there', 'not-there', 'not-there'])],
      }),
    );
    const one =
      'A tiene un enlace sin leer (Roms/GBA): sus juegos pueden salir como «No está».';
    expect(await screen.findByText(one)).toBeVisible();
    expect(
      screen.getByText(
        'B tiene 2 enlaces sin leer (x, y): sus juegos pueden salir como «No está».',
      ),
    ).toBeVisible();
    show('different');
    expect(screen.getByText(one)).toBeVisible();
  });

  it('the folders that nobody knows are told in every filter', async () => {
    await open('three', () =>
      page({
        devices: [
          { ...device('a'), unknown_folders: ['Mis juegos'] },
          { ...device('b'), unknown_folders: ['x', 'y'] },
        ],
        rows: [line(0, ['not-there', 'not-there'])],
      }),
    );
    const one =
      'A tiene una carpeta que no reconocemos (Mis juegos): sus juegos pueden salir como «No está».';
    expect(await screen.findByText(one)).toBeVisible();
    expect(
      screen.getByText(
        'B tiene 2 carpetas que no reconocemos (x, y): sus juegos pueden salir como «No está».',
      ),
    ).toBeVisible();
    show('different');
    expect(screen.getByText(one)).toBeVisible();
  });

  it('a device that was not read is not told as empty', async () => {
    await open('three', () =>
      page({ devices: [device('a', null)], rows: [], total: 0, systems: [] }),
    );
    show('in:a');
    expect(await screen.findByText('A está sin leer.')).toBeVisible();
    show('nowhere');
    expect(
      await screen.findByText('Todavía no se ha leído ningún dispositivo.'),
    ).toBeVisible();
  });

  it('without devices it says so', async () => {
    await open('two', () =>
      page({ devices: [], rows: [], total: 0, systems: [] }),
    );
    expect(screen.queryByRole('grid')).toBeNull();
    expect(screen.queryByRole('searchbox')).toBeNull();
    fireEvent.click(screen.getAllByRole('button', { name: 'Inicio' })[0]!);
    expect(useNavStore.getState().screen).toBe('main');
  });

  it('the filter of a device that was forgotten is taken off', async () => {
    let devices = [device('a'), device('b')];
    await open('two', () =>
      page({
        devices,
        rows: [
          line(
            0,
            devices.map(() => 'same' as const),
          ),
        ],
      }),
    );
    await act(() => store().setQuery({ only: { in: 'b' } }));
    devices = [device('a')];
    await act(() => store().refresh());
    expect(store().query.only).toBe('all');
  });
});

describe('the way to it', () => {
  it.each([
    ['one', false],
    ['two', true],
  ] as const)('with %s', async (_, there) => {
    b = createMockBackend({
      delayMs: 0,
      now: FIXTURE_NOW,
      storage: null,
      devices: 'two',
    });
    const list = b.listDevices.bind(b);
    b.listDevices = async () => {
      const view = await list();
      return there ? view : { ...view, devices: view.devices.slice(0, 1) };
    };
    setBackend(b);
    render(
      <I18nProvider locale="es">
        <App />
      </I18nProvider>,
    );
    await screen.findByRole('button', { name: 'Añadir dispositivo' });
    const see = screen.queryByRole('button', { name: 'Ver todos' });
    expect(see !== null).toBe(there);
    if (!see) return;
    fireEvent.click(see);
    await grid();
    fireEvent.click(screen.getByRole('button', { name: 'Inicio' }));
    expect(useNavStore.getState().screen).toBe('main');
  });
});

describe('the pages are of one table', () => {
  const many = (token: number, offset: number, limit: number) =>
    page({
      token,
      total: 1000,
      rows: Array.from({ length: Math.min(limit, 1000 - offset) }, (_, i) => ({
        ...line(offset + i),
        title: `t${token}-${offset + i}`,
      })),
    });
  const tables = () =>
    new Set(store().page!.rows.map((r) => r.title.split('-')[0]));

  it('one that was built again is asked for from the top', async () => {
    let token = 1;
    await open('two', (_, offset, limit) => many(token, offset, limit));
    await waitFor(() => expect(store().page!.rows.length).toBe(200));
    token = 2;
    await act(() => store().more());
    expect(store().page!.rows).toHaveLength(400);
    expect([...tables()]).toEqual(['t2']);
  });

  it('two are never joined, even if it changes each time', async () => {
    let token = 0;
    await open('two', (_, offset, limit) => many(++token, offset, limit));
    await act(() => store().more());
    await act(() => store().more());
    expect(tables().size).toBe(1);
  });

  it('a page that is late for its filter is not joined to the next one', async () => {
    let hold: (() => void) | null = null;
    await open('two', () => page());
    b.devicesOverview = async (q, offset, limit) => {
      const of = many(q.text === '' ? 1 : 2, offset, limit);
      if (q.text !== '' && offset === 0)
        await new Promise<void>((r) => (hold = r));
      // The same table: only its filter is another.
      return { ...of, token: 1 };
    };
    await act(() => store().refresh());
    expect(store().page!.rows).toHaveLength(200);
    let found!: Promise<void>;
    act(() => void (found = store().setQuery({ text: 'x' })));
    await waitFor(() => expect(hold).not.toBeNull());
    // The rows of before are still there, and the scroll asks for more.
    await act(() => store().more());
    expect([...tables()]).toEqual(['t1']);
    expect(store().page!.rows).toHaveLength(200);
    act(() => hold!());
    await act(() => found);
    expect([...tables()]).toEqual(['t2']);
    await act(() => store().more());
    expect(store().page!.rows.length).toBeGreaterThanOrEqual(400);
    expect([...tables()]).toEqual(['t2']);
  });

  it('the rows of a filter that failed do not go after the ones of before', async () => {
    await open('two', () => page());
    b.devicesOverview = async (q, offset, limit) => {
      if (q.text !== '' && offset === 0) throw new Error('busy');
      return { ...many(q.text === '' ? 1 : 2, offset, limit), token: 1 };
    };
    await act(() => store().refresh());
    await act(() => store().setQuery({ text: 'x' }));
    expect(store().error).not.toBeNull();
    await act(() => store().more());
    expect([...tables()]).toEqual(['t1']);
    expect(store().page!.rows).toHaveLength(200);
  });

  it('a page that comes after an error takes it off', async () => {
    await open('two', (_, offset, limit) => many(1, offset, limit));
    const good = b.devicesOverview;
    b.devicesOverview = () => Promise.reject(new Error('busy'));
    await act(() => store().more());
    expect(store().error).not.toBeNull();
    b.devicesOverview = good;
    await act(() => store().more());
    expect(store().page!.rows).toHaveLength(400);
    expect(store().error).toBeNull();
  });

  it('two games with one title are not the same one', async () => {
    const hack = (id: string): OverviewLine => ({
      ...line(0),
      game: null,
      device_game: id,
    });
    let rows = [hack('x'), hack('y')];
    await open('two', () => page({ rows, total: rows.length }));
    act(() => store().setAt({ row: 1, column: 0 }));
    rows = [line(1), hack('x'), hack('y')];
    await act(() => store().refresh());
    expect(store().at).toEqual({ row: 2, column: 0 });
  });

  it('the second copy of a game keeps the keys when nothing changes', async () => {
    await open('two');
    await act(() => store().setQuery({ only: 'only-on-devices' }));
    const { rows } = store().page!;
    const ids = rows.map((r) => r.device_game);
    expect(new Set(ids).size).toBe(ids.length);
    const row = rows.findIndex((r) => r.cells[0] === 'blank');
    expect(row).toBeGreaterThan(0);
    act(() => store().setAt({ row, column: 1 }));
    await act(() => store().refresh());
    expect(store().at).toEqual({ row, column: 1 });
  });

  it('the active row follows its game when the table changes', async () => {
    let first = 0;
    await open('two', () =>
      page({
        rows: [0, 1, 2, 3].slice(first).map((n) => line(n)),
        total: 4 - first,
      }),
    );
    act(() => store().setAt({ row: 2, column: 0 }));
    first = 1;
    await act(() => store().refresh());
    expect(store().at).toEqual({ row: 1, column: 0 });
  });
});
