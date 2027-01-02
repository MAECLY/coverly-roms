import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { createMockBackend } from '@/ipc/mock/mockBackend';
import { MEDIA, type Media } from '@/ipc/types';
import { resetSettingsStore, useSettingsStore } from '@/stores/settingsStore';
import { generateLibrary } from '@/ipc/mock/fixture';
import { pcArcadeLibrary } from '@/ipc/mock/pcArcadeFixture';
import { computeFacets, EMPTY_FILTERS } from '@/lib/filters';
import { useFilterStore } from '@/stores/filterStore';
import { useOnDevicesStore } from '@/stores/onDevicesStore';
import { twoLocationView } from '@/test/twoLocations';

import { FilterPanel } from './FilterPanel';

const view = generateLibrary({
  seed: 7,
  count: 240,
  root: '/mock/Small library',
  generation: 1,
  now: 1_760_000_000,
});
const shown = view.systems.filter((s) => s.roms > 0);
const facets = computeFacets(view.entries, [], EMPTY_FILTERS);

describe('FilterPanel', () => {
  afterEach(() => useFilterStore.getState().reset());

  it('shows each system icon between the checkbox and its name', () => {
    render(
      <I18nProvider locale="en">
        <FilterPanel view={view} facets={facets} />
      </I18nProvider>,
    );
    expect(shown.length).toBeGreaterThan(1);
    for (const s of shown) {
      // The accessible name is still the system name and its count; the
      // decorative icon (and any abbreviation in it) adds nothing.
      const box = screen.getByRole('checkbox', {
        name: new RegExp(`^${escape(s.name)}\\s*[\\d,.]+$`),
      });
      const label = document.querySelector(`label[for="${box.id}"]`)!;
      const icon = label.querySelector(`[data-system-icon="${s.system_id}"]`);
      expect(icon).not.toBeNull();
      expect(icon).toHaveAttribute('aria-hidden', 'true');
      // The icon leads the label text, after the control.
      expect(label.firstElementChild).toBe(icon);
    }
  });

  it('keeps other groups free of system icons', () => {
    const { container } = render(
      <I18nProvider locale="en">
        <FilterPanel view={view} facets={facets} />
      </I18nProvider>,
    );
    expect(container.querySelectorAll('[data-system-icon]')).toHaveLength(
      shown.length,
    );
  });
});

describe('FilterPanel art types', () => {
  afterEach(() => {
    useFilterStore.getState().reset();
    resetSettingsStore();
  });
  const show = async (media: Media[], active: Media[]) => {
    const backend = createMockBackend({ delayMs: 0 });
    setBackend(backend);
    await backend.updateSettings({ art: { media: active } });
    await act(() => useSettingsStore.getState().load());
    render(
      <I18nProvider locale="es">
        <FilterPanel
          view={{ ...view, profile: { ...view.profile, media } }}
          facets={facets}
        />
      </I18nProvider>,
    );
  };

  it('offers «Sin fondo» with backgrounds on and a layout that stores them', async () => {
    await show([...MEDIA], ['cover', 'background']);
    expect(screen.getByRole('radio', { name: /^Sin fondo/ })).toBeVisible();
    expect(screen.queryByRole('radio', { name: /^Sin logo/ })).toBeNull();
    expect(screen.queryByRole('radio', { name: /^Sin marco/ })).toBeNull();
  });

  it('does not on a layout with one image per game', async () => {
    await show(['cover'], ['cover', 'background']);
    expect(screen.queryByRole('radio', { name: /^Sin fondo/ })).toBeNull();
    expect(
      screen.getByRole('radio', { name: /^Sin portada\s*\d/ }),
    ).toBeVisible();
    expect(screen.queryByRole('radio', { name: /^Sin captura/ })).toBeNull();
  });

  it('keeps the choice in use on screen after its type is turned off', async () => {
    act(() => useFilterStore.getState().setArt('missing-logo'));
    await show([...MEDIA], ['cover']);
    expect(screen.getByRole('radio', { name: /^Sin logo/ })).toBeChecked();
  });
});

describe('FilterPanel offline', () => {
  afterEach(() => useFilterStore.getState().reset());

  it('says why there are no art filters on a disconnected volume', () => {
    render(
      <I18nProvider locale="es">
        <FilterPanel
          view={{
            ...view,
            library: { id: 'lib', name: 'Mi biblioteca' },
            locations: [
              {
                index: 0,
                id: 'r1',
                label: 'TinyExt',
                path: '/Volumes/TinyExt/Arcade',
                main: true,
                state: 'offline',
                read_at: 1,
                games: view.entries.length,
                loose_files: 0,
                writable: false,
              },
            ],
          }}
          facets={facets}
        />
      </I18nProvider>,
    );
    expect(
      screen.getByText('Conecta TinyExt para ver y filtrar el arte.'),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole('radiogroup', { name: 'Arte' }),
    ).not.toBeInTheDocument();
    // The other groups stay.
    expect(screen.getAllByRole('checkbox').length).toBeGreaterThan(0);
  });
});

describe('FilterPanel extensions', () => {
  afterEach(() => useFilterStore.getState().reset());

  it('names folder games without a suffix instead of a bare dot', () => {
    const pc = pcArcadeLibrary(1, 1_760_000_000);
    const pcFacets = computeFacets(pc.entries, [], EMPTY_FILTERS);
    for (const [locale, label] of [
      ['es', 'Sin extensión'],
      ['en', 'No extension'],
    ] as const) {
      const { unmount } = render(
        <I18nProvider locale={locale}>
          <FilterPanel view={pc} facets={pcFacets} />
        </I18nProvider>,
      );
      const box = screen.getByRole('checkbox', {
        name: new RegExp(`^${label}\\s*3$`),
      });
      expect(box).toHaveAttribute('value', '');
      expect(screen.queryByText('.', { exact: true })).toBeNull();
      expect(screen.getByText('.exe')).toBeInTheDocument();
      unmount();
    }
  });
});

describe('FilterPanel «Quitar filtros»', () => {
  afterEach(() => useFilterStore.getState().reset());

  it('also releases the content chips (D14) and keeps the search', () => {
    act(() => {
      useFilterStore.getState().toggleContent('dlc');
      useFilterStore.getState().setQuery('harbor');
    });
    render(
      <I18nProvider locale="es">
        <FilterPanel view={view} facets={facets} />
      </I18nProvider>,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Quitar filtros' }));
    const { filters } = useFilterStore.getState();
    expect(filters.content).toEqual(EMPTY_FILTERS.content);
    expect(filters.query).toBe('harbor');
  });
});

function escape(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

describe('FilterPanel location facet (library A.2 D46)', () => {
  afterEach(() => useFilterStore.getState().reset());

  it('location_facet_lists_counts_and_offline', () => {
    const two = twoLocationView();
    const counts = computeFacets(two.entries, [], EMPTY_FILTERS);
    render(
      <I18nProvider locale="es">
        <FilterPanel view={two} facets={counts} />
      </I18nProvider>,
    );
    const main = screen.getByRole('checkbox', { name: /^Macintosh HD/ });
    const tiny = screen.getByRole('checkbox', { name: /^TinyExt/ });
    const n0 = String(two.locations[0]!.games);
    expect(main).toHaveAccessibleName(new RegExp(`${n0}$`));
    expect(tiny).toHaveAccessibleName(/No conectada/);
    fireEvent.click(tiny);
    expect(useFilterStore.getState().filters.locations).toEqual([1]);
  });

  it('has no location facet with one location', () => {
    render(
      <I18nProvider locale="es">
        <FilterPanel view={view} facets={facets} />
      </I18nProvider>,
    );
    expect(screen.queryByText('Ubicación')).toBeNull();
  });
});

describe('FilterPanel devices', () => {
  const library = {
    ...view,
    library: { id: 'lib', name: 'Mine' },
  } as unknown as typeof view;
  const counts = (maybe: number) => ({
    on: new Map([['a', 1200]]),
    none: 34,
    maybe,
  });
  const show = (
    maybe: number,
    opts: {
      read?: boolean;
      folder?: boolean;
      links?: string[];
      folders?: string[];
    } = {},
  ) => {
    useOnDevicesStore.setState({
      devices: [
        { id: 'a', nickname: 'Uno', read: opts.read ?? true },
        { id: 'b', nickname: 'Dos', read: false },
      ].map((d) => ({
        ...d,
        icon: '',
        on: new Set(),
        maybe: new Set(),
        skipped_links: d.id === 'a' ? (opts.links ?? []) : [],
        unknown_folders: d.id === 'a' ? (opts.folders ?? []) : [],
      })),
    });
    render(
      <I18nProvider locale="es">
        <FilterPanel
          view={opts.folder ? view : library}
          facets={facets}
          devices={counts(maybe)}
        />
      </I18nProvider>,
    );
  };
  const box = (name: RegExp) => screen.getByRole('checkbox', { name });
  afterEach(() => {
    act(() => useOnDevicesStore.getState().reset());
    useFilterStore.getState().reset();
  });

  it('each device has its number, and one that was not read says so', () => {
    show(3);
    expect(box(/^Uno\s*1[.,]?200$/)).not.toBeChecked();
    expect(box(/^Dos\s*Sin leer$/)).toBeInTheDocument();
    expect(box(/^En ningún dispositivo\s*34$/)).toBeInTheDocument();
    expect(
      screen.getByText('3 juegos pueden estar: compáralos en su dispositivo.'),
    ).toBeInTheDocument();
  });

  it('choosing none of them takes the devices off, and back', () => {
    show(0);
    fireEvent.click(box(/^Uno/));
    expect(box(/^Uno/)).toBeChecked();
    fireEvent.click(box(/^En ningún/));
    expect(box(/^Uno/)).not.toBeChecked();
    fireEvent.click(box(/^Uno/));
    expect(box(/^En ningún/)).not.toBeChecked();
    fireEvent.click(screen.getByRole('button', { name: 'Quitar filtros' }));
    expect(box(/^Uno/)).not.toBeChecked();
    expect(screen.queryByText(/pueden? estar/)).toBeNull();
  });

  it('nothing says «En ningún dispositivo» while none was read', () => {
    show(0, { read: false });
    expect(screen.queryByText('En ningún dispositivo')).toBeNull();
  });

  it('the links that were not read are told', () => {
    show(0, { links: ['Roms/GBA'] });
    expect(
      screen.getByText(
        'Uno tiene enlaces sin leer: sus juegos pueden faltar aquí.',
      ),
    ).toBeInTheDocument();
    expect(screen.queryByText(/^Dos tiene/)).toBeNull();
  });

  it('the folders that nobody knows are told', () => {
    show(0, { folders: ['Mis juegos'] });
    expect(
      screen.getByText(
        'Uno tiene carpetas que no reconocemos: sus juegos pueden faltar aquí.',
      ),
    ).toBeInTheDocument();
    expect(screen.queryByText(/^Dos tiene/)).toBeNull();
  });

  it('a folder has no devices', () => {
    show(0, { folder: true });
    expect(screen.queryByText('Dispositivos')).toBeNull();
  });
});
