import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import { addonViewsLibrary } from '@/ipc/mock/addonViewsFixture';
import { generateLibrary } from '@/ipc/mock/fixture';
import { buildGames } from '@/lib/games';
import { useViewStore } from '@/stores/viewStore';
import { twoLocationView } from '@/test/twoLocations';

import { Sidebar } from './Sidebar';

const NOW = 1_760_000_000;
const view = generateLibrary({
  seed: 7,
  count: 240,
  root: '/mock/Small library',
  generation: 1,
  now: NOW,
});
const shown = view.systems.filter((s) => s.roms > 0);
const plain = buildGames(view.entries, {});
const addons = addonViewsLibrary(1, NOW);
const folded = buildGames(addons.entries, {});

function sidebar(locale: 'en' | 'es' = 'en', lib = view, built = plain) {
  return render(
    <I18nProvider locale={locale}>
      <Sidebar
        view={lib}
        games={built.games}
        orphans={built.orphans.length}
        now={NOW}
      />
    </I18nProvider>,
  );
}

describe('Sidebar', () => {
  afterEach(() => useViewStore.getState().reset());

  it('shows each system icon beside its name in the Systems tab', async () => {
    sidebar();
    await userEvent.click(screen.getByRole('tab', { name: 'Systems' }));
    const panel = screen.getByRole('tabpanel', { name: 'Systems' });
    const buttons = within(panel).getAllByRole('button');
    expect(shown.length).toBeGreaterThan(1);
    expect(buttons).toHaveLength(shown.length);
    shown.forEach((s, i) => {
      const button = buttons[i]!;
      const icon = button.querySelector(`[data-system-icon="${s.system_id}"]`);
      expect(icon).not.toBeNull();
      expect(icon).toHaveAttribute('aria-hidden', 'true');
      expect(button).toHaveAccessibleName(
        expect.stringMatching(new RegExp(`^${escape(s.name)}`)),
      );
    });
  });

  it('keeps folder and date buttons free of system icons', () => {
    const { container } = sidebar();
    expect(container.querySelector('[data-system-icon]')).toBeNull();
  });

  it('counts games under «Todos los juegos», never revisions or orphans', async () => {
    sidebar('es', addons, folded);
    await userEvent.click(screen.getByRole('tab', { name: 'Todo' }));
    const all = screen.getByRole('button', { name: /^Todos los juegos/ });
    expect(all).toHaveAccessibleName(
      new RegExp(`^Todos los juegos\\s*${String(folded.games.length)}$`),
    );
    expect(folded.games.length).toBeLessThan(addons.entries.length);
  });

  it('shows «Complementos sin juego base» with its count only when there are orphans', async () => {
    expect(folded.orphans.length).toBeGreaterThan(0);
    const { unmount } = sidebar('es', addons, folded);
    const entry = screen.getByRole('button', {
      name: new RegExp(
        `^Complementos sin juego base\\s*${String(folded.orphans.length)}$`,
      ),
    });
    await userEvent.click(entry);
    expect(useViewStore.getState().scope).toEqual({ kind: 'orphans' });
    expect(entry).toHaveAttribute('aria-current', 'true');
    unmount();
    sidebar('es');
    expect(
      screen.queryByRole('button', { name: /Complementos sin juego base/ }),
    ).toBeNull();
  });
});

function escape(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

describe('Sidebar locations (library A.2 D46)', () => {
  afterEach(() => useViewStore.getState().reset());
  const two = twoLocationView();
  const twoGames = buildGames(two.entries, {});

  it('zero_game_systems_listed_in_library_mode_only', async () => {
    // An empty JAGUAR/ folder, as «Empiezo de cero» leaves it (A.2 D52).
    const empty = {
      ...two.systems[0]!,
      index: two.systems.length,
      folder: 'JAGUAR',
      name: 'Atari Jaguar',
      system_id: 'jaguar',
      roms: 0,
    };
    const lib = { ...two, systems: [...two.systems, empty] };
    const { unmount } = sidebar('es', lib, twoGames);
    await userEvent.click(screen.getByRole('tab', { name: 'Sistemas' }));
    const row = screen.getByRole('button', { name: /^Atari Jaguar/ });
    expect(row).toHaveTextContent('0');
    expect(row.className).toContain('text-cr-text-secondary');
    unmount();
    // A plain folder is not a library: nothing to fill there.
    const { library: _l, ...folder } = lib;
    sidebar('es', folder, twoGames);
    await userEvent.click(screen.getByRole('tab', { name: 'Sistemas' }));
    expect(screen.queryByRole('button', { name: /^Atari Jaguar/ })).toBeNull();
  });

  it('locations_tab_only_with_two_locations', () => {
    const { unmount } = sidebar('es');
    expect(screen.queryByRole('tab', { name: 'Ubicaciones' })).toBeNull();
    unmount();
    sidebar('es', two, twoGames);
    expect(screen.getByRole('tab', { name: 'Ubicaciones' })).toBeVisible();
  });

  it('offline_location_row_is_muted_with_unplug_and_label', async () => {
    sidebar('es', two, twoGames);
    await userEvent.click(screen.getByRole('tab', { name: 'Ubicaciones' }));
    const panel = screen.getByRole('tabpanel', { name: 'Ubicaciones' });
    const tiny = within(panel).getByRole('button', { name: /^TinyExt/ });
    expect(tiny).toHaveTextContent('No conectada');
    expect(tiny).toHaveAttribute(
      'aria-description',
      'En TinyExt, que no está conectada',
    );
    expect(tiny.className).toContain('text-cr-text-secondary');
    const main = within(panel).getByRole('button', { name: /^Macintosh HD/ });
    expect(main).not.toHaveAttribute('aria-description');
    await userEvent.click(tiny);
    expect(useViewStore.getState().scope).toEqual({
      kind: 'location',
      location: 1,
    });
  });

  it('folders start with the locations as first level', async () => {
    sidebar('es', two, twoGames);
    await userEvent.click(screen.getByRole('tab', { name: 'Carpetas' }));
    const panel = screen.getByRole('tabpanel', { name: 'Carpetas' });
    expect(
      within(panel).getByRole('button', { name: /^Macintosh HD/ }),
    ).toBeVisible();
    expect(
      within(panel).getByRole('button', { name: /^TinyExt/ }),
    ).toBeVisible();
  });

  describe('tabs on one row', () => {
    // Spanish label widths at 12px and the row's room (jsdom has no
    // layout: the sidebar reads them from these measures).
    const label: Record<string, number> = {
      folders: 58,
      systems: 58,
      date: 40,
      locations: 76,
      all: 34,
    };
    function room(row: number) {
      // Labels report their natural width as `scrollWidth`; the row its
      // box. A width of 0 (jsdom, a uniform layout stub) means unmeasured.
      vi.spyOn(HTMLElement.prototype, 'scrollWidth', 'get').mockImplementation(
        function (this: HTMLElement) {
          const d = this.dataset;
          if (d.tabMeasure !== undefined) return (label[d.tabMeasure] ?? 0) - 1;
          if (d.moreMeasure !== undefined) return 55;
          return 0;
        },
      );
      vi.spyOn(
        HTMLElement.prototype,
        'getBoundingClientRect',
      ).mockImplementation(function (this: HTMLElement) {
        const width = this.dataset.tabRow !== undefined ? row : 0;
        return {
          width,
          height: 32,
          x: 0,
          y: 0,
          top: 0,
          left: 0,
          right: width,
          bottom: 32,
          toJSON: () => ({}),
        } as DOMRect;
      });
    }
    afterEach(() => vi.restoreAllMocks());

    it('shows_every_tab_when_the_row_has_room', () => {
      room(400);
      sidebar('es', two, twoGames);
      expect(screen.getAllByRole('tab').map((x) => x.textContent)).toEqual([
        'Carpetas',
        'Sistemas',
        'Fecha',
        'Ubicaciones',
        'Todo',
      ]);
      expect(screen.queryByRole('button', { name: /^Más/ })).toBeNull();
    });

    it('puts_the_tabs_that_do_not_fit_under_more_and_keeps_the_active_one', async () => {
      room(232);
      sidebar('es', two, twoGames);
      expect(screen.getAllByRole('tab').map((x) => x.textContent)).toEqual([
        'Carpetas',
        'Sistemas',
        'Todo',
      ]);
      expect(screen.getByRole('tab', { name: 'Todo' })).toHaveAttribute(
        'aria-selected',
        'true',
      );
      await userEvent.click(screen.getByRole('button', { name: 'Más vistas' }));
      const items = screen.getAllByRole('menuitem').map((x) => x.textContent);
      expect(items).toEqual(['Fecha', 'Ubicaciones']);
      await userEvent.click(
        screen.getByRole('menuitem', { name: 'Ubicaciones' }),
      );
      const tab = screen.getByRole('tab', { name: 'Ubicaciones' });
      expect(tab).toHaveAttribute('aria-selected', 'true');
      expect(
        screen.getByRole('tabpanel', { name: 'Ubicaciones' }),
      ).toBeVisible();
    });
  });
});
