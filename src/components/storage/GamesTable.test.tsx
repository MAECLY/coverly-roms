import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { TooltipProvider } from '@/components/ui/tooltip';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { createMockBackend } from '@/ipc/mock/mockBackend';
import type { MockLibraryScenario } from '@/ipc/mock/mockLibraryDb';
import type { GameStorage, PartSize, StorageView } from '@/ipc/types';
import { formatDecimalSize } from '@/lib/format';
import {
  resetMyLibraryStore,
  useMyLibraryStore,
} from '@/stores/myLibraryStore';
import { resetStorageStore, useStorageStore } from '@/stores/storageStore';
import { stubLayout } from '@/test/layout';

import { GamesSection } from './GamesSection';

const GB = 1_000_000_000;
const part = (
  p: PartSize['part'],
  gb: number,
  over: Partial<PartSize> = {},
): PartSize => ({ part: p, bytes: gb * GB, files: 1, shared: 0, ...over });

async function open(
  patch?: (v: StorageView) => StorageView,
  library: MockLibraryScenario = 'two-locations',
) {
  setBackend(createMockBackend({ delayMs: 0, storage: null, library }));
  await useMyLibraryStore.getState().load();
  await useStorageStore.getState().load();
  if (patch) useStorageStore.setState((s) => ({ view: patch(s.view!) }));
  const onMove = vi.fn();
  const onShow = vi.fn();
  const page = document.createElement('div');
  page.dataset.page = '';
  document.body.append(page);
  render(
    <I18nProvider locale="es">
      <TooltipProvider>
        <GamesSection scroller={page} onMove={onMove} onShow={onShow} />
      </TooltipProvider>
    </I18nProvider>,
    { container: page },
  );
  return { onMove, onShow };
}

/** Three games of the first location, whatever the mock has. */
const three = (v: StorageView): StorageView => {
  const [a, b] = v.locations;
  const game = (id: string, over: Partial<GameStorage>): GameStorage => ({
    id,
    title: id,
    system_id: 'switch',
    root_id: a!.root.id,
    rel_path: id,
    kind: 'folder',
    bytes: GB,
    parts: [part('base', 1)],
    measured: true,
    ...over,
  });
  return {
    ...v,
    games: [
      game('Beta', { bytes: 2 * GB, parts: [part('base', 2)] }),
      game('Alfa', {
        bytes: 9 * GB,
        parts: [
          part('base', 5),
          part('updates', 0, { files: 0 }),
          part('mods', 1),
          part('cheats', 1),
          part('art', 2, { shared: GB }),
        ],
      }),
      game('Gamma', { system_id: 'snes', root_id: b!.root.id }),
    ],
  };
};

const grid = () => screen.getByRole('grid', { name: 'Juegos' });
const titles = () =>
  within(grid())
    .getAllByRole('row')
    .slice(1)
    .map((r) => r.querySelector('[data-title]')?.textContent);

describe('GamesTable', () => {
  let unstub = () => {};
  beforeEach(() => {
    unstub = stubLayout(1000, 800);
    resetStorageStore();
    resetMyLibraryStore();
  });
  afterEach(() => {
    unstub();
    vi.restoreAllMocks();
    setBackend(null);
  });

  it('sorts_by_size_by_default_and_by_header', async () => {
    await open(three);
    expect(titles()).toEqual(['Alfa', 'Beta', 'Gamma']);
    const size = screen.getByRole('columnheader', { name: /Tamaño/ });
    expect(size).toHaveAttribute('aria-sort', 'descending');
    await userEvent.click(within(size).getByRole('button'));
    expect(titles()).toEqual(['Gamma', 'Beta', 'Alfa']);
    const title = screen.getByRole('columnheader', { name: /^Juego/ });
    await userEvent.click(within(title).getByRole('button', { name: 'Juego' }));
    expect(title).toHaveAttribute('aria-sort', 'ascending');
    expect(titles()).toEqual(['Alfa', 'Beta', 'Gamma']);
  });

  it('filters_by_system_and_location', async () => {
    await open(three);
    const system = screen.getByRole('combobox', { name: 'Sistema' });
    await userEvent.selectOptions(system, 'snes');
    expect(titles()).toEqual(['Gamma']);
    await userEvent.selectOptions(system, '');
    await userEvent.selectOptions(
      screen.getByRole('combobox', { name: 'Ubicación' }),
      'Macintosh HD',
    );
    expect(titles()).toEqual(['Alfa', 'Beta']);
    await userEvent.type(
      screen.getByRole('searchbox', { name: 'Buscar un juego' }),
      'zzz',
    );
    expect(screen.queryByRole('grid')).toBeNull();
    await userEvent.click(
      screen.getByRole('button', { name: 'Quitar filtros' }),
    );
    expect(titles()).toHaveLength(3);
  });

  it('selection_survives_filter_and_shows_total', async () => {
    const { onMove } = await open(three);
    await userEvent.click(
      screen.getByRole('checkbox', { name: 'Elegir Alfa' }),
    );
    await userEvent.click(
      screen.getByRole('checkbox', { name: 'Elegir Beta' }),
    );
    await userEvent.selectOptions(
      screen.getByRole('combobox', { name: 'Sistema' }),
      'snes',
    );
    const bar = screen.getByRole('region', { name: 'Selección' });
    expect(bar).toHaveTextContent('2 juegos elegidos');
    expect(bar).toHaveTextContent('11 GB');
    await userEvent.click(
      within(bar).getByRole('button', { name: 'Mover a…' }),
    );
    expect([...onMove.mock.calls[0]![0]].sort()).toEqual(['Alfa', 'Beta']);
    await userEvent.click(
      within(bar).getByRole('button', { name: 'Quitar selección' }),
    );
    expect(screen.queryByRole('region', { name: 'Selección' })).toBeNull();
  });

  it('the header picks every game shown, and only those', async () => {
    await open(three);
    await userEvent.selectOptions(
      screen.getByRole('combobox', { name: 'Sistema' }),
      'switch',
    );
    const all = screen.getByRole('checkbox', {
      name: 'Elegir los que se ven',
    });
    await userEvent.click(all);
    expect([...useStorageStore.getState().selected].sort()).toEqual([
      'Alfa',
      'Beta',
    ]);
    await userEvent.click(all);
    expect(useStorageStore.getState().selected.size).toBe(0);
  });

  it('shift_picks_the_range', async () => {
    await open(three);
    const user = userEvent.setup();
    await user.click(screen.getByRole('checkbox', { name: 'Elegir Alfa' }));
    await user.keyboard('{Shift>}');
    await user.click(screen.getByRole('checkbox', { name: 'Elegir Gamma' }));
    await user.keyboard('{/Shift}');
    expect(useStorageStore.getState().selected.size).toBe(3);
  });

  it('row_opens_parts_and_hides_zero_parts', async () => {
    const { onShow } = await open(three);
    await userEvent.click(
      screen.getByRole('button', { name: 'Desglose de Alfa' }),
    );
    const parts = screen.getByRole('table', { name: 'Desglose de Alfa' });
    expect(
      within(parts)
        .getAllByRole('rowheader')
        .map((x) => x.textContent),
    ).toEqual(['Juego base', 'Mods y trucos', 'Arte']);
    // mods_and_cheats_are_one_line
    expect(
      within(parts).getByRole('row', { name: /Mods y trucos/ }),
    ).toHaveTextContent('2 GB');
    // shared_bytes_are_explained
    expect(
      screen.getByText(/1 GB los usa también otro juego/),
    ).toBeInTheDocument();
    await userEvent.click(
      screen.getByRole('button', { name: 'Mostrar en la biblioteca' }),
    );
    expect(onShow.mock.calls[0]![0]).toMatchObject({ id: 'Alfa' });
  });

  it('a game not measured yet says what to do', async () => {
    await open((v) => {
      const w = three(v);
      return {
        ...w,
        games: w.games.map((g) => ({ ...g, measured: false, parts: [] })),
      };
    });
    await userEvent.click(
      screen.getByRole('button', { name: 'Desglose de Alfa' }),
    );
    expect(
      screen.getByText('Verifica la ubicación para ver el desglose.'),
    ).toBeInTheDocument();
  });

  it('twelve_thousand_rows_render_under_100_nodes', async () => {
    await open(undefined, 'twelve-thousand');
    expect(useStorageStore.getState().view!.games.length).toBeGreaterThan(
      12_000,
    );
    const rows = within(grid()).getAllByRole('row').length;
    expect(rows).toBeGreaterThan(5);
    expect(rows).toBeLessThan(100);
    expect(Number(grid().getAttribute('aria-rowcount'))).toBeGreaterThan(
      12_000,
    );
  });

  it('keyboard_moves_selects_and_opens', async () => {
    await open(three);
    const user = userEvent.setup();
    grid().focus();
    await user.keyboard('{ArrowDown} ');
    expect([...useStorageStore.getState().selected]).toEqual(['Beta']);
    await user.keyboard('{Shift>}{ArrowDown}{/Shift}');
    expect(useStorageStore.getState().selected.size).toBe(2);
    await user.keyboard('{Home}{Enter}');
    expect(
      screen.getByRole('table', { name: 'Desglose de Alfa' }),
    ).toBeInTheDocument();
    const active = grid().getAttribute('aria-activedescendant')!;
    expect(document.getElementById(active)).toHaveTextContent('Alfa');
    await user.keyboard('{Enter}');
    expect(
      screen.queryByRole('table', { name: 'Desglose de Alfa' }),
    ).toBeNull();
  });

  it('systems add up and lead to their games', async () => {
    await open(three);
    await userEvent.click(screen.getByRole('radio', { name: 'Sistemas' }));
    const table = screen.getByRole('table', { name: 'Sistemas' });
    const rows = within(table).getAllByRole('row').slice(1);
    const { view } = useStorageStore.getState();
    const sizes = new Map<string, number>();
    for (const s of view!.systems)
      sizes.set(s.system_id, (sizes.get(s.system_id) ?? 0) + s.bytes);
    const [id, bytes] = [...sizes].sort((a, b) => b[1] - a[1])[0]!;
    expect(rows).toHaveLength(sizes.size);
    expect(rows[0]).toHaveTextContent(formatDecimalSize(bytes, 'es'));
    await userEvent.click(within(rows[0]!).getByRole('button'));
    await waitFor(() => expect(useStorageStore.getState().system).toBe(id));
    expect(screen.getByRole('radio', { name: 'Juegos' })).toBeChecked();
  });

  it('the arrows work after a click on a row', async () => {
    await open(three);
    const user = userEvent.setup();
    await user.click(screen.getByRole('checkbox', { name: 'Elegir Alfa' }));
    expect(grid()).toHaveFocus();
    await user.keyboard('{ArrowDown} ');
    expect([...useStorageStore.getState().selected].sort()).toEqual([
      'Alfa',
      'Beta',
    ]);
    await user.click(screen.getByRole('button', { name: 'Desglose de Gamma' }));
    expect(grid()).toHaveFocus();
  });

  it('the active row is always one that is there', async () => {
    await open(undefined, 'twelve-thousand');
    const page = document.querySelector('[data-page]')!;
    act(() => {
      page.scrollTop = 200_000;
      page.dispatchEvent(new Event('scroll'));
    });
    const active = grid().getAttribute('aria-activedescendant')!;
    expect(document.getElementById(active)).not.toBeNull();
  });

  it('a location without games says so', async () => {
    await open((v) => {
      const w = three(v);
      const [first] = w.locations;
      return {
        ...w,
        systems: w.systems.filter((s) => s.root_id === first!.root.id),
      };
    });
    await userEvent.click(screen.getByRole('radio', { name: 'Sistemas' }));
    await userEvent.selectOptions(
      screen.getByRole('combobox', { name: 'Ubicación' }),
      'TinyExt',
    );
    expect(
      screen.getByText('Esta ubicación no tiene juegos.'),
    ).toBeInTheDocument();
    await userEvent.click(
      screen.getByRole('button', { name: 'Quitar filtros' }),
    );
    expect(screen.getByRole('table', { name: 'Sistemas' })).toBeInTheDocument();
  });
});
