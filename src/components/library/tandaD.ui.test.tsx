/** Tanda D in the filter panel and the rule editor (spec §8.4). */
import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import type { GameFactsView } from '@/ipc/collectionTypes';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend } from '@/ipc/mock/mockBackend';
import type { LibraryView } from '@/ipc/types';
import { computeFacets, EMPTY_FILTERS } from '@/lib/filters';
import { buildGames } from '@/lib/games';
import { useCollectionsStore } from '@/stores/collectionsStore';
import { useFilterStore } from '@/stores/filterStore';

import { RuleEditor } from './collections/RuleEditor';
import { FilterPanel } from './FilterPanel';

let view: LibraryView;
let facts: Record<string, GameFactsView>;

const wrap = (el: React.ReactNode) =>
  render(<I18nProvider locale="es">{el}</I18nProvider>);

beforeEach(async () => {
  const b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    storage: null,
    library: 'two-roots',
  });
  setBackend(b);
  view = await b.openMyLibrary();
  const [a, c, d] = view.entries.filter((e) => e.game_id);
  facts = {
    [a!.game_id!]: {
      tags: [],
      variants: [],
      ra: { state: 'has-achievements', pending: true, complete: false },
      integrity: { status: 'bad', stale: false, missing: 0, changed: 0 },
    },
    [c!.game_id!]: {
      tags: [],
      variants: [],
      ra: { state: 'has-achievements', pending: false, complete: true },
      integrity: { status: 'good', stale: false, missing: 0, changed: 0 },
    },
    [d!.game_id!]: {
      tags: [],
      variants: [],
      integrity: { stale: true, missing: 1, changed: 0 },
    },
  };
});
afterEach(() => {
  act(() => {
    useFilterStore.getState().reset();
    useCollectionsStore.getState().reset();
  });
  setBackend(null);
});

const facetsOf = (v: LibraryView) =>
  computeFacets(v.entries, [], EMPTY_FILTERS, (e) =>
    e.game_id ? facts[e.game_id] : undefined,
  );

describe('filter panel (tanda D)', () => {
  it('facets_only_in_library_mode', () => {
    const { unmount } = wrap(
      <FilterPanel view={view} facets={facetsOf(view)} />,
    );
    const ach = screen.getByRole('group', { name: 'Logros' });
    const integ = screen.getByRole('group', { name: 'Integridad' });
    // A value shows when a game has it; «Sin comprobar» always does.
    const names = (g: HTMLElement) =>
      within(g)
        .getAllByRole('checkbox')
        .map((c) => (c as HTMLInputElement).value);
    expect(names(ach)).toEqual(['has', 'pending', 'complete', 'unchecked']);
    expect(names(integ)).toEqual(['good', 'bad', 'unchecked', 'missing']);
    unmount();
    const { library: _drop, ...folder } = view;
    void _drop;
    wrap(<FilterPanel view={folder} facets={facetsOf(view)} />);
    expect(screen.queryByRole('group', { name: 'Logros' })).toBeNull();
    expect(screen.queryByRole('group', { name: 'Integridad' })).toBeNull();
  });

  it('pending_facet_filters', async () => {
    wrap(<FilterPanel view={view} facets={facetsOf(view)} />);
    await userEvent.click(
      screen.getByRole('checkbox', { name: /Con logros pendientes/ }),
    );
    await userEvent.click(screen.getByRole('checkbox', { name: /Defectuoso/ }));
    const f = useFilterStore.getState().filters;
    expect(f.achievements).toEqual(['pending']);
    expect(f.integrity).toEqual(['bad']);
  });

  it('a_chosen_value_stays_to_be_taken_off', () => {
    act(() => useFilterStore.getState().toggleIntegrity('changed'));
    wrap(<FilterPanel view={view} facets={facetsOf(view)} />);
    expect(screen.getByRole('checkbox', { name: /Cambiados/ })).toBeChecked();
  });
});

describe('rule editor (tanda D)', () => {
  it('rule_editor_offers_new_fields', async () => {
    act(() => useCollectionsStore.setState({ facts }));
    wrap(
      <RuleEditor
        view={view}
        games={buildGames(view.entries, {}).games}
        onClose={() => undefined}
      />,
    );
    await userEvent.click(
      screen.getByRole('button', { name: 'Añadir condición' }),
    );
    const field = screen.getByRole('combobox', { name: 'Campo' });
    await userEvent.selectOptions(field, 'Logros');
    const pick = screen.getByRole('combobox', {
      name: 'Añadir valor a Logros',
    });
    expect(within(pick).getAllByRole('option')).toHaveLength(7);
    await userEvent.selectOptions(pick, 'Con logros pendientes');
    await waitFor(() =>
      expect(screen.getByText('Coincide 1 juego')).toBeInTheDocument(),
    );
    // Achievements do not come from the sheet: no note about it.
    expect(screen.queryByText(/salen de la ficha/)).toBeNull();
    await userEvent.selectOptions(field, 'Integridad');
    await userEvent.selectOptions(
      screen.getByRole('combobox', { name: 'Añadir valor a Integridad' }),
      'Faltan archivos',
    );
    await waitFor(() =>
      expect(screen.getByText('Coincide 1 juego')).toBeInTheDocument(),
    );
  });
});
