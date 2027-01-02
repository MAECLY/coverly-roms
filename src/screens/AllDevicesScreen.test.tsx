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
});
const line = (n: number, cells: OverviewCell[] = ['same']): OverviewLine => ({
  game: `g${n}`,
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
    expect(search).toHaveValue('');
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
