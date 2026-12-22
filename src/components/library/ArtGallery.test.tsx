import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import App from '@/App';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import {
  createMockBackend,
  MOCK_LIBRARIES,
  type MockBackend,
} from '@/ipc/mock/mockBackend';
import type { EntryView, Media } from '@/ipc/types';
import { useJobStore } from '@/stores/jobStore';
import { resetLibraryStore, useLibraryStore } from '@/stores/libraryStore';
import { useSelectionStore } from '@/stores/selectionStore';
import { resetSettingsStore, useSettingsStore } from '@/stores/settingsStore';
import { useViewStore } from '@/stores/viewStore';
import { stubLayout } from '@/test/layout';

import { parseGameId } from './SgdbGamePicker';

let backend: MockBackend;

async function setup({ sgdb = true }: { sgdb?: boolean } = {}) {
  backend = createMockBackend({ delayMs: 0, now: FIXTURE_NOW });
  if (sgdb) {
    await backend.updateSettings({
      sources: {
        order: [
          { id: 'libretro', enabled: true },
          { id: 'steamgriddb', enabled: true },
          { id: 'screenscraper', enabled: false },
        ],
      },
    });
    await backend.setCredential('steamgriddb-api-key', 'sk');
  }
  setBackend(backend);
  resetLibraryStore();
  resetSettingsStore();
  useJobStore.getState().reset();
  await useSettingsStore.getState().load();
  await useLibraryStore.getState().open(MOCK_LIBRARIES[1].path);
  render(
    <I18nProvider locale="en">
      <App />
    </I18nProvider>,
  );
  return useLibraryStore.getState().view!;
}

function show(entry: EntryView) {
  act(() => {
    useSelectionStore.getState().select(entry.id);
    useViewStore.getState().openDrawer();
  });
  return screen.getByRole('complementary', { name: entry.name });
}

async function openType(drawer: HTMLElement, name: string) {
  await userEvent.click(within(drawer).getByRole('tab', { name }));
  return within(drawer).findByRole('group', { name: 'Candidates' });
}

function spyArt(): {
  media: Media;
  candidate: number;
  thumb: boolean | undefined;
}[] {
  const calls: {
    media: Media;
    candidate: number;
    thumb: boolean | undefined;
  }[] = [];
  const original = backend.entryCandidateArt.bind(backend);
  backend.entryCandidateArt = (generation, id, media, candidate, thumb) => {
    calls.push({ media, candidate, thumb });
    return original(generation, id, media, candidate, thumb);
  };
  return calls;
}

describe('Art gallery', () => {
  let restore: () => void;
  beforeEach(() => {
    restore = stubLayout(1280, 800);
  });
  afterEach(() => {
    restore();
    vi.unstubAllGlobals();
    setBackend(null);
  });

  it('picker_lists_every_type_with_full_names', async () => {
    const view = await setup();
    const drawer = show(view.entries[0]!);
    await userEvent.click(
      within(drawer).getByRole('button', { name: /^Box, media and arcade/ }),
    );
    const tabs = within(drawer).getAllByRole('tab');
    expect(tabs).toHaveLength(14);
    expect(tabs.map((t) => t.textContent)).toEqual(
      expect.arrayContaining([
        expect.stringContaining('Square cover'),
        expect.stringContaining('Title screen'),
      ]),
    );
    const logo = within(drawer).getByRole('tab', { name: 'Logo' });
    const describedBy = logo.getAttribute('aria-describedby')!;
    expect(document.getElementById(describedBy)?.textContent).toBe('missing');
  });

  it('new_types_are_enabled_on_a_layout_without_them_and_legacy_stays_disabled', async () => {
    const view = await setup();
    act(() => {
      useLibraryStore.setState({
        view: { ...view, profile: { ...view.profile, media: ['cover'] } },
      });
    });
    const drawer = show(view.entries[0]!);
    for (const name of ['Wide cover', 'Background', 'Logo', 'Icon']) {
      expect(within(drawer).getByRole('tab', { name })).toBeEnabled();
    }
    expect(
      within(drawer).getByRole('tab', { name: 'Screenshot' }),
    ).toBeDisabled();
    expect(
      within(drawer).getByRole('tab', { name: 'Title screen' }),
    ).toBeDisabled();
  });

  it('tiles_group_by_source_and_sgdb_controls_only_in_its_group', async () => {
    const view = await setup();
    const drawer = show(view.entries[0]!);
    const group = await openType(drawer, 'Logo');
    const sgdb = await within(group).findByRole('region', {
      name: 'SteamGridDB',
    });
    const libretro = within(group).getByRole('region', {
      name: 'libretro-thumbnails',
    });
    // Fuentes order: libretro first.
    expect(
      libretro.compareDocumentPosition(sgdb) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    expect(within(sgdb).getByRole('group', { name: 'Style' })).toBeVisible();
    expect(
      within(sgdb).getByRole('button', { name: 'Load more' }),
    ).toBeVisible();
    expect(
      within(sgdb).getByRole('button', { name: 'Not this game' }),
    ).toBeVisible();
    expect(within(libretro).queryByRole('group', { name: 'Style' })).toBeNull();
    expect(
      within(libretro).queryByRole('button', { name: 'Load more' }),
    ).toBeNull();
  });

  it('tiles_request_thumbs_only_when_visible', async () => {
    const observers: { cb: IntersectionObserverCallback; els: Element[] }[] =
      [];
    vi.stubGlobal(
      'IntersectionObserver',
      class {
        els: Element[] = [];
        constructor(cb: IntersectionObserverCallback) {
          observers.push({ cb, els: this.els });
        }
        observe(el: Element) {
          this.els.push(el);
        }
        disconnect() {}
        unobserve() {}
        takeRecords() {
          return [];
        }
      },
    );
    const view = await setup();
    const calls = spyArt();
    const drawer = show(view.entries[0]!);
    await openType(drawer, 'Logo');
    await within(drawer).findAllByRole('button', { name: /Official|White/ });
    expect(calls.filter((c) => c.media === 'logo')).toHaveLength(0);
    // Two tiles scroll in.
    act(() => {
      for (const o of observers.slice(0, 2)) {
        o.cb(
          o.els.map(
            (target) =>
              ({ isIntersecting: true, target }) as IntersectionObserverEntry,
          ),
          {} as IntersectionObserver,
        );
      }
    });
    await waitFor(() =>
      expect(calls.filter((c) => c.media === 'logo')).toHaveLength(2),
    );
  });

  it('load_more_appends_and_keeps_focus_on_the_next_new_tile', async () => {
    const view = await setup();
    const drawer = show(view.entries[0]!);
    const group = await openType(drawer, 'Background');
    const sgdb = await within(group).findByRole('region', {
      name: 'SteamGridDB',
    });
    const before = within(sgdb).getAllByRole('button', {
      name: /, (Alternate|Blurred|Minimal)/,
    }).length;
    await userEvent.click(
      within(sgdb).getByRole('button', { name: 'Load more' }),
    );
    await waitFor(() =>
      expect(
        within(sgdb).getAllByRole('button', {
          name: /, (Alternate|Blurred|Minimal)/,
        }).length,
      ).toBeGreaterThan(before),
    );
    const tiles = within(sgdb).getAllByRole('button', {
      name: /, (Alternate|Blurred|Minimal)/,
    });
    await waitFor(() => expect(tiles[before]).toHaveFocus());
    // Pages 2 and 3, then no more.
    await userEvent.click(
      within(sgdb).getByRole('button', { name: 'Load more' }),
    );
    await waitFor(() =>
      expect(
        within(sgdb).getAllByRole('button', {
          name: /, (Alternate|Blurred|Minimal)/,
        }).length,
      ).toBeGreaterThan(tiles.length),
    );
    await userEvent.click(
      within(sgdb).getByRole('button', { name: 'Load more' }),
    );
    await waitFor(() =>
      expect(
        within(sgdb).queryByRole('button', { name: 'Load more' }),
      ).toBeNull(),
    );
  });

  it('style_chip_narrows_and_all_restores', async () => {
    const view = await setup();
    const drawer = show(view.entries[0]!);
    let group = await openType(drawer, 'Logo');
    let sgdb = await within(group).findByRole('region', {
      name: 'SteamGridDB',
    });
    const all = within(sgdb).getAllByRole('button', {
      name: /, (Official|White|Black|Custom)/,
    }).length;
    await userEvent.click(within(sgdb).getByRole('button', { name: 'White' }));
    group = await within(drawer).findByRole('group', { name: 'Candidates' });
    sgdb = await within(group).findByRole('region', { name: 'SteamGridDB' });
    await waitFor(() =>
      expect(
        within(sgdb).getByRole('button', { name: 'White' }),
      ).toHaveAttribute('aria-pressed', 'true'),
    );
    const white = within(sgdb).getAllByRole('button', {
      name: /, (Official|White|Black|Custom)/,
    });
    expect(
      white.every((b) => b.getAttribute('aria-label')!.includes(', White')),
    ).toBe(true);
    await userEvent.click(
      within(sgdb).getByRole('button', { name: 'All styles' }),
    );
    group = await within(drawer).findByRole('group', { name: 'Candidates' });
    sgdb = await within(group).findByRole('region', { name: 'SteamGridDB' });
    await waitFor(() =>
      expect(
        within(sgdb).getAllByRole('button', {
          name: /, (Official|White|Black|Custom)/,
        }),
      ).toHaveLength(all),
    );
  });

  it('kept_slot_shows_the_no_folder_note_with_layout_name', async () => {
    const view = await setup();
    const drawer = show(view.entries[0]!);
    await openType(drawer, 'Icon');
    expect(
      within(drawer).getByText(
        `This layout (${view.profile.name}) has no folder for icon. Coverly keeps your choice and shows it here.`,
      ),
    ).toBeInTheDocument();
    expect(
      within(drawer).getByRole('button', { name: 'From file…' }),
    ).toBeDisabled();
  });

  it('keeping_an_icon_marks_the_slot_kept_without_a_journal', async () => {
    const view = await setup();
    const entry = view.entries[0]!;
    const drawer = show(entry);
    const group = await openType(drawer, 'Icon');
    const sgdb = await within(group).findByRole('region', {
      name: 'SteamGridDB',
    });
    const [first] = within(sgdb).getAllByRole('button', { name: /, Official/ });
    await userEvent.click(first!);
    await waitFor(() =>
      expect(useLibraryStore.getState().view!.entries[entry.id]!.art.icon).toBe(
        'kept',
      ),
    );
    expect(within(drawer).getByText('Kept in Coverly.')).toBeInTheDocument();
  });

  it('animated_tag_and_play_only_on_hover_or_focus_never_with_reduced_motion', async () => {
    vi.stubGlobal('matchMedia', (q: string) => ({
      matches: q.includes('reduce'),
      media: q,
      addEventListener() {},
      removeEventListener() {},
      addListener() {},
      removeListener() {},
      onchange: null,
      dispatchEvent: () => false,
    }));
    const view = await setup();
    const current = (await backend.getSettings()).settings;
    await backend.updateSettings({
      sources: {
        steamgriddb: { ...current.sources.steamgriddb, animated: true },
      },
    });
    const calls = spyArt();
    const drawer = show(view.entries[0]!);
    const group = await openType(drawer, 'Background');
    const sgdb = await within(group).findByRole('region', {
      name: 'SteamGridDB',
    });
    const tag = await within(sgdb).findByText('Animated');
    const tile = tag.closest('button')!;
    act(() => tile.focus());
    await new Promise((r) => setTimeout(r, 20));
    // Reduced motion: only the still is ever asked for.
    expect(calls.every((c) => c.thumb === true)).toBe(true);
  });

  it('hover_plays_the_animated_original_and_the_folder_gets_its_first_frame', async () => {
    const view = await setup();
    const current = (await backend.getSettings()).settings;
    await backend.updateSettings({
      sources: {
        steamgriddb: { ...current.sources.steamgriddb, animated: true },
      },
    });
    const moving: boolean[] = [];
    const original = backend.entryCandidateArt.bind(backend);
    backend.entryCandidateArt = (g, id, media, candidate, thumb, animated) => {
      if (animated) moving.push(true);
      return original(g, id, media, candidate, thumb, animated);
    };
    const drawer = show(view.entries[0]!);
    // ES-DE has a fanart/ folder: an animated pick goes there as a still.
    const group = await openType(drawer, 'Background');
    const sgdb = await within(group).findByRole('region', {
      name: 'SteamGridDB',
    });
    expect(
      within(sgdb).getByText(
        'Animated images go into the frontend folder as their first frame.',
      ),
    ).toBeInTheDocument();
    const tile = (await within(sgdb).findByText('Animated')).closest('button')!;
    act(() => tile.focus());
    await waitFor(() => expect(moving.length).toBeGreaterThan(0));
  });

  it('tiles_without_sgdb_details_show_name_region_and_score', async () => {
    const view = await setup();
    const drawer = show(view.entries[0]!);
    const group = await openType(drawer, 'Logo');
    const libretro = await within(group).findByRole('region', {
      name: 'libretro-thumbnails',
    });
    const tiles = within(libretro).getAllByRole('button');
    expect(tiles.length).toBeGreaterThan(0);
    for (const tile of tiles) {
      expect(tile.querySelector('.art-gal__name')?.textContent).toBeTruthy();
      expect(tile.textContent).toMatch(/\d+%|—/);
    }
  });

  it('removing_a_kept_image_forgets_it_instead_of_restoring_an_older_one', async () => {
    const view = await setup();
    const entry = view.entries[0]!;
    const drawer = show(entry);
    const group = await openType(drawer, 'Icon');
    const sgdb = await within(group).findByRole('region', {
      name: 'SteamGridDB',
    });
    const picks = within(sgdb).getAllByRole('button', { name: /, Official/ });
    await userEvent.click(picks[0]!);
    await waitFor(() =>
      expect(useLibraryStore.getState().view!.entries[entry.id]!.art.icon).toBe(
        'kept',
      ),
    );
    const forget: (boolean | undefined)[] = [];
    const original = backend.clearEntryChoice.bind(backend);
    backend.clearEntryChoice = (g, id, media, f) => {
      forget.push(f);
      return original(g, id, media, f);
    };
    await userEvent.click(
      within(drawer).getByRole('button', { name: 'Remove' }),
    );
    const dialog = await screen.findByRole('alertdialog');
    expect(
      within(dialog).getByText(/Coverly stops keeping this image/),
    ).toBeInTheDocument();
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Remove image' }),
    );
    await waitFor(() => expect(forget).toEqual([true]));
    await waitFor(() =>
      expect(
        useLibraryStore.getState().view!.entries[entry.id]!.art.icon,
      ).not.toBe('kept'),
    );
  });

  it('no_key_shows_the_integration_notice_and_requests_nothing', async () => {
    const view = await setup({ sgdb: false });
    const games = vi.fn();
    backend.sgdbGames = games;
    const drawer = show(view.entries[0]!);
    await userEvent.click(within(drawer).getByRole('tab', { name: 'Logo' }));
    expect(
      await within(drawer).findByText(
        'Add your SteamGridDB key in Integrations to see logos, backgrounds and icons.',
      ),
    ).toBeInTheDocument();
    expect(
      within(drawer).queryByRole('region', { name: 'SteamGridDB' }),
    ).toBeNull();
    expect(games).not.toHaveBeenCalled();
  });

  it('applying_a_cover_never_auto_opens_an_inactive_type', async () => {
    const view = await setup();
    const entry = view.entries.find(
      (e) =>
        e.art.cover === 'missing' &&
        e.art.screenshot === 'present' &&
        e.art.title === 'present',
    )!;
    const drawer = show(entry);
    const group = await within(drawer).findByRole('group', {
      name: 'Candidates',
    });
    const libretro = within(group).getByRole('region', {
      name: 'libretro-thumbnails',
    });
    await userEvent.click(within(libretro).getAllByRole('button')[0]!);
    await waitFor(() =>
      expect(
        useLibraryStore.getState().view!.entries[entry.id]!.art.cover,
      ).toBe('present'),
    );
    expect(within(drawer).getByRole('tab', { name: 'Cover' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
  });

  it('not_this_game_lists_games_and_accepts_a_steam_id', async () => {
    const view = await setup();
    const drawer = show(view.entries[0]!);
    const group = await openType(drawer, 'Logo');
    const sgdb = await within(group).findByRole('region', {
      name: 'SteamGridDB',
    });
    await userEvent.click(
      within(sgdb).getByRole('button', { name: 'Not this game' }),
    );
    const list = await within(drawer).findByRole('region', {
      name: 'Games on SteamGridDB',
    });
    expect(await within(list).findAllByRole('listitem')).not.toHaveLength(0);
    const field = within(list).getByLabelText(
      'SteamGridDB ID, or steam:ID or Steam store link',
    );
    await userEvent.type(field, 'abc');
    await userEvent.click(within(list).getByRole('button', { name: 'Use ID' }));
    expect(
      within(list).getByText(
        'Type the SteamGridDB ID (just the number). For a Steam game, type steam: and its ID (steam:620) or paste its store page link.',
      ),
    ).toBeInTheDocument();
    await userEvent.clear(field);
    await userEvent.type(field, 'https://store.steampowered.com/app/620/');
    await userEvent.click(within(list).getByRole('button', { name: 'Use ID' }));
    expect(
      await within(drawer).findByText(
        /Images now come from “.*\(Steam 620\)”\./,
      ),
    ).toBeInTheDocument();
  });

  it('parses ids and Steam store links', () => {
    expect(parseGameId('5000')).toEqual({ id: 5000 });
    expect(
      parseGameId(' https://store.steampowered.com/app/620/Portal_2/ '),
    ).toEqual({
      steam: '620',
    });
    // A Steam app id only with its prefix: 620 alone is SteamGridDB's 620.
    expect(parseGameId('steam:620')).toEqual({ steam: '620' });
    expect(parseGameId('STEAM: 620')).toEqual({ steam: '620' });
    expect(parseGameId('620')).toEqual({ id: 620 });
    expect(parseGameId('0')).toBeNull();
    expect(parseGameId('12a')).toBeNull();
  });
});
