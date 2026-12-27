import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import App from '@/App';
import { Toaster } from '@/components/ui/toaster';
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
      return { entries: [], ticket: nextTicket };
    }),
    undoRemoveLibraryImage: vi.fn(async (_g: number, ticket: number) => {
      list = [...list, gone.get(ticket)!];
      return [];
    }),
  });
  setBackend(backend);
}

async function openImages() {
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
