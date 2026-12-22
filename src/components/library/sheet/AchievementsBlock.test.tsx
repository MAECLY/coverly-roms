import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, type MockBackend } from '@/ipc/mock/mockBackend';
import type { AchievementsView } from '@/ipc/libraryDTypes';
import type { EntryView, LibraryView } from '@/ipc/types';
import { resetSettingsStore, useSettingsStore } from '@/stores/settingsStore';

import { AchievementsBlock } from './AchievementsBlock';

let b: MockBackend;
let view: LibraryView;
let entry: EntryView;

const DAY = 86_400;
const NOW = Math.floor(Date.now() / 1000);

const HAS: AchievementsView = {
  account: true,
  enabled: true,
  state: 'has-achievements',
  ra_game_id: 319,
  ra_title: 'Chrono Trigger',
  source: 'hash',
  total: 40,
  points_total: 400,
  earned: 12,
  earned_hardcore: 8,
  points_earned: 150,
  points_earned_hardcore: 100,
  last_unlock: {
    title: 'Llave del templo',
    badge_url: 'data:image/png;base64,AA==',
    at: NOW - 3 * DAY,
  },
  achievements: Array.from({ length: 40 }, (_, i) => ({
    id: i + 1,
    title: `Logro ${i + 1}`,
    description: `Descripción ${i + 1}`,
    points: 10,
    badge_url: `data:image/png;base64,A${i}==`,
    ...(i < 12 ? { earned_at: NOW - (i + 1) * DAY } : {}),
  })),
  resolved_at: NOW - DAY,
  progress_at: NOW - 600,
};

beforeEach(async () => {
  resetSettingsStore();
  b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    storage: null,
    library: 'two-roots',
  });
  setBackend(b);
  view = await b.openMyLibrary();
  entry = view.entries.find(
    (e) => e.game_id && view.locations[e.location ?? 0]?.state === 'online',
  )!;
  await act(() => useSettingsStore.getState().load());
});
afterEach(() => {
  vi.restoreAllMocks();
  setBackend(null);
});

function block(answer: AchievementsView, locale: 'es' | 'en' = 'es') {
  vi.spyOn(b, 'gameAchievements').mockResolvedValue(answer);
  render(
    <I18nProvider locale={locale}>
      <AchievementsBlock view={view} entry={entry} headingLevel={3} />
    </I18nProvider>,
  );
  return screen.getByRole('region', {
    name: locale === 'es' ? 'Logros' : 'Achievements',
  });
}

describe('AchievementsBlock', () => {
  it('shows_counts_and_last_unlock', async () => {
    const region = block(HAS);
    await waitFor(() =>
      expect(region).toHaveTextContent(
        '12 de 40 logros conseguidos (8 en hardcore)',
      ),
    );
    expect(region).toHaveTextContent('150 de 400 puntos');
    expect(region).toHaveTextContent('Último: Llave del templo');
    expect(region).toHaveTextContent('hace 3 días');
    // At most twelve badges in the strip.
    expect(region.querySelectorAll('.ra-strip img')).toHaveLength(12);
    expect(
      within(region).getByRole('button', { name: 'Ver los 40' }),
    ).toBeInTheDocument();
    expect(region.textContent).not.toContain(' · ');
  });

  it('see_all_lists_every_achievement', async () => {
    const region = block(HAS);
    await userEvent.click(
      await within(region).findByRole('button', { name: 'Ver los 40' }),
    );
    const dialog = await screen.findByRole('dialog', {
      name: 'Logros de Chrono Trigger',
    });
    expect(within(dialog).getAllByRole('listitem')).toHaveLength(40);
    expect(dialog).toHaveTextContent('Descripción 40');
  });

  it('unsupported_version_lists_names_without_links', async () => {
    const region = block({
      account: true,
      enabled: true,
      state: 'unsupported-version',
      ra_game_id: 319,
      compatible: ['Chrono Trigger (USA)', 'Chrono Trigger (USA) (Rev 1)'],
    });
    await waitFor(() =>
      expect(region).toHaveTextContent(
        'Esta versión no es compatible con RetroAchievements.',
      ),
    );
    expect(region).toHaveTextContent(
      'Versiones compatibles: Chrono Trigger (USA), Chrono Trigger (USA) (Rev 1). Coverly no descarga juegos.',
    );
    expect(region.querySelectorAll('a')).toHaveLength(0);
  });

  it('no_account_offers_configure', async () => {
    const region = block({
      account: false,
      enabled: true,
      state: 'not-hashed',
    });
    await waitFor(() =>
      expect(region).toHaveTextContent(
        'Conecta tu cuenta de RetroAchievements para ver tus logros.',
      ),
    );
    expect(
      within(region).getByRole('button', { name: 'Configurar' }),
    ).toBeInTheDocument();
    expect(
      within(region).queryByRole('button', { name: 'Actualizar logros' }),
    ).toBeNull();
  });

  it('badges_hidden_when_setting_off', async () => {
    const s = useSettingsStore.getState().settings!;
    await act(() =>
      useSettingsStore.getState().update({
        sources: {
          achievements: { ...s.sources.achievements, show_badges: false },
        },
      }),
    );
    const region = block(HAS);
    await waitFor(() =>
      expect(region).toHaveTextContent('Último: Llave del templo'),
    );
    expect(region.querySelectorAll('img')).toHaveLength(0);
  });

  it('without_an_account_it_asks_for_the_account_first', async () => {
    const region = block({
      account: false,
      enabled: false,
      state: 'not-hashed',
    });
    await waitFor(() =>
      expect(region).toHaveTextContent(
        'Conecta tu cuenta de RetroAchievements para ver tus logros.',
      ),
    );
  });

  it('not_earned_badges_have_sr_label', async () => {
    const region = block(HAS);
    await waitFor(() =>
      expect(region.querySelectorAll('.ra-strip img')).toHaveLength(12),
    );
    const strip = region.querySelector('.ra-strip')!;
    const imgs = within(strip as HTMLElement).getAllByRole('img');
    expect(imgs[0]).toHaveAccessibleName(/Logro 1/);
    const fewer = {
      ...HAS,
      earned: 2,
      achievements: HAS.achievements!.map((a, i) =>
        i < 2 ? a : { ...a, earned_at: undefined },
      ),
    };
    vi.spyOn(b, 'gameAchievements').mockResolvedValue(
      JSON.parse(JSON.stringify(fewer)) as AchievementsView,
    );
    const { unmount } = render(
      <I18nProvider locale="es">
        <AchievementsBlock view={view} entry={entry} headingLevel={3} />
      </I18nProvider>,
    );
    await waitFor(() =>
      expect(screen.getAllByText('Sin conseguir').length).toBeGreaterThan(0),
    );
    const dim = document.querySelectorAll('.ra-badge[data-earned="false"]');
    expect(dim.length).toBeGreaterThan(0);
    unmount();
  });

  it('offline_keeps_values_and_disables_refresh', async () => {
    const region = block({ ...HAS, offline: true });
    await waitFor(() => expect(region).toHaveTextContent('150 de 400 puntos'));
    expect(
      within(region).getByRole('button', { name: 'Actualizar logros' }),
    ).toBeDisabled();
  });

  it('refresh_asks_and_shows_the_answer', async () => {
    const region = block({ ...HAS, earned: 11 });
    const refresh = vi.spyOn(b, 'refreshAchievements').mockResolvedValue(HAS);
    await userEvent.click(
      await within(region).findByRole('button', { name: 'Actualizar logros' }),
    );
    expect(refresh).toHaveBeenCalledWith(entry.game_id);
    await waitFor(() =>
      expect(region).toHaveTextContent('12 de 40 logros conseguidos'),
    );
  });

  it('says it in English', async () => {
    const region = block(HAS, 'en');
    await waitFor(() =>
      expect(region).toHaveTextContent(
        '12 of 40 achievements earned (8 in hardcore)',
      ),
    );
  });
});
