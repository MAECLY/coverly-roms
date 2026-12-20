// Tanda C interface (§8): tags in the sheet, bulk tagging, the tag
// manager, variant labels, the player section and the play import.
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import { getBackend, setBackend } from '@/ipc/backend';
import { createMockBackend, MOCK_LIBRARY_HOME } from '@/ipc/mock/mockBackend';
import type { PlayerView, VariantsView } from '@/ipc/playerTypes';
import type { EntryView, LibraryView } from '@/ipc/types';
import { computeFacets, EMPTY_FILTERS } from '@/lib/filters';
import { buildGames } from '@/lib/games';
import { parsePlayTime } from '@/lib/playTime';
import { useCollectionsStore } from '@/stores/collectionsStore';
import { resetLibraryStore, useLibraryStore } from '@/stores/libraryStore';
import {
  resetMyLibraryStore,
  useMyLibraryStore,
} from '@/stores/myLibraryStore';
import { useTagsStore } from '@/stores/tagsStore';

import { twoLocationView } from '@/test/twoLocations';

import { GameMenu } from './collections/GameMenu';
import { FilterPanel } from './FilterPanel';
import { GameLibraryBlock } from './player/GameLibraryBlock';
import { PlayerSection } from './player/PlayerSection';
import { PlayImportDialog } from './player/PlayImportDialog';
import type { GamePlayer } from './player/useGamePlayer';
import { TagChips } from './tags/TagChips';
import { TagManager } from './tags/TagManager';
import { TagsPopover } from './tags/TagsPopover';
import { VariantChips } from './VariantChips';

const wrap = (ui: ReactNode) =>
  render(<I18nProvider locale="es">{ui}</I18nProvider>);

async function openLibrary(): Promise<LibraryView> {
  await useMyLibraryStore.getState().load();
  const root = useMyLibraryStore
    .getState()
    .home!.roots.find((r) => r.path === MOCK_LIBRARY_HOME)!;
  await useMyLibraryStore.getState().openRoot(root.id);
  const view = useLibraryStore.getState().view!;
  await useCollectionsStore.getState().load(view.library!.id);
  await useTagsStore.getState().load();
  return view;
}

const online = (view: LibraryView) =>
  view.entries.filter(
    (e) => e.game_id && view.locations[e.location ?? 0]?.state === 'online',
  );

const tagNames = (game: string) => {
  const { byId } = useTagsStore.getState();
  return (useCollectionsStore.getState().facts[game]?.tags ?? []).map(
    (id) => byId.get(id)?.name,
  );
};

beforeEach(() => {
  setBackend(createMockBackend({ delayMs: 0 }));
  resetLibraryStore();
  resetMyLibraryStore();
});
afterEach(() => {
  act(() => {
    useTagsStore.getState().reset();
    useCollectionsStore.getState().reset();
  });
  setBackend(null);
});

describe('tags in the sheet (§8.1)', () => {
  it('chips_add_with_enter_remove_with_backspace', async () => {
    const view = await openLibrary();
    const game = online(view)[20]!.game_id!;
    wrap(<TagChips gameId={game} editable />);
    const input = screen.getByRole('textbox', { name: 'Añadir etiqueta' });
    await userEvent.type(input, 'Para el finde{Enter}');
    await waitFor(() => expect(tagNames(game)).toContain('Para el finde'));
    expect(await screen.findByText('Para el finde')).toBeInTheDocument();
    await userEvent.type(input, '{Backspace}');
    await waitFor(() => expect(tagNames(game)).not.toContain('Para el finde'));
  });

  it('existing_tag_reused_case_kept', async () => {
    const view = await openLibrary();
    const game = online(view)[21]!.game_id!;
    const before = useTagsStore.getState().tags.length;
    wrap(<TagChips gameId={game} editable />);
    await userEvent.type(
      screen.getByRole('textbox', { name: 'Añadir etiqueta' }),
      'DIFÍCIL{Enter}',
    );
    await waitFor(() => expect(tagNames(game)).toContain('difícil'));
    expect(useTagsStore.getState().tags).toHaveLength(before);
  });

  it('offline_disables_editing', async () => {
    const view = await openLibrary();
    const game = online(view)[0]!.game_id!;
    wrap(<TagChips gameId={game} editable={false} />);
    expect(screen.queryByRole('textbox')).toBeNull();
    expect(
      screen.queryByRole('button', { name: /Quitar la etiqueta/ }),
    ).toBeNull();
  });

  it('manager_rename_conflict_shows_inline_error', async () => {
    await openLibrary();
    wrap(<TagManager onClose={() => {}} />);
    const [first, second] = [...useTagsStore.getState().tags].sort((a, b) =>
      a.name.localeCompare(b.name),
    );
    await userEvent.click(
      screen.getByRole('button', { name: `Renombrar: ${first!.name}` }),
    );
    const field = screen.getByRole('textbox', { name: 'Renombrar' });
    await userEvent.clear(field);
    await userEvent.type(field, `${second!.name}{Enter}`);
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    expect(field).toHaveAttribute('aria-invalid', 'true');
  });
});

describe('tagging many games (§8.1)', () => {
  function gamesOf(view: LibraryView, entries: EntryView[]) {
    const { byEntry } = buildGames(view.entries, {});
    return entries.map((e) => byEntry.get(e.id)!).filter(Boolean);
  }

  it('mixed_state_for_partial_tag_and_one_undo', async () => {
    const view = await openLibrary();
    const picked = online(view).slice(30, 34);
    const games = gamesOf(view, picked);
    const hard = useTagsStore
      .getState()
      .tags.find((x) => x.name === 'difícil')!;
    await useTagsStore
      .getState()
      .tagGames([picked[0]!.game_id!], ['difícil'], []);
    const anchor = document.createElement('button');
    document.body.append(anchor);
    wrap(<TagsPopover games={games} anchor={anchor} onClose={() => {}} />);
    const row = await screen.findByRole('option', { name: /difícil/ });
    expect(row).toHaveAttribute('aria-checked', 'mixed');
    const spy = vi.spyOn(await getBackend(), 'tagGames');
    await userEvent.click(row);
    await waitFor(() => expect(row).toHaveAttribute('aria-checked', 'true'));
    expect(spy).toHaveBeenCalledTimes(1);
    for (const e of picked)
      expect(useCollectionsStore.getState().facts[e.game_id!]?.tags).toContain(
        hard.id,
      );
  });

  it('create_from_typed_text', async () => {
    const view = await openLibrary();
    const picked = online(view).slice(40, 43);
    const anchor = document.createElement('button');
    document.body.append(anchor);
    wrap(
      <TagsPopover
        games={gamesOf(view, picked)}
        anchor={anchor}
        onClose={() => {}}
      />,
    );
    await userEvent.type(screen.getByRole('combobox'), 'Con Marta');
    await userEvent.click(
      screen.getByRole('option', { name: 'Crear «Con Marta»' }),
    );
    await waitFor(() =>
      expect(tagNames(picked[2]!.game_id!)).toContain('Con Marta'),
    );
  });

  it('menu_marks_completed', async () => {
    const onMark = vi.fn();
    wrap(
      <GameMenu
        entryIds={[1, 2]}
        anchor={{ x: 10, y: 10 }}
        allFavorite={false}
        allHidden={false}
        offline={null}
        onClose={() => {}}
        onAddTo={() => {}}
        onRemoveFromScope={() => {}}
        onFavorite={() => {}}
        onHide={() => {}}
        onOpenSheet={() => {}}
        onTag={() => {}}
        onMarkStatus={onMark}
      />,
    );
    await userEvent.click(
      await screen.findByRole('menuitem', { name: 'Marcar como completado' }),
    );
    expect(onMark).toHaveBeenCalledWith('completed');
  });
});

describe('variant labels (§8.3)', () => {
  it('shows_source_and_reverts', async () => {
    const view: VariantsView = {
      variants: ['hack'],
      source: 'user',
      others: [{ source: 'nointro', variants: [] }],
    };
    const onSet = vi.fn().mockResolvedValue(true);
    wrap(<VariantChips view={view} editable onSet={onSet} />);
    expect(screen.getByText('Hack')).toBeInTheDocument();
    expect(screen.getByText('Editado por ti')).toBeInTheDocument();
    await userEvent.click(
      screen.getByRole('button', { name: 'Opciones de las variantes' }),
    );
    await userEvent.click(
      await screen.findByRole('menuitem', { name: 'Volver a Desde el DAT' }),
    );
    expect(onSet).toHaveBeenCalledWith(null);
  });

  it('user_empty_shows_none_by_choice', () => {
    wrap(
      <VariantChips
        view={{ variants: [], source: 'user', others: [] }}
        editable
        onSet={vi.fn()}
      />,
    );
    expect(screen.getByText('Vacío por decisión tuya')).toBeInTheDocument();
  });

  it('fix_saves_the_ticked_labels', async () => {
    const onSet = vi.fn().mockResolvedValue(true);
    wrap(
      <VariantChips
        view={{ variants: [], source: 'scan', others: [] }}
        editable
        onSet={onSet}
      />,
    );
    await userEvent.click(
      screen.getByRole('button', { name: 'Opciones de las variantes' }),
    );
    await userEvent.click(
      await screen.findByRole('menuitem', { name: 'Corregir variantes…' }),
    );
    await userEvent.click(screen.getByRole('checkbox', { name: 'Traducción' }));
    await userEvent.click(screen.getByRole('button', { name: 'Guardar' }));
    expect(onSet).toHaveBeenCalledWith(['translation']);
  });

  it('folder_mode_read_only', () => {
    const view = {
      library: null,
      locations: [],
    } as unknown as LibraryView;
    const entry = { id: 0, name: 'Mother 3 (Japan) (T-En)' } as EntryView;
    const { container } = wrap(<GameLibraryBlock view={view} entry={entry} />);
    expect(within(container).getByText('Traducción')).toBeInTheDocument();
    expect(within(container).queryByRole('button')).toBeNull();
  });
});

describe('player section (§8.2)', () => {
  function state(
    player: PlayerView,
    setField = vi.fn().mockResolvedValue(true),
  ): GamePlayer {
    return {
      player,
      variants: null,
      busy: false,
      setField,
      setVariants: vi.fn(),
    };
  }
  const base: PlayerView = {
    editable: true,
    fields: [
      { field: 'status', value: 'played', source: 'retroarch', others: [] },
      {
        field: 'rating',
        value: 3,
        source: 'user',
        others: [],
      },
      {
        field: 'play_time',
        value: 5400,
        source: 'user',
        others: [{ source: 'retroarch', value: 1800 }],
      },
      { field: 'notes', value: null, others: [] },
      { field: 'last_played', value: null, others: [] },
      { field: 'play_count', value: null, others: [] },
    ],
  };

  it('status_segmented_sets_user_row', async () => {
    const setField = vi.fn().mockResolvedValue(true);
    wrap(<PlayerSection state={state(base, setField)} />);
    await userEvent.click(screen.getByRole('radio', { name: 'Completado' }));
    expect(setField).toHaveBeenCalledWith('status', 'completed');
  });

  it('rating_keyboard', async () => {
    const setField = vi.fn().mockResolvedValue(true);
    wrap(<PlayerSection state={state(base, setField)} />);
    const group = screen.getByRole('radiogroup', { name: 'Valoración' });
    const three = within(group).getByRole('radio', { name: '3 estrellas' });
    expect(three).toHaveAttribute('tabindex', '0');
    fireEvent.keyDown(three, { key: 'ArrowRight' });
    expect(setField).toHaveBeenLastCalledWith('rating', 4);
    fireEvent.keyDown(three, { key: '1' });
    expect(setField).toHaveBeenLastCalledWith('rating', 1);
    fireEvent.keyDown(three, { key: 'Delete' });
    expect(setField).toHaveBeenLastCalledWith('rating', null, 'clear');
  });

  it('play_time_hmm_validation', async () => {
    expect(parsePlayTime('12:30')).toBe(45_000);
    expect(parsePlayTime('1:02:03')).toBe(3723);
    expect(parsePlayTime('1:75')).toBeNull();
    expect(parsePlayTime('abc')).toBeNull();
    const setField = vi.fn().mockResolvedValue(true);
    wrap(<PlayerSection state={state(base, setField)} />);
    expect(screen.getByText('1:30 h')).toBeInTheDocument();
    await userEvent.click(
      screen.getByRole('button', { name: 'Opciones de Tiempo' }),
    );
    await userEvent.click(
      await screen.findByRole('menuitem', { name: 'Editar' }),
    );
    const field = screen.getByRole('textbox', { name: 'Tiempo' });
    await userEvent.clear(field);
    await userEvent.type(field, '2:99{Enter}');
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    expect(setField).not.toHaveBeenCalled();
    await userEvent.clear(field);
    await userEvent.type(field, '2:15{Enter}');
    expect(setField).toHaveBeenCalledWith('play_time', 8100);
  });

  it('shows_source_badges_others_and_reverts', async () => {
    const setField = vi.fn().mockResolvedValue(true);
    wrap(<PlayerSection state={state(base, setField)} />);
    expect(screen.getByText('De RetroArch')).toBeInTheDocument();
    expect(screen.getAllByText('Editado por ti').length).toBeGreaterThan(0);
    await userEvent.click(
      screen.getByRole('button', { name: 'Opciones de Tiempo' }),
    );
    expect(
      await screen.findByRole('menuitem', { name: 'De RetroArch: 0:30 h' }),
    ).toBeInTheDocument();
    await userEvent.click(
      screen.getByRole('menuitem', { name: 'Volver a De RetroArch' }),
    );
    expect(setField).toHaveBeenCalledWith('play_time', null, 'revert');
  });

  it('offline_disabled', () => {
    wrap(
      <PlayerSection
        state={state({ ...base, editable: false, offline_volume: 'TinyExt' })}
      />,
    );
    expect(
      screen.getByText(
        'Conecta TinyExt para cambiar sus etiquetas y su estado',
      ),
    ).toBeInTheDocument();
    expect(screen.getByRole('radio', { name: 'Completado' })).toBeDisabled();
    expect(screen.getByRole('textbox', { name: 'Notas' })).toHaveAttribute(
      'readonly',
    );
  });
});

describe('play import (§8.5)', () => {
  it('preview_unticks_names_sends_offset_and_include_exclude', async () => {
    await openLibrary();
    const backend = await getBackend();
    vi.spyOn(backend, 'pickFolder').mockResolvedValue('/mock/retroarch/logs');
    const preview = vi.spyOn(backend, 'previewPlayImport');
    const apply = vi.spyOn(backend, 'applyPlayImport');
    const onClose = vi.fn();
    wrap(<PlayImportDialog onClose={onClose} />);
    await userEvent.click(
      screen.getByRole('button', { name: 'Elegir carpeta…' }),
    );
    await waitFor(() => expect(preview).toHaveBeenCalled());
    expect(preview.mock.calls[0]![2]).toBe(-new Date().getTimezoneOffset());
    const p = await preview.mock.results[0]!.value;
    const byName = p.items.find(
      (i: { method?: string }) => i.method === 'name',
    );
    const byOther = p.items.find(
      (i: { method?: string; game_id?: string; offline?: boolean }) =>
        i.game_id && !i.offline && i.method !== 'name',
    );
    expect(byName).toBeDefined();
    expect(byName.ticked).toBe(false);
    expect(
      (await screen.findAllByText('por nombre: revísalo')).length,
    ).toBeGreaterThan(0);
    const boxes = screen.getAllByRole('checkbox');
    // Tick the first name match, untick an id/hash/path match if any.
    const nameRow = screen
      .getAllByText(byName.title ?? byName.label)[0]!
      .closest('label')!;
    await userEvent.click(within(nameRow).getByRole('checkbox'));
    if (byOther) {
      const row = screen
        .getAllByText(byOther.title ?? byOther.label)[0]!
        .closest('label')!;
      await userEvent.click(within(row).getByRole('checkbox'));
    }
    expect(boxes.length).toBeGreaterThan(0);
    await userEvent.click(screen.getByRole('button', { name: /^Importar/ }));
    await waitFor(() => expect(apply).toHaveBeenCalled());
    const [, exclude, include] = apply.mock.calls[0]!;
    expect(include).toEqual([byName.game_id]);
    expect(exclude).toEqual(byOther ? [byOther.game_id] : []);
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });

  it('expired_preview_message', async () => {
    await openLibrary();
    const backend = await getBackend();
    vi.spyOn(backend, 'pickFolder').mockResolvedValue('/mock/retroarch/logs');
    vi.spyOn(backend, 'applyPlayImport').mockRejectedValue({
      code: 'import-expired',
    });
    wrap(<PlayImportDialog onClose={() => {}} />);
    await userEvent.click(
      screen.getByRole('button', { name: 'Elegir carpeta…' }),
    );
    const first = (await screen.findAllByRole('checkbox'))[0]!;
    if (first.getAttribute('aria-checked') !== 'true')
      await userEvent.click(first);
    const apply = screen.getByRole('button', { name: /^Importar/ });
    await waitFor(() => expect(apply).toBeEnabled());
    await userEvent.click(apply);
    expect(await screen.findByRole('alert')).toBeInTheDocument();
  });
});

describe('filter panel facets (§8.4)', () => {
  it('facets_only_in_library_mode', async () => {
    const view = twoLocationView({ tiny: 'online' });
    const facets = computeFacets(view.entries, [], EMPTY_FILTERS, () => ({
      tags: [],
      variants: [],
    }));
    const { unmount } = wrap(<FilterPanel view={view} facets={facets} />);
    expect(
      screen.getByRole('group', { name: 'Etiquetas' }),
    ).toBeInTheDocument();
    expect(screen.getByRole('group', { name: 'Variante' })).toBeInTheDocument();
    expect(screen.getByRole('group', { name: 'Estado' })).toBeInTheDocument();
    expect(
      screen.getByRole('checkbox', { name: /Ocultar variantes/ }),
    ).toBeInTheDocument();
    unmount();
    const { library: _drop, ...folder } = view;
    void _drop;
    wrap(<FilterPanel view={folder} facets={facets} />);
    expect(screen.queryByRole('group', { name: 'Etiquetas' })).toBeNull();
    expect(screen.queryByRole('group', { name: 'Estado' })).toBeNull();
  });
});
