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
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { BackendError } from '@/ipc/errors';
import { MOCK_ADDONS } from '@/ipc/mock/addonViewsFixture';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import {
  createMockBackend,
  MOCK_LIBRARIES,
  type MockBackend,
} from '@/ipc/mock/mockBackend';
import {
  MEDIA,
  type EntryView,
  type LibraryView,
  type Media,
} from '@/ipc/types';
import { resetLibraryStore, useLibraryStore } from '@/stores/libraryStore';
import { useSelectionStore } from '@/stores/selectionStore';
import { useViewStore } from '@/stores/viewStore';
import { stubLayout } from '@/test/layout';

import { AUTO_LOAD_DELAY_MS } from './ArtWorkspace';

let backend: MockBackend;

async function setup(locale: 'en' | 'es' = 'en') {
  backend = createMockBackend({ delayMs: 0, now: FIXTURE_NOW });
  setBackend(backend);
  resetLibraryStore();
  await useLibraryStore.getState().open(MOCK_LIBRARIES[1].path);
  render(
    <I18nProvider locale={locale}>
      <App />
    </I18nProvider>,
  );
  return useLibraryStore.getState().view!;
}

/** Records the media of every automatic candidate lookup. */
function spyCandidates(): Media[] {
  const calls: Media[] = [];
  const original = backend.entryCandidates.bind(backend);
  backend.entryCandidates = (generation, id, media) => {
    calls.push(media);
    return original(generation, id, media);
  };
  return calls;
}

function show(entry: EntryView) {
  act(() => {
    useSelectionStore.getState().select(entry.id);
    useViewStore.getState().openDrawer();
  });
  return screen.getByRole('complementary', { name: entry.name });
}

describe('Detail drawer', () => {
  let restore: () => void;
  beforeEach(() => {
    restore = stubLayout(1280, 800);
  });
  afterEach(() => {
    restore();
    setBackend(null);
  });

  it('opens from a click on a tile with file facts', async () => {
    const view = await setup();
    const tile = screen.getAllByRole('gridcell')[0]!;
    await userEvent.click(tile);
    const first = view.entries.find((e) => `entry-${e.id}` === tile.id)!;
    const drawer = screen.getByRole('complementary', { name: first.name });
    expect(within(drawer).getByText(first.rel_path)).toBeInTheDocument();
    expect(within(drawer).getByText(`.${first.ext}`)).toBeInTheDocument();
    expect(
      within(drawer).getByText(view.systems[first.system]!.name),
    ).toBeInTheDocument();
  });

  it('shows the system icon beside the name', async () => {
    const view = await setup();
    const entry = view.entries[0]!;
    const system = view.systems[entry.system]!;
    const drawer = show(entry);
    const name = within(drawer).getByText(system.name);
    const dd = name.closest('dd')!;
    expect(dd).not.toBeNull();
    const icon = dd.querySelector(`[data-system-icon="${system.system_id}"]`);
    expect(icon).not.toBeNull();
    expect(icon).toHaveAttribute('aria-hidden', 'true');
    expect(icon).toHaveAttribute('height', '20');
  });

  it('box, media and arcade types are folded, and open with the keyboard', async () => {
    const view = await setup();
    const drawer = show(view.entries[0]!);
    const art = within(drawer).getByRole('region', { name: 'Art' });
    expect(within(art).queryByRole('tab', { name: 'Back cover' })).toBeNull();
    const fold = within(art).getByRole('button', {
      name: 'Box, media and arcade (0 of 6)',
    });
    fold.focus();
    await userEvent.keyboard('{Enter}');
    expect(
      within(art)
        .getByRole('tablist', { name: 'Box, media and arcade' })
        .querySelectorAll('[role="tab"]'),
    ).toHaveLength(6);
    await userEvent.tab();
    await userEvent.keyboard('{ArrowRight}');
    expect(document.activeElement).toHaveAccessibleName('Spine');
    expect(
      within(art).getByRole('tabpanel', { name: 'Spine' }),
    ).toBeInTheDocument();
    // Folding hides the types, not the one being worked on.
    await userEvent.click(fold);
    expect(within(art).queryByRole('tab', { name: 'Spine' })).toBeNull();
    expect(
      within(art).getByRole('tabpanel', { name: 'Spine' }),
    ).toBeInTheDocument();
  });

  it('tabbing through both lists of types reaches the panel of the open one', async () => {
    const view = await setup();
    const calls = spyCandidates();
    const drawer = show(view.entries[0]!);
    const art = within(drawer).getByRole('region', { name: 'Art' });
    const cover = within(art).getByRole('tab', { name: 'Cover' });
    await userEvent.click(cover);
    const group = within(art).getByRole('button', { name: /^Box, media/ });
    await userEvent.click(group);
    act(() => cover.focus());
    await userEvent.tab();
    expect(group).toHaveFocus();
    await userEvent.tab();
    const back = within(art).getByRole('tab', { name: 'Back cover' });
    expect(back).toHaveFocus();
    expect(back).toHaveAttribute('aria-selected', 'false');
    await userEvent.tab();
    expect(cover).toHaveAttribute('aria-selected', 'true');
    expect(within(art).getByRole('tabpanel', { name: 'Cover' })).toHaveFocus();
    await new Promise((r) => setTimeout(r, AUTO_LOAD_DELAY_MS * 2));
    expect(calls.filter((m) => m !== 'cover')).toEqual([]);
    // Enter opens the one the focus is on.
    act(() => back.focus());
    await userEvent.keyboard('{Enter}');
    expect(
      within(art).getByRole('tabpanel', { name: 'Back cover' }),
    ).toBeInTheDocument();
    // The group folds with one of its types open, and keeps its panel.
    await userEvent.click(group);
    expect(group).toHaveAttribute('aria-expanded', 'false');
    expect(
      within(art).getByRole('tabpanel', { name: 'Back cover' }),
    ).toBeInTheDocument();
    await userEvent.click(group);
    expect(group).toHaveAttribute('aria-expanded', 'true');
  });

  it('says where the open image came from', async () => {
    const view = await setup();
    const entry = view.entries.find(
      (e) => e.art.cover === 'present' && e.id % 3 === 1 && e.id % 7 !== 5,
    )!;
    const drawer = show(entry);
    await userEvent.click(within(drawer).getByRole('tab', { name: 'Cover' }));
    expect(
      await within(drawer).findByText('From GameTDB · English · JPEG'),
    ).toBeInTheDocument();
    const missing = within(drawer)
      .getAllByRole('tab')
      .find((x) => x.dataset.mark === 'missing');
    if (missing) {
      await userEvent.click(missing);
      expect(
        within(drawer).queryByText('From GameTDB · English · JPEG'),
      ).toBeNull();
    }
  });

  it('shows a placeholder for missing art and loads present art', async () => {
    const view = await setup();
    const entry = view.entries.find(
      (e) => e.art.cover === 'missing' && e.art.screenshot === 'present',
    )!;
    const drawer = show(entry);
    // The picker's mini mount of a missing slot is the dashed placeholder.
    expect(
      drawer.querySelector('[data-shape="cover"] .art-placeholder'),
    ).not.toBeNull();
    expect(
      await within(drawer).findAllByRole('presentation', { hidden: true }),
    ).not.toHaveLength(0);
  });

  it('identifies on demand', async () => {
    const view = await setup();
    const drawer = show(view.entries[0]!);
    await userEvent.click(
      within(drawer).getByRole('button', { name: 'Identify' }),
    );
    expect(await within(drawer).findByText('Content hash')).toBeInTheDocument();
    expect(within(drawer).getByText('100%')).toBeInTheDocument();
  });

  it('says when identification was offline', async () => {
    const view = await setup();
    const drawer = show(view.entries[2]!);
    await userEvent.click(
      within(drawer).getByRole('button', { name: 'Identify' }),
    );
    expect(
      await within(drawer).findByText(
        'Offline: identified by its file name only.',
      ),
    ).toBeInTheDocument();
    expect(
      within(drawer).getByText('Not found in the databases'),
    ).toBeInTheDocument();
  });

  it('reveals the file from the header and offers every art action', async () => {
    const view = await setup();
    const entry = view.entries[5]!;
    const drawer = show(entry);
    await userEvent.click(
      within(drawer).getByRole('button', { name: /^Box, media and arcade/ }),
    );
    const tabs = within(drawer).getAllByRole('tab');
    expect(tabs.map((t) => t.getAttribute('aria-label'))).toEqual([
      'Cover',
      'Wide cover',
      'Square cover',
      'Background',
      'Logo',
      'Icon',
      'Screenshot',
      'Title screen',
      'Back cover',
      'Spine',
      '3D box',
      'Cartridge or disc',
      'Arcade marquee',
      'Bezel',
    ]);
    const active = tabs.find(
      (t) => t.getAttribute('aria-selected') === 'true',
    )!;
    const media = MEDIA[tabs.indexOf(active)]!;
    expect(
      within(drawer).getByRole('searchbox', { name: 'Title to search' }),
    ).toBeEnabled();
    expect(
      within(drawer).getByRole('button', { name: 'From file…' }),
    ).toBeEnabled();
    expect(
      within(drawer).getByRole('button', { name: 'Remove' }),
    ).toHaveProperty('disabled', entry.art[media] !== 'present');
    await userEvent.click(
      within(drawer).getByRole('button', {
        name: /Reveal in Finder|Show in Explorer|Show in folder/,
      }),
    );
    expect(backend.revealed).toEqual([entry.id]);
  });

  it('shows the source of each candidate and why the first one is chosen', async () => {
    const view = await setup();
    const entry = view.entries.find((e) => e.art.cover === 'missing')!;
    const drawer = show(entry);
    // No click: the first missing art loads its candidates on its own.
    const group = await within(drawer).findByRole('group', {
      name: 'Candidates',
    });
    expect(
      within(group).getAllByText('libretro-thumbnails').length,
    ).toBeGreaterThan(0);
    const [first, second] = within(group).getAllByRole('button');
    expect(
      within(first!).getByText('Why: it matches this ROM better.'),
    ).toBeInTheDocument();
    expect(within(second!).queryByText(/^Why: /)).not.toBeInTheDocument();
  });

  it('opens on the first missing art and loads its candidates once', async () => {
    const view = await setup();
    const entry = view.entries.find(
      (e) => e.art.cover === 'present' && e.art.screenshot === 'missing',
    )!;
    const calls = spyCandidates();
    const drawer = show(entry);
    expect(
      within(drawer).getByRole('tab', { name: 'Screenshot' }),
    ).toHaveAttribute('aria-selected', 'true');
    expect(within(drawer).getByText('Looking for images…')).toHaveAttribute(
      'role',
      'status',
    );
    await within(drawer).findByRole('group', { name: 'Candidates' });
    expect(calls).toEqual(['screenshot']);
  });

  it('waits to be asked when no art is missing', async () => {
    const view = await setup();
    const entry = view.entries.find(
      (e) =>
        e.art.cover === 'present' &&
        e.art.screenshot === 'present' &&
        e.art.title === 'present',
    )!;
    const calls = spyCandidates();
    const drawer = show(entry);
    expect(within(drawer).getByRole('tab', { name: 'Cover' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    await act(() => new Promise((r) => setTimeout(r, AUTO_LOAD_DELAY_MS + 50)));
    expect(calls).toEqual([]);
    await userEvent.click(
      within(drawer).getByRole('button', { name: 'Show other images' }),
    );
    await within(drawer).findByRole('group', { name: 'Candidates' });
    expect(calls).toEqual(['cover']);
  });

  it('opens on the slot chosen in Art slots', async () => {
    const view = await setup();
    act(() => useViewStore.getState().setPrefs({ view: 'mounts' }));
    try {
      const grid = screen.getByRole('grid', { name: 'Art slots view' });
      grid.focus();
      fireEvent.keyDown(grid, { key: 'ArrowDown' });
      const id = Number(
        grid.getAttribute('aria-activedescendant')!.replace('entry-', ''),
      );
      const entry = view.entries[id]!;
      // The workspace would open on the first missing slot; pick another.
      const media = (['title', 'screenshot'] as const).find(
        (m) =>
          view.profile.media.includes(m) &&
          view.profile.media.find((w) => entry.art[w] === 'missing') !== m,
      )!;
      const steps = media === 'title' ? 2 : 3;
      for (let i = 0; i < steps; i++) {
        fireEvent.keyDown(grid, { key: 'ArrowRight' });
      }
      fireEvent.keyDown(grid, { key: 'Enter' });
      const drawer = screen.getByRole('complementary', { name: entry.name });
      expect(
        within(drawer).getByRole('tab', {
          name: media === 'title' ? 'Title screen' : 'Screenshot',
        }),
      ).toHaveAttribute('aria-selected', 'true');
    } finally {
      act(() => useViewStore.getState().setPrefs({ view: 'covers' }));
    }
  });

  it('browsing the slots with the arrow keys loads only where it stops', async () => {
    const view = await setup();
    const entry = view.entries.find((e) => e.art.cover === 'missing')!;
    const calls = spyCandidates();
    const drawer = show(entry);
    const cover = within(drawer).getByRole('tab', { name: 'Cover' });
    act(() => cover.focus());
    expect(cover).toHaveAttribute('tabindex', '0');
    await userEvent.keyboard('{End}');
    const last = within(drawer).getByRole('tab', { name: 'Title screen' });
    expect(last).toHaveFocus();
    await userEvent.keyboard('{ArrowLeft}');
    const shot = within(drawer).getByRole('tab', { name: 'Screenshot' });
    expect(shot).toHaveFocus();
    expect(shot).toHaveAttribute('aria-selected', 'true');
    expect(cover).toHaveAttribute('tabindex', '-1');
    await within(drawer).findByRole('group', { name: 'Candidates' });
    expect(calls).toEqual(['screenshot']);
    await userEvent.keyboard('{Home}');
    expect(cover).toHaveFocus();
    expect(cover).toHaveAttribute('aria-selected', 'true');
  });

  it('ignores a late answer for a slot that is no longer active', async () => {
    const view = await setup();
    const entry = view.entries.find(
      (e) => e.art.cover === 'missing' && e.art.screenshot === 'present',
    )!;
    let release!: () => void;
    const gate = new Promise<void>((r) => {
      release = r;
    });
    const calls: Media[] = [];
    const original = backend.entryCandidates.bind(backend);
    backend.entryCandidates = async (generation, id, media) => {
      calls.push(media);
      const list = await original(generation, id, media);
      if (media !== 'cover') return list;
      await gate;
      return list.map((c) => ({ ...c, name: `STALE ${c.name}` }));
    };
    const drawer = show(entry);
    await waitFor(() => expect(calls).toEqual(['cover']));
    await userEvent.click(
      within(drawer).getByRole('tab', { name: 'Screenshot' }),
    );
    await within(drawer).findByRole('group', { name: 'Candidates' });
    await act(async () => {
      release();
      await gate;
    });
    expect(calls).toEqual(['cover', 'screenshot']);
    expect(within(drawer).queryByText(/STALE/)).not.toBeInTheDocument();
    // The screenshot list stays: the late cover answer replaced nothing.
    expect(
      within(
        within(drawer).getByRole('group', { name: 'Candidates' }),
      ).getAllByRole('button'),
    ).toHaveLength(3);
    expect(
      within(drawer).getByRole('tab', { name: 'Screenshot' }),
    ).toHaveAttribute('aria-selected', 'true');
  });

  it('shows art the layout cannot store but does not offer it', async () => {
    const view = await setup();
    const entry = view.entries.find((e) => e.art.cover === 'missing')!;
    act(() =>
      useLibraryStore.setState({
        view: { ...view, profile: { ...view.profile, media: ['cover'] } },
      }),
    );
    const calls = spyCandidates();
    const drawer = show(entry);
    const shot = within(drawer).getByRole('tab', { name: 'Screenshot' });
    expect(shot).toBeDisabled();
    expect(shot).toHaveAccessibleDescription('Not in this layout');
    await userEvent.click(shot);
    expect(within(drawer).getByRole('tab', { name: 'Cover' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    await within(drawer).findByRole('group', { name: 'Candidates' });
    expect(calls).toEqual(['cover']);
  });

  it('drawer_renders_hostile_name_as_text', async () => {
    const view = await setup();
    const hostile = view.entries.find(
      (e) => e.name === '<img src=x onerror=alert(1)>',
    )!;
    const drawer = show(hostile);
    expect(
      within(drawer).getByRole('heading', { name: hostile.name }),
    ).toBeInTheDocument();
    expect(document.querySelector('img[src="x"]')).toBeNull();
  });

  it('closes with Escape and with the close button', async () => {
    const view = await setup();
    show(view.entries[0]!);
    fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(screen.queryByRole('complementary')).not.toBeInTheDocument();
    const drawer = show(view.entries[0]!);
    await userEvent.click(
      within(drawer).getByRole('button', { name: 'Close details' }),
    );
    expect(screen.queryByRole('complementary')).not.toBeInTheDocument();
  });

  it('follows the keyboard selection', async () => {
    const view = await setup();
    show(view.entries[0]!);
    const grid = screen.getByRole('grid', { name: 'Covers view' });
    fireEvent.keyDown(grid, { key: 'ArrowRight' });
    expect(
      screen.getByRole('complementary', { name: view.entries[1]!.name }),
    ).toBeInTheDocument();
  });

  it('speaks Spanish', async () => {
    const view = await setup('es');
    const drawer = show(view.entries[0]!);
    expect(
      within(drawer).getByRole('button', { name: 'Identificar' }),
    ).toBeInTheDocument();
    expect(
      within(drawer).getByRole('tab', { name: 'Portada' }),
    ).toBeInTheDocument();
    expect(
      within(drawer).getByRole('button', { name: 'Desde archivo…' }),
    ).toBeEnabled();
  });

  describe('docked', () => {
    afterEach(() => {
      act(() =>
        useViewStore.getState().setPrefs({ inspector: false, view: 'covers' }),
      );
    });

    function dock(view: 'covers' | 'details' | 'columns' | 'gallery') {
      act(() => {
        useViewStore.getState().closeDrawer();
        useViewStore.getState().setPrefs({ inspector: true, view });
      });
    }

    it('opens on selection and leaves the focus in the view', async () => {
      const view = await setup();
      dock('covers');
      const grid = screen.getByRole('grid', { name: 'Covers view' });
      expect(screen.queryByRole('complementary')).not.toBeInTheDocument();
      grid.focus();
      act(() => useSelectionStore.getState().select(view.entries[0]!.id));
      expect(
        screen.getByRole('complementary', { name: view.entries[0]!.name }),
      ).toBeInTheDocument();
      expect(document.activeElement).toBe(grid);
      fireEvent.keyDown(grid, { key: 'ArrowRight' });
      const drawer = screen.getByRole('complementary', {
        name: view.entries[1]!.name,
      });
      expect(drawer).toHaveAttribute('data-docked', 'true');
      expect(document.activeElement).toBe(grid);
      fireEvent.keyDown(grid, { key: 'ArrowRight' });
      expect(
        screen.getByRole('complementary', { name: view.entries[2]!.name }),
      ).toBeInTheDocument();
      expect(document.activeElement).toBe(grid);
    });

    it('stays through Escape and closes as a pane with its button', async () => {
      const view = await setup();
      dock('details');
      act(() => useSelectionStore.getState().select(view.entries[0]!.id));
      fireEvent.keyDown(document.body, { key: 'Escape' });
      const drawer = screen.getByRole('complementary', {
        name: view.entries[0]!.name,
      });
      await userEvent.click(
        within(drawer).getByRole('button', { name: 'Close details' }),
      );
      expect(screen.queryByRole('complementary')).not.toBeInTheDocument();
      expect(useViewStore.getState().prefs.inspector).toBe(false);
      // Details' treegrid hands the focus on to the selected game's row.
      expect(document.activeElement).toHaveAttribute('role', 'row');
      expect(document.activeElement).toHaveAttribute(
        'data-entry-id',
        String(view.entries[0]!.id),
      );
    });

    it.each(['columns', 'gallery'] as const)(
      'is not docked in %s',
      async (id) => {
        const view = await setup();
        dock(id);
        act(() => useSelectionStore.getState().select(view.entries[0]!.id));
        expect(screen.queryByRole('complementary')).not.toBeInTheDocument();
      },
    );
  });
});

describe('Game panel (addon views §8.8 1–3)', () => {
  let restore: () => void;
  beforeEach(() => {
    restore = stubLayout(1280, 800);
  });
  afterEach(() => {
    restore();
    setBackend(null);
  });

  async function openAddons() {
    backend = createMockBackend({ delayMs: 0, now: FIXTURE_NOW });
    setBackend(backend);
    resetLibraryStore();
    await useLibraryStore.getState().open(MOCK_ADDONS);
    render(
      <I18nProvider locale="es">
        <App />
      </I18nProvider>,
    );
    return useLibraryStore.getState().view!;
  }
  const named = (view: LibraryView, prefix: string) =>
    view.entries.find((e) => e.name.startsWith(prefix))!;

  it('reads the game’s facts once per game and drops a stale answer', async () => {
    const view = await openAddons();
    const moss = named(view, 'Moss Garden');
    const lantern = named(view, 'Lantern Harbor (USA)');
    // The first answer (Moss Garden) only arrives after the second.
    let release: () => void = () => {};
    const original = backend.gameDetails.bind(backend);
    const calls: number[] = [];
    backend.gameDetails = async (gen, id, request) => {
      calls.push(id);
      const answer = await original(gen, id, request);
      if (id === moss.id) await new Promise<void>((r) => (release = r));
      return answer;
    };
    act(() => {
      useSelectionStore.getState().select(moss.id);
      useViewStore.getState().openDrawer();
    });
    await waitFor(() => expect(calls).toEqual([moss.id]));
    act(() => useSelectionStore.getState().select(lantern.id));
    const drawer = await screen.findByRole('complementary', {
      name: lantern.name,
    });
    await waitFor(() => expect(calls).toEqual([moss.id, lantern.id]));
    await act(async () => release());
    // Moss Garden's unknown letter never shows on Lantern Harbor.
    expect(within(drawer).queryByText(/sin identificar/)).toBeNull();
    expect(await within(drawer).findByText('CUSA31415')).toBeInTheDocument();
  });

  it('shows the 3DS letter it could not identify', async () => {
    const view = await openAddons();
    const drawer = show(named(view, 'Moss Garden'));
    expect(
      await within(drawer).findByText(
        'Letra de región «T» sin identificar (CTR-P-AMGT)',
      ),
    ).toBeInTheDocument();
  });

  it('puts Versión above the art and leaves no facts on a failure', async () => {
    const view = await openAddons();
    backend.gameDetails = () =>
      Promise.reject(new BackendError('io', 'unreadable'));
    const drawer = show(named(view, 'Lantern Harbor (USA)'));
    const version = within(drawer).getByRole('region', { name: /^Versión/ });
    expect(version.querySelector('.panel-ver__big')).toHaveTextContent('v1.10');
    expect(
      version.compareDocumentPosition(
        within(drawer).getByRole('heading', { name: 'Identidad' }),
      ) & Node.DOCUMENT_POSITION_FOLLOWING,
    ).toBeTruthy();
    await waitFor(() => expect(drawer.querySelector('.panel-head')).toBeNull());
  });

  it('shows where a newer update sits outside the game’s folder', async () => {
    const view = await openAddons();
    const tw = named(view, 'Tidewalker');
    const drawer = show(tw);
    await userEvent.click(
      within(drawer).getByRole('button', { name: 'Ver dónde está' }),
    );
    expect(useViewStore.getState().scope).toEqual({ kind: 'orphans' });
    expect(useSelectionStore.getState().selectedId).toBe(
      tw.newer_elsewhere!.entry,
    );
  });

  it('makes another revision the default of its game', async () => {
    const view = await openAddons();
    const rev1 = named(view, 'Star Courier (USA) (Rev 1)');
    const original = view.entries.find((e) => e.name === 'Star Courier (USA)')!;
    const drawer = show(rev1);
    const sec = within(drawer).getByRole('region', { name: /^Revisiones/ });
    await userEvent.click(
      within(sec).getByRole('button', {
        name: 'Usar Original como predeterminada',
      }),
    );
    await waitFor(() =>
      expect(useLibraryStore.getState().revisionDefaults).toEqual({
        [original.version_group!]: original.rel_path,
      }),
    );
    // The selection follows the game's new representative file.
    expect(useSelectionStore.getState().selectedId).toBe(original.id);
    const now = await screen.findByRole('complementary', {
      name: original.name,
    });
    const again = within(now).getByRole('region', { name: /^Revisiones/ });
    expect(
      within(again)
        .getByRole('button', { name: 'Predeterminada' })
        .closest('li'),
    ).toHaveTextContent('Original');
    expect(again.querySelector('[aria-live="polite"]')).toHaveTextContent(
      'Original es ahora la predeterminada.',
    );
  });
});
