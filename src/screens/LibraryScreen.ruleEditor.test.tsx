import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import App from '@/App';
import { Toaster } from '@/components/ui/toaster';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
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
  await waitFor(() =>
    expect(useCollectionsStore.getState().library).not.toBeNull(),
  );
  await waitFor(() =>
    expect(
      Object.keys(useCollectionsStore.getState().facts).length,
    ).toBeGreaterThan(0),
  );
  await screen.findAllByRole('gridcell');
}

async function openEditor() {
  act(() => useCollectionsUiStore.getState().open({ kind: 'rules' }));
  return screen.findByRole('dialog', { name: 'Nueva colección inteligente' });
}

const countOf = (dialog: HTMLElement) =>
  Number(
    (dialog.querySelector('[data-rule-count]')!.textContent ?? '').replace(
      /\D/g,
      '',
    ),
  );

describe('smart collection rule editor (tanda 3.3 §9.5)', () => {
  beforeEach(() => {
    setBackend(createMockBackend({ delayMs: 0, now: FIXTURE_NOW }));
    resetLibraryStore();
    resetMyLibraryStore();
    resetSettingsStore();
    resetNavStore();
    useFilterStore.getState().reset();
    useSelectionStore.getState().select(null);
    unstub = stubLayout(1200, 800);
  });
  afterEach(() => {
    unstub();
    act(() => {
      useCollectionsStore.getState().reset();
      useCollectionsUiStore.setState({ dialog: null, gridOpen: false });
      useFilterStore.getState().reset();
      if (useViewStore.getState().filtersOpen)
        useViewStore.getState().toggleFilters();
    });
    resetNavStore();
    setBackend(null);
  });

  async function addSystemClause(dialog: HTMLElement) {
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Añadir condición' }),
    );
    const select = within(dialog).getByRole('combobox', {
      name: 'Añadir valor a Sistema',
    });
    const first = within(select).getAllByRole('option')[1]!;
    await userEvent.selectOptions(select, first);
    return first.textContent!;
  }

  it('live_count_updates_debounced_and_announced', async () => {
    await openLibrary();
    const dialog = await openEditor();
    const live = dialog.querySelector('[data-rule-count]')!;
    expect(live).toHaveAttribute('aria-live', 'polite');
    const all = countOf(dialog);
    expect(all).toBeGreaterThan(0);
    await addSystemClause(dialog);
    // Not yet: the count waits for the editing to settle.
    expect(countOf(dialog)).toBe(all);
    await waitFor(() => expect(countOf(dialog)).toBeLessThan(all));
    expect(countOf(dialog)).toBeGreaterThan(0);
  });

  it('live_count_leaves_hidden_games_out', async () => {
    await openLibrary();
    let dialog = await openEditor();
    const all = countOf(dialog);
    act(() => useCollectionsUiStore.getState().close());
    // One more game goes to Ocultos: the editor counts one fewer, like
    // the saved collection will (decision 3).
    const hiddenNow = new Set(
      useCollectionsStore
        .getState()
        .collections.find((c) => c.system_key === 'hidden')?.members ?? [],
    );
    const target = useLibraryStore
      .getState()
      .view!.entries.find((e) => e.game_id && !hiddenNow.has(e.game_id))!;
    act(() =>
      useCollectionsStore.setState((s) => ({
        collections: s.collections.map((c) =>
          c.system_key === 'hidden'
            ? { ...c, members: [...(c.members ?? []), target.game_id!] }
            : c,
        ),
      })),
    );
    dialog = await openEditor();
    expect(countOf(dialog)).toBe(all - 1);
    // «Mostrar ocultos» counts it again.
    act(() => useCollectionsUiStore.getState().close());
    act(() => useCollectionsStore.getState().setShowHidden(true));
    dialog = await openEditor();
    expect(countOf(dialog)).toBeGreaterThanOrEqual(all);
    act(() => useCollectionsStore.getState().setShowHidden(false));
  });

  it('is_not_toggle_changes_count', async () => {
    await openLibrary();
    const dialog = await openEditor();
    const all = countOf(dialog);
    await addSystemClause(dialog);
    await waitFor(() => expect(countOf(dialog)).toBeLessThan(all));
    const inSystem = countOf(dialog);
    await userEvent.selectOptions(
      within(dialog).getByRole('combobox', { name: 'Condición' }),
      'not',
    );
    await waitFor(() => expect(countOf(dialog)).toBe(all - inSystem));
  });

  it('sheet_note_counts_games_with_facts', async () => {
    await openLibrary();
    const dialog = await openEditor();
    expect(within(dialog).queryByText(/salen de la ficha/)).toBeNull();
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Añadir condición' }),
    );
    await userEvent.selectOptions(
      within(dialog).getByRole('combobox', { name: 'Campo' }),
      'year',
    );
    const note = await within(dialog).findByText(/salen de la ficha/);
    const [withFacts, total] = (note.textContent!.match(/[\d.]+/g) ?? []).map(
      (n) => Number(n.replace(/\./g, '')),
    );
    expect(withFacts).toBeGreaterThan(0);
    expect(withFacts).toBeLessThan(total!);
  });

  it('save_filter_prefills_and_names_dropped_parts', async () => {
    await openLibrary();
    act(() => {
      useFilterStore.getState().setQuery('mario');
      useFilterStore.getState().setArt('missing-cover');
      if (!useViewStore.getState().filtersOpen)
        useViewStore.getState().toggleFilters();
    });
    await userEvent.click(
      await screen.findByRole('button', {
        name: 'Guardar este filtro como colección',
      }),
    );
    const dialog = await screen.findByRole('dialog', {
      name: 'Nueva colección inteligente',
    });
    expect(within(dialog).getByText('Sin portada')).toBeInTheDocument();
    expect(
      within(dialog).getByText('No se guardan: la búsqueda'),
    ).toBeInTheDocument();
    await userEvent.type(
      within(dialog).getByRole('textbox', { name: 'Nombre' }),
      'Por arreglar',
    );
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Crear' }),
    );
    await waitFor(() =>
      expect(
        useCollectionsStore
          .getState()
          .collections.find((c) => c.name === 'Por arreglar')?.rule,
      ).toEqual({ v: 1, all: [{ field: 'art', in: ['missing-cover'] }] }),
    );
  });

  it('unreadable_rule_is_readonly', async () => {
    await openLibrary();
    const smart = useCollectionsStore
      .getState()
      .collections.find((c) => c.kind === 'smart')!;
    act(() =>
      useCollectionsUiStore.getState().open({
        kind: 'rules',
        collection: { ...smart, rule_unreadable: true },
      }),
    );
    const dialog = await screen.findByRole('dialog');
    expect(
      within(dialog).getByText('Regla de una versión más nueva de Coverly'),
    ).toBeInTheDocument();
    expect(
      within(dialog).getByRole('textbox', { name: 'Nombre' }),
    ).toHaveAttribute('readonly');
    expect(
      within(dialog).queryByRole('button', { name: 'Guardar' }),
    ).toBeNull();
    expect(
      within(dialog).queryByRole('button', { name: 'Añadir condición' }),
    ).toBeNull();
  });
});
