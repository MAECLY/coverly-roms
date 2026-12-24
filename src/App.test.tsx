import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import { cleanup, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import App from './App';
import { I18nProvider } from './i18n/I18nProvider';
import { setBackend } from './ipc/backend';
import { createMockBackend } from './ipc/mock/mockBackend';
import { createTauriBackend } from './ipc/tauriBackend';
import { resetLibraryStore } from './stores/libraryStore';
import { useNavStore } from './stores/navStore';

function renderApp(locale: 'en' | 'es' = 'en') {
  return render(
    <I18nProvider locale={locale}>
      <App />
    </I18nProvider>,
  );
}

describe('App start screen', () => {
  beforeEach(() => {
    setBackend(createMockBackend({ delayMs: 0 }));
    resetLibraryStore();
  });
  afterEach(() => {
    // The app lets go of its events while they are still mocked.
    cleanup();
    setBackend(null);
    clearMocks();
  });

  // Inicio is the library's home (library spec §8.1): the wordmark sits
  // small in the header and «Mi biblioteca» takes the hero's place.
  it('shows the wordmark and my library', () => {
    renderApp();
    expect(
      screen.getByRole('heading', { level: 1, name: 'Coverly ROMs' }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole('heading', { level: 2, name: 'My library' }),
    ).toBeInTheDocument();
  });

  it('shows my library in Spanish', () => {
    renderApp('es');
    expect(
      screen.getByRole('heading', { level: 2, name: 'Mi biblioteca' }),
    ).toBeInTheDocument();
  });

  it('has an enabled Open folder button', () => {
    renderApp();
    expect(screen.getByRole('button', { name: 'Open folder…' })).toBeEnabled();
  });

  it('renders a dash for versions until the backend answers', () => {
    renderApp();
    expect(screen.getByText('Version —')).toBeInTheDocument();
    expect(screen.getByText('Core —')).toBeInTheDocument();
  });

  it('shows the versions reported by app_info inside Tauri', async () => {
    mockIPC(
      (cmd) =>
        cmd === 'app_info'
          ? {
              name: 'Coverly ROMs',
              version: '9.9.9',
              core_version: '1.2.3',
              platform: 'macos',
            }
          : undefined,
      { shouldMockEvents: true },
    );
    setBackend(createTauriBackend());
    renderApp();
    expect(await screen.findByText('Version 9.9.9')).toBeInTheDocument();
    expect(screen.getByText('Core 1.2.3')).toBeInTheDocument();
  });
});

describe('App organise screen', () => {
  beforeEach(() => {
    setBackend(createMockBackend({ delayMs: 0 }));
    resetLibraryStore();
  });
  afterEach(() => {
    useNavStore.getState().closeOrganize();
    setBackend(null);
  });

  it('shows the organise screen and goes back to Start', async () => {
    useNavStore.getState().openOrganize('/Users/demo/Downloads/roms');
    renderApp();
    expect(
      screen.getByRole('heading', { level: 1, name: 'Organise by system' }),
    ).toBeInTheDocument();
    screen.getByRole('button', { name: 'Back' }).click();
    expect(
      await screen.findByRole('heading', { level: 1, name: 'Coverly ROMs' }),
    ).toBeInTheDocument();
  });
});
