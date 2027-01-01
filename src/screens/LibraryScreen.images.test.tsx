import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import App from '@/App';
import { Toaster, toast } from '@/components/ui/toaster';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend, type Backend } from '@/ipc/backend';
import { BackendError } from '@/ipc/errors';
import type { LibraryImage } from '@/ipc/imageTypes';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, MOCK_LIBRARY_HOME } from '@/ipc/mock/mockBackend';
import type { LibraryView } from '@/ipc/types';
import { useImagesStore } from '@/stores/imagesStore';
import { resetLibraryStore, useLibraryStore } from '@/stores/libraryStore';
import {
  resetMyLibraryStore,
  useMyLibraryStore,
} from '@/stores/myLibraryStore';
import { resetNavStore } from '@/stores/navStore';
import { useSelectionStore } from '@/stores/selectionStore';
import { resetSettingsStore } from '@/stores/settingsStore';
import { useViewStore } from '@/stores/viewStore';
import { stubLayout } from '@/test/layout';

let unstub: () => void = () => {};
let backend: Backend;
let list: LibraryImage[];
let nextTicket: number;
/** The images only Coverly keeps: no job has them once removed. */
let kept: Set<string>;

const view = () => useLibraryStore.getState().view as LibraryView;
const DAY = 86_400;
const now = () => Math.floor(Date.now() / 1000);
const same = (a: LibraryImage) => (b: LibraryImage) =>
  a.entry === b.entry && a.slot === b.slot;

/** The mock library, with these images in it. */
function fakeImages() {
  const real = createMockBackend({ delayMs: 0, now: FIXTURE_NOW });
  const gone = new Map<number, LibraryImage>();
  nextTicket = 0;
  kept = new Set();
  backend = Object.assign(Object.create(real) as Backend, {
    countLibraryImages: async () => list.filter((i) => i.mine).length,
    libraryImages: async () => [...list],
    libraryImage: async (_g: number, entry: number, slot: string) =>
      list.find((i) => i.entry === entry && i.slot === slot)!,
    libraryImageThumb: async () => new Uint8Array([1]),
    readEntryArt: async () => new Uint8Array([1]),
    removeLibraryImage: vi.fn(async (_g: number, entry: number, slot) => {
      const image = list.find((i) => i.entry === entry && i.slot === slot)!;
      list = list.filter((i) => i !== image);
      nextTicket += 1;
      gone.set(nextTicket, image);
      const in_jobs = !kept.has(`${entry}:${slot}`);
      return { entries: [], ticket: nextTicket, in_jobs };
    }),
    undoRemoveLibraryImage: vi.fn(async (_g: number, ticket: number) => {
      list = [...list, gone.get(ticket)!];
      return [];
    }),
  });
  setBackend(backend);
}

async function openLibrary() {
  render(
    <I18nProvider locale="es">
      <App />
      <Toaster />
    </I18nProvider>,
  );
  await useMyLibraryStore.getState().load();
  const root = useMyLibraryStore
    .getState()
    .home!.roots.find((r) => r.path === MOCK_LIBRARY_HOME)!;
  await useMyLibraryStore.getState().openRoot(root.id);
  await waitFor(() => expect(useLibraryStore.getState().status).toBe('ready'));
}

async function openImages() {
  await openLibrary();
  await userEvent.click(
    await screen.findByRole('button', { name: /^Imágenes/ }),
  );
  return screen.findByRole('region', { name: 'Imágenes' });
}

const tiles = () => [...document.querySelectorAll<HTMLElement>('[data-image]')];
const keys = () => tiles().map((x) => x.dataset.image);

describe('the images screen', () => {
  beforeEach(() => {
    URL.createObjectURL = vi.fn(() => 'blob:x');
    URL.revokeObjectURL = vi.fn();
    list = [
      // prettier-ignore
      { entry: 0, slot: 'cover', mine: true, source: 'libretro', added_at: now(), width: 700, height: 1000, bytes: 1000, format: 'png' },
      // prettier-ignore
      { entry: 0, slot: 'logo', mine: true, source: 'upload', added_at: now(), width: 800, height: 300, bytes: 2000, format: 'png' },
      { entry: 1, slot: 'cover', mine: true, added_at: now() - 3 * DAY },
      { entry: 2, slot: 'cover', mine: false },
    ];
    fakeImages();
    resetLibraryStore();
    resetMyLibraryStore();
    resetSettingsStore();
    resetNavStore();
    useSelectionStore.getState().select(null);
    // A viewer an earlier test left open offers its way back.
    toast.dismiss();
    unstub = stubLayout(1200, 800);
  });
  afterEach(() => {
    unstub();
    act(() => {
      useImagesStore.getState().reset();
      useViewStore.getState().setScope({ kind: 'all' });
      useViewStore.getState().closeDrawer();
    });
    resetNavStore();
    setBackend(null);
  });

  it('shows what the user added, by day, and every image when asked', async () => {
    const region = await openImages();
    await waitFor(() =>
      expect(keys()).toEqual(['0:cover', '0:logo', '1:cover']),
    );
    expect(within(region).getByRole('heading', { name: /^Hoy/ })).toBeVisible();
    expect(screen.getByText('3 imágenes en 2 juegos')).toBeVisible();
    await userEvent.click(screen.getByRole('radio', { name: 'Todas' }));
    await waitFor(() => expect(keys()).toContain('2:cover'));
  });

  it('filters by type, and offers to clear when nothing is left', async () => {
    await openImages();
    await waitFor(() => expect(tiles()).toHaveLength(3));
    await userEvent.click(screen.getByRole('radio', { name: /^Logos/ }));
    await waitFor(() => expect(keys()).toEqual(['0:logo']));
    await userEvent.type(
      screen.getByRole('searchbox', { name: 'Buscar un juego' }),
      'zzzz',
    );
    expect(
      await screen.findByText('Ninguna imagen con estos filtros'),
    ).toBeVisible();
    await userEvent.click(
      screen.getByRole('button', { name: 'Quitar los filtros' }),
    );
    await waitFor(() => expect(tiles()).toHaveLength(3));
    expect(screen.getByRole('searchbox')).toHaveValue('');
  });

  it('is one tab stop, and the arrows go from image to image', async () => {
    await openImages();
    await waitFor(() => expect(tiles()).toHaveLength(3));
    expect(tiles().filter((x) => x.tabIndex === 0)).toHaveLength(1);
    act(() => tiles()[0]!.focus());
    await userEvent.keyboard('{ArrowRight}');
    expect(document.activeElement).toHaveAttribute('data-image', '0:logo');
    await userEvent.keyboard('{End}');
    expect(document.activeElement).toHaveAttribute('data-image', '1:cover');
  });

  it('opens an image with what is known, and never makes a source up', async () => {
    await openImages();
    await waitFor(() => expect(tiles()).toHaveLength(3));
    await userEvent.click(tiles()[1]!);
    const viewer = await screen.findByRole('dialog');
    expect(within(viewer).getByText('Archivo tuyo')).toBeVisible();
    expect(within(viewer).getByText('800 × 300')).toBeVisible();
    await userEvent.click(
      within(viewer).getByRole('button', { name: 'Imagen siguiente' }),
    );
    expect(await within(viewer).findByText('No se sabe')).toBeVisible();
    expect(within(viewer).queryByText('Tamaño')).toBeNull();
    await userEvent.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(document.activeElement).toHaveAttribute('data-image', '1:cover');
  });

  it('removes an image, goes on to the next, and brings it back', async () => {
    await openImages();
    await waitFor(() => expect(tiles()).toHaveLength(3));
    await userEvent.click(tiles()[0]!);
    const viewer = await screen.findByRole('dialog');
    await userEvent.click(
      within(viewer).getByRole('button', { name: 'Quitar' }),
    );
    await within(viewer).findByText('1 de 2');
    expect(useImagesStore.getState().viewing).toBe('0:logo');
    await userEvent.click(
      within(viewer).getByRole('button', { name: 'Recuperar' }),
    );
    await within(viewer).findByText('1 de 3');
    expect(useImagesStore.getState().viewing).toBe('0:cover');
    expect(list.some(same({ entry: 0, slot: 'cover', mine: true }))).toBe(true);
  });

  it('offers the way back outside when the last image goes', async () => {
    list = list.slice(0, 1);
    await openImages();
    await waitFor(() => expect(tiles()).toHaveLength(1));
    await userEvent.click(tiles()[0]!);
    await userEvent.click(
      await screen.findByRole('button', { name: 'Quitar' }),
    );
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    await userEvent.click(
      await screen.findByRole('button', { name: 'Recuperar' }),
    );
    await waitFor(() => expect(keys()).toEqual(['0:cover']));
  });

  it('says where to undo when something newer was written', async () => {
    backend.undoRemoveLibraryImage = () =>
      Promise.reject(new BackendError('nothing-to-undo'));
    await openImages();
    await waitFor(() => expect(tiles()).toHaveLength(3));
    await userEvent.click(tiles()[0]!);
    const viewer = await screen.findByRole('dialog');
    await userEvent.click(
      within(viewer).getByRole('button', { name: 'Quitar' }),
    );
    await userEvent.click(
      await within(viewer).findByRole('button', { name: 'Recuperar' }),
    );
    expect(
      await screen.findByText(/Deshazlos primero en Trabajos/),
    ).toBeVisible();
  });

  it('has a row per game, and a gap looks for its image', async () => {
    await openImages();
    await userEvent.click(screen.getByRole('radio', { name: 'Por juego' }));
    const grid = await screen.findByRole('grid', { name: 'Por juego' });
    expect(within(grid).getAllByRole('rowheader')).toHaveLength(2);
    const gap = within(grid).getAllByRole('button', { name: /^Buscar / })[0]!;
    const [entry, slot] = gap
      .closest<HTMLElement>('[data-cell]')!
      .dataset.cell!.split(':');
    expect(view().entries[Number(entry)]!.art[slot as 'cover']).toBe('missing');
    await userEvent.click(gap);
    await waitFor(() =>
      expect(useSelectionStore.getState().selectedId).toBe(Number(entry)),
    );
    expect(document.querySelector('.drawer')).not.toBeNull();
  });

  it('says an image was there only when that is known', async () => {
    list = [
      { entry: 0, slot: 'cover', mine: false, before: true },
      { entry: 1, slot: 'cover', mine: false },
    ];
    await openImages();
    await userEvent.click(await screen.findByRole('radio', { name: 'Todas' }));
    await waitFor(() => expect(tiles()).toHaveLength(2));
    const source = screen.getByRole('combobox', { name: 'Fuente' });
    expect(
      [...source.querySelectorAll('option')].map((o) => o.textContent),
    ).toEqual(['Todas', 'Ya estaba', 'No se sabe']);
    for (const [key, text] of [
      ['0:cover', 'Ya estaba'],
      ['1:cover', 'No se sabe'],
    ] as const) {
      await userEvent.click(tiles().find((x) => x.dataset.image === key)!);
      const viewer = await screen.findByRole('dialog');
      expect(within(viewer).getByText(text)).toBeVisible();
      await userEvent.keyboard('{Escape}');
      await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    }
  });

  it('is read again when a drive leaves, and drops a filter without images', async () => {
    await openImages();
    await waitFor(() => expect(tiles()).toHaveLength(3));
    act(() =>
      useImagesStore.getState().setFilters({
        source: 'upload',
        system: view().entries[0]!.system,
      }),
    );
    await waitFor(() => expect(keys()).toEqual(['0:logo']));
    // The images of entry 0 were on it; so was its system.
    const others = view().entries.filter(
      (e) => e.system !== view().entries[0]!.system,
    );
    list = [{ entry: others[0]!.id, slot: 'cover', mine: true }];
    act(() => {
      const v = view();
      useLibraryStore.setState({
        view: {
          ...v,
          locations: v.locations.map((l, i) =>
            i === 0 ? { ...l, state: 'offline' as const } : l,
          ),
        },
      });
    });
    await waitFor(() => expect(keys()).toEqual([`${others[0]!.id}:cover`]), {
      timeout: 3000,
    });
    expect(useImagesStore.getState().filters).toMatchObject({
      system: null,
      source: null,
    });
  });

  it('keeps the filter of a system whose number changed', async () => {
    await openImages();
    await waitFor(() => expect(tiles()).toHaveLength(3));
    const at = view().entries[0]!.system;
    act(() => useImagesStore.getState().setFilters({ system: at }));
    act(() => {
      const v = view();
      const systems = [...v.systems].reverse();
      const n = v.systems.length - 1;
      useLibraryStore.setState({
        view: {
          ...v,
          generation: v.generation + 1,
          systems,
          entries: v.entries.map((e) => ({ ...e, system: n - e.system })),
        },
      });
    });
    await waitFor(() => expect(tiles().length).toBeGreaterThan(0));
    expect(useImagesStore.getState().filters.system).toBe(
      view().systems.length - 1 - at,
    );
  });

  it('counts again after a change while it is closed', async () => {
    await openLibrary();
    const entry = () => screen.getByRole('button', { name: /^Imágenes/ });
    await waitFor(() => expect(entry()).toHaveTextContent('3'));
    list = [...list, { entry: 3, slot: 'cover', mine: true }];
    act(() => {
      const { id, art } = view().entries[3]!;
      useLibraryStore
        .getState()
        .applyArtUpdates(view().generation, [{ id, art }]);
    });
    await waitFor(() => expect(entry()).toHaveTextContent('4'), {
      timeout: 3000,
    });
  });

  it('gives the focus back to the gap when the panel closes', async () => {
    await openImages();
    await userEvent.click(screen.getByRole('radio', { name: 'Por juego' }));
    const grid = await screen.findByRole('grid', { name: 'Por juego' });
    const gap = within(grid).getAllByRole('button', { name: /^Buscar / })[0]!;
    const name = gap.getAttribute('aria-label')!;
    for (const how of ['button', 'Escape']) {
      await userEvent.click(within(grid).getByRole('button', { name }));
      const close = await screen.findByRole('button', {
        name: 'Cerrar detalles',
      });
      if (how === 'button') await userEvent.click(close);
      else {
        // It is on the slot the gap opened.
        await waitFor(() =>
          expect(document.querySelector('.drawer')).toContainElement(
            document.activeElement as HTMLElement,
          ),
        );
        await userEvent.keyboard('{Escape}');
      }
      await waitFor(() => expect(document.querySelector('.drawer')).toBeNull());
      await waitFor(() =>
        expect(within(grid).getByRole('button', { name })).toHaveFocus(),
      );
    }
  });

  it('gives the focus back to the image after «Ver el juego»', async () => {
    await openImages();
    await waitFor(() => expect(tiles()).toHaveLength(3));
    const see = async () => {
      await userEvent.click(tiles().at(-1)!);
      await userEvent.click(
        await screen.findByRole('button', { name: 'Ver el juego' }),
      );
      await waitFor(() =>
        expect(screen.queryByRole('region', { name: 'Imágenes' })).toBeNull(),
      );
      await waitFor(() =>
        expect(useViewStore.getState().fullSheet).not.toBeNull(),
      );
    };
    await see();
    await userEvent.keyboard('{Escape}');
    await waitFor(() =>
      expect(document.activeElement).toHaveAttribute('data-image', '1:cover'),
    );
    // Gone meanwhile: the screen itself.
    await see();
    list = list.filter((i) => i.entry !== 1);
    act(() =>
      useImagesStore.setState({
        images: useImagesStore.getState().images.filter((i) => i.entry !== 1),
      }),
    );
    await userEvent.keyboard('{Escape}');
    await waitFor(() =>
      expect(screen.getByRole('region', { name: 'Imágenes' })).toHaveFocus(),
    );
  });

  it('brings back every image only Coverly kept, and says they are nowhere else', async () => {
    kept = new Set(['0:cover', '0:logo']);
    await openImages();
    await waitFor(() => expect(tiles()).toHaveLength(3));
    await userEvent.click(tiles()[0]!);
    const viewer = await screen.findByRole('dialog');
    const press = (name: string) =>
      userEvent.click(within(viewer).getByRole('button', { name }));
    await press('Quitar');
    await within(viewer).findByText('1 de 2');
    expect(within(viewer).getByText(/No queda en Trabajos/)).toBeVisible();
    await press('Quitar');
    await within(viewer).findByText('1 de 1');
    await press('Recuperar');
    await within(viewer).findByText('1 de 2');
    await press('Recuperar');
    await within(viewer).findByText('1 de 3');
    expect(within(viewer).queryByText(/No queda en Trabajos/)).toBeNull();
  });

  it('says why a kept image cannot come back, without sending to Trabajos', async () => {
    kept = new Set(['0:cover']);
    backend.undoRemoveLibraryImage = () =>
      Promise.reject(new BackendError('nothing-to-undo'));
    await openImages();
    await waitFor(() => expect(tiles()).toHaveLength(3));
    await userEvent.click(tiles()[0]!);
    const viewer = await screen.findByRole('dialog');
    await userEvent.click(
      within(viewer).getByRole('button', { name: 'Quitar' }),
    );
    await userEvent.click(
      await within(viewer).findByRole('button', { name: 'Recuperar' }),
    );
    expect(
      await screen.findByText('Ya hay otra imagen en su lugar.'),
    ).toBeVisible();
    expect(screen.queryByText(/primero en Trabajos/)).toBeNull();
  });

  it('offers the way back when the viewer closes before the removal ends', async () => {
    const remove = backend.removeLibraryImage.bind(backend);
    let go: () => void = () => undefined;
    const wait = new Promise<void>((done) => (go = done));
    backend.removeLibraryImage = async (...args) => {
      await wait;
      return remove(...args);
    };
    await openImages();
    await waitFor(() => expect(tiles()).toHaveLength(3));
    await userEvent.click(tiles()[0]!);
    const viewer = await screen.findByRole('dialog');
    await userEvent.click(
      within(viewer).getByRole('button', { name: 'Quitar' }),
    );
    await userEvent.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    await act(async () => go());
    const back = await screen.findByRole('button', { name: 'Recuperar' });
    expect(screen.queryByRole('dialog')).toBeNull();
    await waitFor(() => expect(tiles()).toHaveLength(2));
    await userEvent.click(back);
    await waitFor(() => expect(tiles()).toHaveLength(3));
  });

  it('gives the place back to the library from the sidebar', async () => {
    await openImages();
    await userEvent.click(
      screen.getByRole('button', { name: /^Todos los juegos/ }),
    );
    await waitFor(() =>
      expect(screen.queryByRole('region', { name: 'Imágenes' })).toBeNull(),
    );
    expect(screen.getAllByRole('gridcell').length).toBeGreaterThan(0);
  });
});
