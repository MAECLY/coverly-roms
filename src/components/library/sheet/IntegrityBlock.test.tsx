import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import type { IntegrityView } from '@/ipc/libraryDTypes';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, type MockBackend } from '@/ipc/mock/mockBackend';
import type { EntryView, LibraryView } from '@/ipc/types';
import { resetCheckStore, useCheckStore } from '@/stores/checkStore';

import { IntegrityBlock } from './IntegrityBlock';

let b: MockBackend;
let view: LibraryView;
let entry: EntryView;
const NOW = Math.floor(Date.now() / 1000);

beforeEach(async () => {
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
});
afterEach(() => {
  vi.restoreAllMocks();
  setBackend(null);
});

function block(
  answer: IntegrityView,
  opts: { locale?: 'es' | 'en'; view?: LibraryView } = {},
) {
  const locale = opts.locale ?? 'es';
  vi.spyOn(b, 'gameIntegrity').mockResolvedValue(answer);
  render(
    <I18nProvider locale={locale}>
      <IntegrityBlock view={opts.view ?? view} entry={entry} />
    </I18nProvider>,
  );
  return screen.getByRole('region', {
    name: locale === 'es' ? 'Integridad' : 'Integrity',
  });
}

const BAD: IntegrityView = {
  status: 'bad',
  reason: 'dat-mismatch',
  dat: 'No-Intro',
  dat_game: 'Super Metroid (Japan, USA)',
  checked_at: NOW - 7200,
  files: [
    {
      rel_path: 'SFC/Super Metroid.sfc',
      state: 'mismatch',
      crc32: '1a2b3c4d',
      expected_crc32: 'd63ed5f8',
    },
  ],
};

describe('IntegrityBlock', () => {
  it('good_names_the_catalogue_in_words', async () => {
    const region = block({
      status: 'good',
      reason: 'dat-match',
      dat: 'No-Intro',
      dat_game: 'Chrono Trigger (USA)',
      checked_at: NOW - 7200,
      files: [{ rel_path: 'SFC/Chrono Trigger.sfc', state: 'ok' }],
    });
    await waitFor(() =>
      expect(region).toHaveTextContent(
        'Correcto: coincide con el catálogo No-Intro',
      ),
    );
    expect(region).toHaveTextContent('Chrono Trigger (USA)');
    expect(region).toHaveTextContent('Comprobado hace 2 horas');
  });

  it('bad_shows_expected_crc', async () => {
    const region = block(BAD);
    await waitFor(() =>
      expect(region).toHaveTextContent(
        'Defectuoso: no coincide con «Super Metroid (Japan, USA)»',
      ),
    );
    expect(region).toHaveTextContent('Super Metroid.sfc');
    expect(region).toHaveTextContent('CRC 1A2B3C4D, esperado D63ED5F8');
  });

  it('stale_says_not_checked_since_change', async () => {
    const region = block({
      ...BAD,
      stale: true,
      files: [{ rel_path: 'SFC/Super Metroid.sfc', state: 'changed' }],
    });
    await waitFor(() =>
      expect(region).toHaveTextContent('Sin comprobar desde el cambio'),
    );
    expect(region).toHaveTextContent(
      '1 archivo cambió desde el último escaneo',
    );
    // The old verdict was about other bytes.
    expect(region).not.toHaveTextContent('Defectuoso');
  });

  it('missing_files_are_counted_and_named', async () => {
    const region = block(
      {
        status: 'bad',
        reason: 'missing-file',
        checked_at: NOW - 60,
        files: [
          { rel_path: 'PS/Game (Track 2).bin', state: 'missing' },
          { rel_path: 'PS/Game.cue', state: 'ok' },
        ],
      },
      { locale: 'en' },
    );
    await waitFor(() =>
      expect(region).toHaveTextContent('Bad: a file of the game is missing'),
    );
    expect(region).toHaveTextContent('1 file missing');
    expect(region).toHaveTextContent('Game (Track 2).bin');
  });

  it('never_checked_offers_the_check_and_reads_again_when_done', async () => {
    const region = block({
      files: [{ rel_path: entry.rel_path, state: 'unknown' }],
    });
    await waitFor(() => expect(region).toHaveTextContent('Sin comprobar'));
    const start = vi
      .spyOn(b, 'startLibraryCheck')
      .mockResolvedValue({ task: 7 });
    await userEvent.click(
      within(region).getByRole('button', { name: 'Comprobar ahora' }),
    );
    expect(start).toHaveBeenCalledWith(
      { kind: 'games', ids: [entry.game_id] },
      true,
      false,
      true,
    );
    vi.mocked(b.gameIntegrity).mockResolvedValue(BAD);
    act(() =>
      useCheckStore.getState().onDone({
        task: 7,
        summary: {
          checked: 1,
          good: 0,
          bad: 1,
          unknown: 0,
          offline_skipped: 0,
          ra_hashed: 0,
          cancelled: false,
        },
      }),
    );
    await waitFor(() => expect(region).toHaveTextContent('Defectuoso'));
  });

  it('offline_keeps_values_and_disables_the_check', async () => {
    const away: LibraryView = {
      ...view,
      locations: view.locations.map((l) => ({ ...l, state: 'offline' })),
    };
    const region = block(BAD, { view: away });
    await waitFor(() => expect(region).toHaveTextContent('Defectuoso'));
    expect(
      within(region).getByRole('button', { name: 'Comprobar ahora' }),
    ).toBeDisabled();
    expect(region).toHaveTextContent(
      `Conecta ${view.locations[entry.location ?? 0]!.label} para comprobarlo`,
    );
  });
});
