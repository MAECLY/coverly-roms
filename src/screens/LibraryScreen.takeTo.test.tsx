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

import es from '../../locales/es/ui.json';

import App from '@/App';
import { Toaster } from '@/components/ui/toaster';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, type MockBackend } from '@/ipc/mock/mockBackend';
import type { MockDevicesScenario } from '@/ipc/mock/mockDevices';
import { useCollectionsStore } from '@/stores/collectionsStore';
import { resetDeviceChoiceStore } from '@/stores/deviceChoiceStore';
import { resetDevicesStore } from '@/stores/devicesStore';
import { resetLibraryStore, useLibraryStore } from '@/stores/libraryStore';
import {
  resetMyLibraryStore,
  useMyLibraryStore,
} from '@/stores/myLibraryStore';
import { resetNavStore, useNavStore } from '@/stores/navStore';
import { useSelectionStore } from '@/stores/selectionStore';
import { useViewStore } from '@/stores/viewStore';
import { stubLayout } from '@/test/layout';

let b: MockBackend;
let unstub: () => void;
const user = userEvent.setup();

function reset() {
  resetLibraryStore();
  resetMyLibraryStore();
  resetNavStore();
  resetDevicesStore();
  resetDeviceChoiceStore();
  useSelectionStore.getState().select(null);
  useCollectionsStore.getState().reset();
  useViewStore.getState().setScope({ kind: 'all' });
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

async function open(devices: MockDevicesScenario) {
  b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    storage: null,
    library: 'two-roots',
    devices,
  });
  setBackend(b);
  render(
    <I18nProvider locale="es">
      <App />
      <Toaster />
    </I18nProvider>,
  );
  await act(async () => {
    await useMyLibraryStore.getState().load();
    const { roots } = useMyLibraryStore.getState().home!;
    await useMyLibraryStore.getState().openRoot(roots[0]!.id);
  });
  await waitFor(() => expect(useLibraryStore.getState().status).toBe('ready'));
  await screen.findAllByRole('gridcell');
}
const entryOf = (tile: HTMLElement) =>
  useLibraryStore.getState().view!.entries[
    Number(tile.getAttribute('data-entry-id'))
  ]!;
async function menuOf(tile: HTMLElement) {
  fireEvent.click(tile);
  fireEvent.contextMenu(tile);
  return within(
    await screen.findByRole('menu', { name: 'Acciones del juego' }),
  );
}
/** The first tile whose game has, or has not, an update or a DLC. */
async function tileWith(parts: boolean): Promise<HTMLElement> {
  for (const tile of screen.getAllByRole('gridcell')) {
    const games = [entryOf(tile).game_id!];
    const { games: found } = await b.deviceChoice('dev-1', { games });
    if (found[0]!.items.length > 0 === parts) return tile;
  }
  throw new Error('no such game');
}

describe('«Llevar a…» in the library', () => {
  it('it is there with one game and with many', async () => {
    await open('chosen');
    const tile = await tileWith(true);
    const ask = vi.spyOn(b, 'deviceChoice');
    // With several devices, which one.
    const menu = await menuOf(tile);
    await user.click(menu.getByRole('menuitem', { name: 'Llevar a' }));
    await user.click(
      await screen.findByRole('menuitem', { name: 'Mi Anbernic' }),
    );
    // There is something to say: the panel, on the device's screen.
    expect(
      await screen.findByRole('heading', { name: 'Llevar 1 juego' }),
    ).toBeVisible();
    expect(ask).toHaveBeenCalledWith('dev-1', {
      games: [expect.any(String)],
    });
    expect(useNavStore.getState().deviceId).toBe('dev-1');
    await user.click(screen.getByRole('button', { name: 'Cancelar' }));
    await user.click(await screen.findByRole('button', { name: 'Biblioteca' }));

    const [first, second] = await screen.findAllByRole('gridcell');
    fireEvent.click(first!);
    fireEvent.click(second!, { metaKey: true });
    const bar = within(screen.getByRole('toolbar', { name: /2 / }));
    await user.click(bar.getByRole('button', { name: 'Llevar a' }));
    ask.mockClear();
    await user.click(
      await screen.findByRole('menuitem', { name: 'Mi Anbernic' }),
    );
    await waitFor(() => expect(ask).toHaveBeenCalled());
    const [, of] = ask.mock.calls[0]!;
    expect('games' in of && of.games).toHaveLength(2);
  });

  it('it is not there without devices', async () => {
    await open('none');
    const [first, second] = screen.getAllByRole('gridcell');
    const menu = await menuOf(first!);
    expect(menu.queryByRole('menuitem', { name: /^Llevar/ })).toBeNull();
    await user.keyboard('{Escape}');
    fireEvent.click(second!, { metaKey: true });
    const bar = within(await screen.findByRole('toolbar', { name: /2 / }));
    expect(bar.queryByRole('button', { name: /^Llevar/ })).toBeNull();
  });

  it('a disk that is away does not block it', async () => {
    await open('offline');
    const view = useLibraryStore.getState().view!;
    act(() =>
      useLibraryStore.setState({
        view: {
          ...view,
          locations: view.locations.map((l) => ({ ...l, state: 'offline' })),
        },
      }),
    );
    const menu = await menuOf(screen.getAllByRole('gridcell')[0]!);
    expect(
      menu.getByRole('menuitem', { name: 'Añadir a colección…' }),
    ).toHaveAttribute('aria-disabled', 'true');
    // One device: it is named, and there is nothing to open.
    const take = menu.getByRole('menuitem', { name: 'Llevar a Mi Anbernic' });
    expect(take).not.toHaveAttribute('aria-disabled');
  });

  it('games without parts are added at once', async () => {
    await open('offline');
    const tile = await tileWith(false);
    const pick = vi.spyOn(b, 'pickDeviceGames');
    const menu = await menuOf(tile);
    await user.click(
      menu.getByRole('menuitem', { name: 'Llevar a Mi Anbernic' }),
    );
    await waitFor(() =>
      expect(pick).toHaveBeenCalledWith('dev-1', {
        games: [expect.any(String)],
        take: true,
      }),
    );
    // Said as it is, and the library stays open.
    expect(
      await screen.findByText(/Todavía no se ha copiado nada\.$/),
    ).toBeVisible();
    expect(useNavStore.getState().screen).toBe('main');
  });

  it('a system that is off says so, and nothing is chosen', async () => {
    await open('offline');
    const tile = await tileWith(true);
    const { system_id } = (
      await b.deviceChoice('dev-1', { games: [entryOf(tile).game_id!] })
    ).games[0]!;
    await b.updateDevice('dev-1', {
      systems: [{ system_id, accepted: false, emulator: null, folder: null }],
    });
    const pick = vi.spyOn(b, 'pickDeviceGames');
    const menu = await menuOf(tile);
    await user.click(
      menu.getByRole('menuitem', { name: 'Llevar a Mi Anbernic' }),
    );
    expect(
      await screen.findByText(
        'No se lleva: quitaste su sistema de Mi Anbernic.',
      ),
    ).toBeVisible();
    expect(pick).not.toHaveBeenCalled();
  });

  it('one that fails says why', async () => {
    await open('offline');
    b.deviceChoice = () =>
      Promise.reject(Object.assign(new Error('x'), { code: 'busy' }));
    const pick = vi.spyOn(b, 'pickDeviceGames');
    const menu = await menuOf(screen.getAllByRole('gridcell')[0]!);
    await user.click(
      menu.getByRole('menuitem', { name: 'Llevar a Mi Anbernic' }),
    );
    expect(await screen.findByText(es.errors.busy)).toBeVisible();
    expect(pick).not.toHaveBeenCalled();
  });
});
