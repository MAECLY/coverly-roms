import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { toast } from '@/components/ui/toaster';
import { Root } from '@/Root';
import { setBackend } from '@/ipc/backend';
import {
  createMockBackend,
  MOCK_LIBRARIES,
  type MockBackend,
} from '@/ipc/mock/mockBackend';
import type { ServiceState } from '@/ipc/types';
import type { MockServicesScenario } from '@/ipc/mock/mockServices';
import { MOCK_MIXED } from '@/ipc/mock/mockOrganize';
import {
  resetIntegrationsStore,
  useIntegrationsStore,
} from '@/stores/integrationsStore';
import { resetLibraryStore, useLibraryStore } from '@/stores/libraryStore';
import { resetNavStore, useNavStore } from '@/stores/navStore';
import { useOrganizeStore } from '@/stores/organizeStore';
import { resetSettingsStore } from '@/stores/settingsStore';
import { resetUpdateStore } from '@/stores/updateStore';
import { stubLayout } from '@/test/layout';
import { MemoryStorage } from '@/test/storage';

let backend: MockBackend;
let restore: () => void;
let clock: number;

function start(services: MockServicesScenario | null = null) {
  backend = createMockBackend({
    delayMs: 0,
    storage: new MemoryStorage(),
    services,
    pauseAfter: null,
  });
  setBackend(backend);
}

const NAME = /^Integrations: /;
const trigger = () => screen.getByRole('button', { name: NAME });

/** The start screen, with the services as `services` leaves them. */
async function atStart(services: MockServicesScenario | null = null) {
  start(services);
  render(<Root />);
  await waitFor(() =>
    expect(useIntegrationsStore.getState().views).not.toBeNull(),
  );
  return screen.findByRole('button', { name: NAME });
}

async function open(services: MockServicesScenario | null) {
  await userEvent.click(await atStart(services));
  return screen.findByRole('dialog', { name: 'Integrations' });
}

describe('service status item', () => {
  beforeEach(() => {
    clock = 1_793_577_600_000;
    vi.spyOn(Date, 'now').mockImplementation(() => clock);
    resetSettingsStore();
    resetLibraryStore();
    resetNavStore();
    resetIntegrationsStore();
    resetUpdateStore();
    useOrganizeStore.getState().reset();
    restore = stubLayout(1280, 800);
  });
  afterEach(() => {
    // Toasts outlive the screen that showed them.
    toast.dismiss();
    restore();
    vi.restoreAllMocks();
    setBackend(null);
  });

  it('is an icon, one word and how many need attention', async () => {
    const button = await atStart('both');
    expect(button).toHaveTextContent(/^Integrations2$/);
    expect(button).toHaveAccessibleName(
      'Integrations: covers cannot be searched',
    );
    expect(button).toHaveAttribute('aria-haspopup', 'dialog');
    expect(button).toHaveAttribute('aria-expanded', 'false');
    expect(button.closest('[aria-live="off"]')).not.toBeNull();
  });

  it('shows no number when nothing needs attention', async () => {
    const button = await atStart('ok');
    expect(button).toHaveTextContent(/^Integrations$/);
    expect(button).toHaveAccessibleName('Integrations: nothing to report');
  });

  it('with nothing above, the list is not «the others»', async () => {
    const panel = await open('ok');
    expect(within(panel).getByRole('heading', { level: 3 })).toHaveTextContent(
      /^On$/,
    );
  });

  it('is on the start screen, in the library and in Organise', async () => {
    await atStart();
    act(() => useNavStore.getState().openOrganize(MOCK_MIXED));
    await screen.findByRole('heading', {
      level: 1,
      name: 'Organise by system',
    });
    const header = trigger().closest('header')!;
    expect(
      within(header).getByRole('button', { name: 'Organise settings' }),
    ).toBeVisible();
    act(() => useNavStore.getState().closeOrganize());
    await act(() => useLibraryStore.getState().open(MOCK_LIBRARIES[0].path));
    await waitFor(() =>
      expect(trigger().closest('.status-bar')).not.toBeNull(),
    );
  });

  it('opening it asks nobody', async () => {
    start('down');
    const asks = [
      vi.spyOn(backend, 'checkService'),
      vi.spyOn(backend, 'testIntegration'),
      vi.spyOn(backend, 'integrationsView'),
      vi.spyOn(backend, 'credentialStatus'),
    ];
    render(<Root />);
    await userEvent.click(await screen.findByRole('button', { name: NAME }));
    await screen.findByRole('dialog', { name: 'Integrations' });
    for (const ask of asks) expect(ask).not.toHaveBeenCalled();
  });

  it('says what fails, since when, what it affects and one thing to do', async () => {
    const panel = await open('down');
    const block = within(panel).getByRole('group', {
      name: 'libretro images',
    });
    expect(block).toHaveTextContent(/Not responding/);
    expect(block).toHaveTextContent(
      /Since .*\. Screenshots and title screens cannot be searched; covers and logos come from SteamGridDB\./,
    );
    expect(within(block).getAllByRole('button')).toHaveLength(1);
    expect(
      within(block).getByRole('button', { name: 'Check: libretro images' }),
    ).toBeVisible();
    expect(
      within(panel).getByRole('heading', { name: 'The others that are on' }),
    ).toBeVisible();
    expect(
      within(panel).getByRole('button', { name: /^Wikidata Not checked/ }),
    ).toBeVisible();
    expect(panel).toHaveTextContent('Off or not available (4)');
    expect(panel).toHaveTextContent(
      'One request to libretro, SteamGridDB, and RetroAchievements.',
    );
  });

  it('«Check now» asks each one once, and the toast names them', async () => {
    const panel = await open('ok');
    const ask = vi.spyOn(backend, 'checkService');
    await userEvent.click(
      within(panel).getByRole('button', { name: 'Check now' }),
    );
    expect(
      await screen.findByText(
        'Responding: libretro images, SteamGridDB, and RetroAchievements.',
      ),
    ).toBeInTheDocument();
    expect(ask.mock.calls).toEqual([
      ['libretro'],
      ['steamgriddb'],
      ['retroachievements'],
    ]);
  });

  it('a block stays with its button while it is asked, and turns good', async () => {
    const panel = await open('down');
    const check = within(panel).getByRole('button', {
      name: 'Check: libretro images',
    });
    await userEvent.click(check);
    expect(
      await screen.findByText('libretro images are still not responding.'),
    ).toBeInTheDocument();
    expect(check).toHaveFocus();
    // It rests for a minute.
    await userEvent.click(check);
    expect(
      await screen.findByText('It was just checked. Wait 60 s.'),
    ).toBeInTheDocument();
    clock += 61_000;
    await userEvent.click(check);
    expect(
      await screen.findByText('libretro images are responding again.'),
    ).toBeInTheDocument();
    expect(check).toBeInTheDocument();
    expect(check).toHaveFocus();
    const block = within(panel).getByRole('group', {
      name: 'libretro images',
    });
    expect(block).toHaveAttribute('data-tone', 'good');
    expect(trigger()).toHaveAccessibleName('Integrations: nothing to report');
    // Only closing moves it to the others.
    await userEvent.keyboard('{Escape}');
    await userEvent.click(trigger());
    const again = await screen.findByRole('dialog', { name: 'Integrations' });
    expect(
      within(again).queryByRole('group', { name: 'libretro images' }),
    ).toBeNull();
  });

  it('while it asks, the button stays and is not pressed twice', async () => {
    const panel = await open('down');
    let answer: () => void = () => undefined;
    const ask = vi.spyOn(backend, 'checkService').mockImplementation(
      () =>
        new Promise((done) => {
          answer = () => done({ asked: true });
        }),
    );
    const check = within(panel).getByRole('button', {
      name: 'Check: libretro images',
    });
    await userEvent.click(check);
    expect(check).toHaveAttribute('aria-disabled', 'true');
    expect(check).toHaveFocus();
    expect(trigger()).toHaveAccessibleName('Integrations: checking…');
    await userEvent.click(check);
    expect(ask).toHaveBeenCalledTimes(1);
    await act(async () => answer());
    await waitFor(() => expect(check).not.toHaveAttribute('aria-disabled'));
  });

  it('without a connection it is one notice, with the last known below', async () => {
    const panel = await open('offline');
    expect(panel.querySelectorAll('.service-notice')).toHaveLength(1);
    expect(
      within(panel).getByRole('group', { name: 'No internet connection' }),
    ).toBeVisible();
    expect(
      within(panel).getByRole('heading', { name: 'Last known' }),
    ).toBeVisible();
    await userEvent.click(
      within(panel).getByRole('button', {
        name: 'Check: No internet connection',
      }),
    );
    expect(await screen.findByText('Still no connection.')).toBeInTheDocument();
  });

  /** libretro cannot be reached; `other` is how SteamGridDB stands once
   * it is asked, and `end` how Rust then tells libretro. */
  async function onlyLibretroLost(other: 'ok' | 'offline') {
    const panel = await open('ok');
    const views = await backend.integrationsStatus();
    let states: Record<string, ServiceState> = { libretro: 'offline' };
    const ask = vi.spyOn(backend, 'checkService');
    vi.spyOn(backend, 'integrationsStatus').mockImplementation(async () =>
      views.map((v) => {
        const state = states[v.id];
        return state
          ? { ...v, status: { state, since: 1_793_577_590, at: 1_793_577_590 } }
          : v;
      }),
    );
    ask.mockImplementation(async (id) => {
      if (id !== 'libretro')
        states =
          other === 'ok'
            ? { libretro: 'down', [id]: 'ok' }
            : { libretro: 'offline', [id]: 'offline' };
      return { asked: true };
    });
    await act(() => useIntegrationsStore.getState().load());
    await userEvent.click(
      within(panel).getByRole('button', {
        name: 'Check: No internet connection',
      }),
    );
    return ask;
  }

  it('with libretro alone lost, it asks another before blaming the connection', async () => {
    const ask = await onlyLibretroLost('ok');
    expect(
      await screen.findByText(/libretro images are not responding/),
    ).toBeInTheDocument();
    expect(screen.queryByText(/Still no connection/)).toBeNull();
    expect(ask.mock.calls).toEqual([['libretro'], ['steamgriddb']]);
  });

  it('two that cannot be reached are no connection, and nobody else is asked', async () => {
    const ask = await onlyLibretroLost('offline');
    expect(await screen.findByText('Still no connection.')).toBeInTheDocument();
    expect(ask).toHaveBeenCalledTimes(2);
  });

  it('Escape goes back to the item, and the panel takes focus itself', async () => {
    const panel = await open('down');
    expect(panel).toHaveFocus();
    await userEvent.keyboard('{Escape}');
    await waitFor(() => expect(trigger()).toHaveFocus());
  });

  it('opens the card in Settings, and coming back focuses the item', async () => {
    const panel = await open('both');
    await userEvent.click(
      within(panel).getByRole('button', { name: 'Set up: SteamGridDB' }),
    );
    await screen.findByRole('tablist', { name: 'Settings sections' });
    expect(useNavStore.getState().section).toBe('integrations');
    await userEvent.click(screen.getByRole('button', { name: 'Back' }));
    await waitFor(() => expect(trigger()).toHaveFocus());
  });

  it('speaks once when a service fails or recovers by itself', async () => {
    await atStart('ok');
    const said = () => screen.getByTestId('service-news').textContent;
    expect(said()).toBe('');
    const views = await backend.integrationsStatus();
    const as = (state: 'down' | 'ok') =>
      views.map((v) =>
        v.id === 'libretro'
          ? { ...v, status: { state, at: 1, since: 1, fresh_until: 9e9 } }
          : v,
      );
    act(() => useIntegrationsStore.setState({ views: as('down') }));
    expect(said()).toBe('libretro images are not responding.');
    act(() => useIntegrationsStore.setState({ views: as('ok') }));
    expect(said()).toBe('libretro images are responding again.');
    // A check of the person's says it in its toast.
    act(() => useIntegrationsStore.setState({ views: as('down'), busy: true }));
    expect(said()).toBe('libretro images are responding again.');
  });
});
