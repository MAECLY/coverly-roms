import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import App from '@/App';
import { Toaster } from '@/components/ui/toaster';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { createMockBackend, MOCK_LIBRARY_HOME } from '@/ipc/mock/mockBackend';
import { useCollectionsStore } from '@/stores/collectionsStore';
import { useCollectionsUiStore } from '@/stores/collectionsUiStore';
import { useFilterStore } from '@/stores/filterStore';
import { resetLibraryStore, useLibraryStore } from '@/stores/libraryStore';
import {
  resetMyLibraryStore,
  useMyLibraryStore,
} from '@/stores/myLibraryStore';
import { resetNavStore } from '@/stores/navStore';
import { resetSettingsStore } from '@/stores/settingsStore';
import { useSelectionStore } from '@/stores/selectionStore';
import { useViewStore } from '@/stores/viewStore';
import { stubLayout } from '@/test/layout';

let unstub: () => void = () => {};

async function openShowcase() {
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
  await waitFor(() =>
    expect(useCollectionsStore.getState().library).not.toBeNull(),
  );
  await screen.findAllByRole('gridcell');
  act(() => useViewStore.getState().setPrefs({ view: 'showcase' }));
  return screen.findByRole('grid', { name: /Vitrina/ });
}

const shelfNames = (grid: HTMLElement) =>
  [...grid.querySelectorAll<HTMLElement>('[data-shelf-key]')].map((el) =>
    el.getAttribute('data-shelf-key')!,
  );

describe('the Vitrina (tanda 3.3 §9.7)', () => {
  beforeEach(() => {
    // «Añadidos recientemente» counts back from the real clock.
    setBackend(
      createMockBackend({ delayMs: 0, now: Math.floor(Date.now() / 1000) }),
    );
    resetLibraryStore();
    resetMyLibraryStore();
    resetSettingsStore();
    resetNavStore();
    useFilterStore.getState().reset();
    useSelectionStore.getState().select(null);
    unstub = stubLayout(1440, 2400);
  });
  afterEach(() => {
    unstub();
    act(() => {
      useViewStore.getState().setPrefs({ view: 'covers' });
      useViewStore.getState().setScope({ kind: 'all' });
      useCollectionsStore.getState().reset();
      useCollectionsUiStore.setState({ dialog: null, gridOpen: false });
      useFilterStore.getState().reset();
    });
    resetNavStore();
    setBackend(null);
  });

  it('default_shelves_render_in_order', async () => {
    const grid = await openShowcase();
    const fav = useCollectionsStore
      .getState()
      .collections.find((c) => c.system_key === 'favorites')!.id;
    await waitFor(() =>
      expect(shelfNames(grid)).toEqual([
        'continue',
        'recent',
        `collection:${fav}`,
        'art:missingCover',
        'collection:c-rpg',
      ]),
    );
    const favShelf = grid.querySelector(
      `[data-shelf-key="collection:${fav}"]`,
    )!;
    expect(
      favShelf.querySelectorAll('[role="gridcell"][data-entry-id]'),
    ).toHaveLength(3);
  });

  it('empty_shelf_folds_to_one_line', async () => {
    const grid = await openShowcase();
    const fav = useCollectionsStore
      .getState()
      .collections.find((c) => c.system_key === 'favorites')!.id;
    act(() =>
      useCollectionsStore.setState((s) => ({
        collections: s.collections.map((c) =>
          c.id === fav ? { ...c, members: [] } : c,
        ),
      })),
    );
    const favShelf = await waitFor(() => {
      const el = grid.querySelector<HTMLElement>(
        `[data-shelf-key="collection:${fav}"]`,
      );
      expect(el).toHaveTextContent(
        'Marca un juego con la estrella para verlo aquí',
      );
      return el!;
    });
    const recent = grid.querySelector<HTMLElement>(
      '[data-shelf-key="recent"]',
    )!;
    // Header (32) plus one line (48), not a full tile row.
    expect(favShelf.style.height).toBe('80px');
    expect(parseFloat(recent.style.height)).toBeGreaterThan(80);
  });

  it('hero_only_with_background', async () => {
    await openShowcase();
    expect(document.querySelector('.showcase-hero')).toBeNull();
    // The newest recent game gets a background: it becomes the hero.
    act(() => {
      const st = useLibraryStore.getState();
      const view = st.view!;
      const recent = [...view.entries]
        .filter((e) => e.added !== undefined)
        .sort((a, b) => b.added! - a.added!)[0]!;
      const entries = view.entries.map((e) =>
        e.id === recent.id
          ? { ...e, art: { ...e.art, background: 'present' as const } }
          : e,
      );
      useLibraryStore.setState({ view: { ...view, entries } });
    });
    const hero = await waitFor(() => {
      const el = document.querySelector<HTMLElement>('.showcase-hero');
      expect(el).not.toBeNull();
      return el!;
    });
    await userEvent.click(
      within(hero).getByRole('button', { name: 'Ver ficha' }),
    );
    expect(useViewStore.getState().fullSheet).not.toBeNull();
  });

  it('missing_cover_hides_when_none', async () => {
    const grid = await openShowcase();
    await waitFor(() => expect(shelfNames(grid)).toContain('art:missingCover'));
    act(() => {
      const st = useLibraryStore.getState();
      const view = st.view!;
      const entries = view.entries.map((e) => ({
        ...e,
        art: { ...e.art, cover: 'present' as const },
      }));
      useLibraryStore.setState({ view: { ...view, entries } });
    });
    await waitFor(() =>
      expect(shelfNames(grid)).not.toContain('art:missingCover'),
    );
  });

  it('see_all_opens_scope', async () => {
    let grid = await openShowcase();
    const seeAll = (key: string) =>
      within(
        grid.querySelector<HTMLElement>(`[data-shelf-key="${key}"]`)!,
      ).getByRole('button', { name: /Ver/ });
    await waitFor(() => expect(shelfNames(grid)).toContain('collection:c-rpg'));
    fireEvent.click(seeAll('collection:c-rpg'));
    expect(useViewStore.getState().scope).toEqual({
      kind: 'collection',
      id: 'c-rpg',
    });
    expect(useViewStore.getState().prefs.view).toBe('covers');

    act(() => {
      useViewStore.getState().setScope({ kind: 'all' });
      useViewStore.getState().setPrefs({ view: 'showcase' });
    });
    grid = await screen.findByRole('grid', { name: /Vitrina/ });
    fireEvent.click(seeAll('recent'));
    expect(useViewStore.getState().scope).toEqual({ kind: 'recent' });

    act(() => {
      useViewStore.getState().setScope({ kind: 'all' });
      useViewStore.getState().setPrefs({ view: 'showcase' });
    });
    grid = await screen.findByRole('grid', { name: /Vitrina/ });
    fireEvent.click(seeAll('art:missingCover'));
    expect(useFilterStore.getState().filters.art).toBe('missing-cover');
  });

  it('add_remove_move_shelf', async () => {
    const grid = await openShowcase();
    // «Seguir jugando» (tanda C) leads, then the 3.3 shelves.
    await waitFor(() => expect(shelfNames(grid)).toHaveLength(5));
    // Move RPG pendientes up with the menu.
    await userEvent.click(
      screen.getByRole('button', {
        name: 'Opciones del estante RPG pendientes',
      }),
    );
    await userEvent.click(
      await screen.findByRole('menuitem', { name: 'Subir' }),
    );
    await waitFor(() => expect(shelfNames(grid)[3]).toBe('collection:c-rpg'));
    // Alt+↓ on its menu button moves it back down.
    fireEvent.keyDown(
      screen.getByRole('button', {
        name: 'Opciones del estante RPG pendientes',
      }),
      { key: 'ArrowDown', altKey: true },
    );
    await waitFor(() => expect(shelfNames(grid)[4]).toBe('collection:c-rpg'));
    // Removing a collection's shelf unpins it.
    await userEvent.click(
      screen.getByRole('button', {
        name: 'Opciones del estante RPG pendientes',
      }),
    );
    await userEvent.click(
      await screen.findByRole('menuitem', {
        name: 'Quitar de la Vitrina (deja de estar fijada)',
      }),
    );
    await waitFor(() =>
      expect(shelfNames(grid)).not.toContain('collection:c-rpg'),
    );
    expect(
      useCollectionsStore.getState().collections.find((c) => c.id === 'c-rpg')!
        .pinned,
    ).toBe(false);
    // «Añadir estante» offers it again and pins it.
    await userEvent.click(
      screen.getByRole('button', { name: 'Añadir estante' }),
    );
    await userEvent.click(
      await screen.findByRole('menuitem', { name: 'Para la Anbernic' }),
    );
    await waitFor(() =>
      expect(shelfNames(grid)).toContain('collection:c-anbernic'),
    );
    expect(
      useCollectionsStore
        .getState()
        .collections.find((c) => c.id === 'c-anbernic')!.pinned,
    ).toBe(true);
  });

  it('per_shelf_sort', async () => {
    const grid = await openShowcase();
    await waitFor(() => expect(shelfNames(grid)[1]).toBe('recent'));
    const recent = grid.querySelector<HTMLElement>(
      '[data-shelf-key="recent"]',
    )!;
    const view = useLibraryStore.getState().view!;
    const added = [
      ...recent.querySelectorAll<HTMLElement>(
        '[role="gridcell"][data-entry-id]',
      ),
    ].map((el) => view.entries[Number(el.dataset.entryId)]!.added!);
    expect(added.length).toBeGreaterThan(1);
    // Newest first, whatever the view's own sort is.
    expect(added).toEqual([...added].sort((a, b) => b - a));
  });

  it('continue_shelf_newest_played_first_without_completed', async () => {
    const grid = await openShowcase();
    await waitFor(() => expect(shelfNames(grid)[0]).toBe('continue'));
    const shelf = grid.querySelector<HTMLElement>(
      '[data-shelf-key="continue"]',
    )!;
    const view = useLibraryStore.getState().view!;
    const facts = useCollectionsStore.getState().facts;
    const played = [
      ...shelf.querySelectorAll<HTMLElement>(
        '[role="gridcell"][data-entry-id]',
      ),
    ].map((el) => facts[view.entries[Number(el.dataset.entryId)]!.game_id!]!);
    expect(played.length).toBeGreaterThan(1);
    expect(played.every((f) => f.play?.status !== 'completed')).toBe(true);
    const last = played.map((f) => f.play!.last_played!);
    expect(last).toEqual([...last].sort((a, b) => b - a));
    expect(shelf).toHaveTextContent('Seguir jugando');
  });
});
