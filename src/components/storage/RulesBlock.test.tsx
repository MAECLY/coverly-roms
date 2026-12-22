import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import App from '@/App';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend, type Backend } from '@/ipc/backend';
import { createMockBackend } from '@/ipc/mock/mockBackend';
import type { MockLibraryScenario } from '@/ipc/mock/mockLibraryDb';
import { resetLibraryStore } from '@/stores/libraryStore';
import { resetMyLibraryStore } from '@/stores/myLibraryStore';
import { resetNavStore, useNavStore } from '@/stores/navStore';
import { resetSettingsStore } from '@/stores/settingsStore';
import { resetStorageJobStore } from '@/stores/storageJobStore';
import { resetStorageStore, useStorageStore } from '@/stores/storageStore';

let backend: Backend;

async function open(
  library: MockLibraryScenario = 'two-locations',
  rules: Record<string, string> = {},
) {
  backend = createMockBackend({ delayMs: 0, storage: null, library });
  for (const [system, root] of Object.entries(rules))
    await backend.setLocationRule(system, root);
  setBackend(backend);
  useNavStore.getState().openStorage();
  render(
    <I18nProvider locale="es">
      <App />
    </I18nProvider>,
  );
  await waitFor(() => expect(useStorageStore.getState().status).toBe('ready'));
}
const block = () =>
  screen.findByRole('region', { name: 'Dónde van los juegos nuevos' });

describe('RulesBlock', () => {
  beforeEach(() => {
    resetLibraryStore();
    resetMyLibraryStore();
    resetSettingsStore();
    resetNavStore();
    resetStorageStore();
    resetStorageJobStore();
  });
  afterEach(() => setBackend(null));

  it('rules_read_as_one_sentence_per_location', async () => {
    await open('two-locations', {
      ps3: 'root-arcade',
      switch: 'root-arcade',
      ps4: 'root-main',
    });
    const b = await block();
    await waitFor(() =>
      expect(b).toHaveTextContent(
        'Nintendo Switch y Sony PlayStation 3 van a TinyExt.',
      ),
    );
    expect(b).toHaveTextContent('Sony PlayStation 4 va a Macintosh HD.');
    expect(b).toHaveTextContent('Todo lo demás va a Macintosh HD.');
  });

  it('without rules everything goes to the main location', async () => {
    await open();
    expect(await block()).toHaveTextContent('Todos van a Macintosh HD.');
  });

  it('one location has nothing to choose', async () => {
    await open('fresh');
    expect(
      screen.queryByRole('region', { name: 'Dónde van los juegos nuevos' }),
    ).toBeNull();
  });

  it('misplaced_games_open_the_move_dialog', async () => {
    await open('two-locations', { switch: 'root-arcade' });
    const b = await block();
    await waitFor(() =>
      expect(b).toHaveTextContent(
        /\d+ juegos de Nintendo Switch están en Macintosh HD/,
      ),
    );
    await userEvent.click(within(b).getByRole('button', { name: 'Moverlos…' }));
    const dialog = await screen.findByRole('dialog', { name: /^Mover/ });
    await waitFor(() =>
      expect(
        within(dialog).getByRole('radio', { name: /TinyExt/ }),
      ).toBeChecked(),
    );
  });

  it('rule_to_offline_location_says_so', async () => {
    await open('two-roots', { switch: 'root-arcade' });
    const b = await block();
    expect(b).toHaveTextContent(/TinyExt no está conectada/);
    expect(within(b).queryByRole('button', { name: 'Moverlos…' })).toBeNull();
  });

  it('the dialog adds, changes and removes rules on save only', async () => {
    await open('two-locations', { ps3: 'root-arcade' });
    await userEvent.click(
      within(await block()).getByRole('button', { name: 'Cambiar…' }),
    );
    let dialog = await screen.findByRole('dialog');
    await userEvent.selectOptions(
      within(dialog).getByRole('combobox', { name: 'Sony PlayStation 3' }),
      'root-main',
    );
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Cancelar' }),
    );
    expect((await backend.libraryStorage()).rules).toEqual([
      { system_id: 'ps3', root_id: 'root-arcade' },
    ]);

    await userEvent.click(
      within(await block()).getByRole('button', { name: 'Cambiar…' }),
    );
    dialog = await screen.findByRole('dialog');
    await userEvent.selectOptions(
      within(dialog).getByRole('combobox', { name: 'Sony PlayStation 3' }),
      '',
    );
    await userEvent.selectOptions(
      within(dialog).getByRole('combobox', { name: 'Añadir un sistema' }),
      'switch',
    );
    await userEvent.selectOptions(
      within(dialog).getByRole('combobox', { name: 'Nintendo Switch' }),
      'root-arcade',
    );
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Guardar' }),
    );
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect((await backend.libraryStorage()).rules).toEqual([
      { system_id: 'switch', root_id: 'root-arcade' },
    ]);
  });
});
