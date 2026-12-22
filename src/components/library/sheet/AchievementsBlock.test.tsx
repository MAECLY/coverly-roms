import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, type MockBackend } from '@/ipc/mock/mockBackend';
import { BackendError } from '@/ipc/errors';
import type { AchievementsView } from '@/ipc/libraryDTypes';
import type { EntryView, LibraryView } from '@/ipc/types';
import { resetCheckStore, useCheckStore } from '@/stores/checkStore';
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
  resetCheckStore();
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
    // Its hash is stored: only RetroAchievements is needed, not the drive.
    const region = block({ ...HAS, hashed: true, offline: true });
    await waitFor(() => expect(region).toHaveTextContent('150 de 400 puntos'));
    expect(
      within(region).getByRole('button', { name: 'Actualizar logros' }),
    ).toBeEnabled();
    expect(region).not.toHaveTextContent('Conecta');
  });

  it('offline_without_a_hash_asks_for_the_drive', async () => {
    const region = block({
      account: true,
      enabled: true,
      state: 'not-hashed',
      offline: true,
      resolved_at: NOW - DAY,
    });
    await waitFor(() => expect(region).toHaveTextContent('Sin comprobar'));
    expect(
      within(region).getByRole('button', { name: 'Actualizar logros' }),
    ).toBeDisabled();
    expect(region).toHaveTextContent(
      `Conecta ${view.locations[entry.location ?? 0]!.label} para comprobarlo`,
    );
    // Not checked, so no date of a check.
    expect(region).not.toHaveTextContent('Comprobado');
  });

  it('an_unknown_system_does_not_ask_for_an_account', async () => {
    const region = block({
      account: false,
      enabled: false,
      state: 'unknown-system',
    });
    await waitFor(() =>
      expect(region).toHaveTextContent(
        'RetroAchievements no tiene este sistema',
      ),
    );
    expect(within(region).queryByRole('button')).toBeNull();
  });

  it('the_automatic_refresh_is_quiet_without_a_network_and_asks_once', async () => {
    const refresh = vi
      .spyOn(b, 'refreshAchievements')
      .mockRejectedValue(new BackendError('offline'));
    const region = block({ ...HAS, progress_at: NOW - 7 * 3600 });
    await waitFor(() => expect(refresh).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(region).toHaveTextContent('150 de 400 puntos'));
    expect(within(region).queryByRole('alert')).toBeNull();
    // A check ends: what is stored is read again, nothing is asked.
    vi.mocked(b.gameAchievements).mockResolvedValue({
      ...HAS,
      points_earned: 160,
      progress_at: NOW - 7 * 3600,
    });
    act(() => useCheckStore.getState().onAchievements());
    await waitFor(() => expect(region).toHaveTextContent('160 de 400 puntos'));
    expect(refresh).toHaveBeenCalledTimes(1);
    // Asked by the person, the reason is said.
    await userEvent.click(
      within(region).getByRole('button', { name: 'Actualizar logros' }),
    );
    expect(await within(region).findByRole('alert')).toBeInTheDocument();
  });

  it('refresh_keeps_the_focus_while_it_asks', async () => {
    const region = block(HAS);
    let end: (v: AchievementsView) => void = () => undefined;
    const refresh = vi
      .spyOn(b, 'refreshAchievements')
      .mockImplementation(() => new Promise((r) => (end = r)));
    const button = await within(region).findByRole('button', {
      name: 'Actualizar logros',
    });
    await userEvent.click(button);
    expect(button).toHaveAttribute('aria-disabled', 'true');
    expect(button).toHaveFocus();
    await userEvent.click(button);
    expect(refresh).toHaveBeenCalledTimes(1);
    await act(async () => end(HAS));
    expect(button).not.toHaveAttribute('aria-disabled');
    expect(button).toHaveFocus();
  });

  it('badges_are_read_through_coverly', async () => {
    const url = 'https://media.retroachievements.org/Badge/00138.png';
    const read = vi
      .spyOn(b, 'achievementBadge')
      .mockResolvedValue(new ArrayBuffer(4));
    vi.spyOn(URL, 'createObjectURL').mockReturnValue('blob:badge');
    const { achievements: _, ...counts } = HAS;
    const region = block({
      ...counts,
      last_unlock: { title: 'Llave del templo', badge_url: url, at: NOW },
    });
    await waitFor(() => expect(read).toHaveBeenCalledWith(url));
    await waitFor(() =>
      expect(region.querySelector('img')).toHaveAttribute('src', 'blob:badge'),
    );
  });

  it('the_list_scrolls_with_the_keyboard_and_says_hardcore', async () => {
    const region = block({
      ...HAS,
      achievements: HAS.achievements!.map((a, i) =>
        i === 0 ? { ...a, earned_hardcore_at: NOW - DAY } : a,
      ),
    });
    await userEvent.click(
      await within(region).findByRole('button', { name: 'Ver los 40' }),
    );
    const list = await screen.findByRole('region', {
      name: 'Logros de Chrono Trigger',
    });
    expect(list).toHaveAttribute('tabindex', '0');
    expect(within(list).getAllByText('en hardcore')).toHaveLength(1);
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
