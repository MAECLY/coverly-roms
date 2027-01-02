import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import {
  createMockBackend,
  MOCK_LIBRARIES,
  type MockBackend,
} from '@/ipc/mock/mockBackend';
import type { EntryView, LibraryView } from '@/ipc/types';
import { buildGames } from '@/lib/games';
import { useOnDevicesStore } from '@/stores/onDevicesStore';
import { useSettingsStore } from '@/stores/settingsStore';
import { useSheetStore } from '@/stores/sheetStore';

import { GameSheet } from './GameSheet';

let lib: LibraryView;
let b: MockBackend;

beforeEach(async () => {
  b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    storage: null,
    pauseAfter: null,
  });
  setBackend(b);
  lib = await b.openLibrary(MOCK_LIBRARIES[1].path);
  globalThis.URL.createObjectURL ??= () => 'blob:x';
});
afterEach(() => {
  useSheetStore.getState().clear();
  setBackend(null);
});

function sheet(entry: EntryView, onClose = vi.fn(), onEditArt = vi.fn()) {
  render(
    <I18nProvider locale="en">
      <button type="button">outside</button>
      <GameSheet
        view={lib}
        entry={entry}
        onClose={onClose}
        onEditArt={onEditArt}
      />
    </I18nProvider>,
  );
  return { region: screen.getByRole('region'), onClose, onEditArt };
}

const entry = (id: number) => lib.entries[id]!;

describe('GameSheet (tanda B §8.3)', () => {
  it('focus_moves_to_heading_and_closes_on_escape', async () => {
    const user = userEvent.setup();
    const { region, onClose } = sheet(entry(1));
    const heading = within(region).getByRole('heading', { level: 2 });
    expect(heading).toHaveFocus();
    expect(region).toHaveAccessibleName(heading.textContent!);
    await user.keyboard('{Escape}');
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('Escape inside an editor cancels the edit, not the sheet', async () => {
    const user = userEvent.setup();
    const { region, onClose } = sheet(entry(1));
    await waitFor(() =>
      expect(
        within(region).getAllByRole('button', { name: /^Edit Developer/ }),
      ).toHaveLength(1),
    );
    await user.click(
      within(region).getByRole('button', { name: /^Edit Developer/ }),
    );
    await user.keyboard('{Escape}');
    expect(onClose).not.toHaveBeenCalled();
  });

  it('no_background_no_hero', async () => {
    // Odd games keep no background in the mock.
    const { region } = sheet(entry(1));
    await waitFor(() =>
      expect(region.querySelector('.sheet-row')).not.toBeNull(),
    );
    expect(region.querySelector('.game-sheet__hero')).toBeNull();
    expect(region).not.toHaveAttribute('data-hero');
  });

  it('a kept background draws the hero, cropped with the 16:9 setting', async () => {
    const { region } = sheet(entry(0));
    await waitFor(() =>
      expect(region.querySelector('.game-sheet__hero')).not.toBeNull(),
    );
    const hero = region.querySelector('.game-sheet__hero')!;
    expect(hero).toHaveAttribute('aria-hidden', 'true');
    expect(hero).toHaveAttribute('data-fit', 'contain');
    await useSettingsStore.getState().load();
    const s = useSettingsStore.getState().settings!;
    useSettingsStore.setState({
      settings: { ...s, art: { ...s.art, backgrounds: 'crop-16x9' } },
    });
    await waitFor(() =>
      expect(region.querySelector('.game-sheet__hero')).toHaveAttribute(
        'data-fit',
        'crop-16x9',
      ),
    );
  });

  it('ext_id_invalid_shows_message_and_does_not_call_backend', async () => {
    const user = userEvent.setup();
    const spy = vi.spyOn(b, 'setGameExtId');
    const { region } = sheet(entry(1));
    await waitFor(() =>
      expect(
        within(region).getByRole('button', { name: 'Add Wikidata' }),
      ).toBeInTheDocument(),
    );
    await user.click(
      within(region).getByRole('button', { name: 'Add Wikidata' }),
    );
    await user.type(
      within(region).getByRole('textbox', { name: 'Wikidata id' }),
      'abc{Enter}',
    );
    expect(within(region).getByRole('alert')).toHaveTextContent(
      "That id is not in Wikidata's format",
    );
    expect(spy).not.toHaveBeenCalled();
    await user.clear(
      within(region).getByRole('textbox', { name: 'Wikidata id' }),
    );
    await user.type(
      within(region).getByRole('textbox', { name: 'Wikidata id' }),
      'q42{Enter}',
    );
    await waitFor(() =>
      expect(spy).toHaveBeenCalledWith(lib.generation, 1, 'wikidata', 'Q42'),
    );
  });

  it('open_ext_id_calls_backend', async () => {
    const user = userEvent.setup();
    const spy = vi.spyOn(b, 'openExtId');
    const { region } = sheet(entry(1));
    const open = await within(region).findByRole('button', {
      name: 'Open on ScreenScraper',
    });
    await user.click(open);
    await waitFor(() =>
      expect(spy).toHaveBeenCalledWith('screenscraper', '19001'),
    );
  });

  it('lists other dates behind a disclosure and each rating on its own row', async () => {
    const { region } = sheet(entry(1));
    await waitFor(() =>
      expect(region.querySelector('.sheet-row')).not.toBeNull(),
    );
    const facts = region.querySelector('.game-sheet__facts')!;
    expect(
      facts.querySelectorAll(
        ':scope > .sheet-rows .sheet-row[data-field="release-date"]',
      ),
    ).toHaveLength(1);
    expect(
      within(facts as HTMLElement).getByText('Other dates'),
    ).toBeInTheDocument();
    expect(
      facts.querySelectorAll('.sheet-row[data-field="age-rating"]'),
    ).toHaveLength(2);
    // An empty field offers «Add».
    expect(
      within(region).getByRole('button', { name: 'Add Sort title' }),
    ).toBeInTheDocument();
  });

  it('a slot of the art strip opens the art workspace on it', async () => {
    const user = userEvent.setup();
    const { region, onEditArt } = sheet(entry(1));
    await waitFor(() =>
      expect(region.querySelector('.game-sheet__art')).not.toBeNull(),
    );
    await user.click(
      within(region).getByRole('button', { name: /^Edit art: Logo/ }),
    );
    expect(onEditArt).toHaveBeenCalledWith('logo');
  });
});

it('says where only another revision of the game is', async () => {
  b = createMockBackend({ delayMs: 0, storage: null, devices: 'two' });
  setBackend(b);
  const mine = await b.openMyLibrary();
  const one = { ...mine.entries[1]!, game_id: 'one' };
  const two = { ...mine.entries[2]!, game_id: 'two' };
  useOnDevicesStore.setState({
    devices: [
      {
        id: 'd',
        nickname: 'Uno',
        icon: '',
        read: true,
        on: new Set(['two']),
        maybe: new Set<string>(),
        skipped_links: [],
        unknown_folders: [],
      },
    ],
  });
  const game = { ...buildGames([one], {}).games[0]!, revisions: [one, two] };
  render(
    <I18nProvider locale="en">
      <GameSheet
        view={mine}
        entry={one}
        game={game}
        onClose={vi.fn()}
        onEditArt={vi.fn()}
      />
    </I18nProvider>,
  );
  expect(
    await screen.findByText('Another version is on Uno.'),
  ).toBeInTheDocument();
  act(() => useOnDevicesStore.getState().reset());
});
