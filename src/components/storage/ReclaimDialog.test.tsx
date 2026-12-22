import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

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
import { resetStorageStore } from '@/stores/storageStore';

let backend: Backend;

async function block(
  library: MockLibraryScenario = 'two-locations',
  prepare?: (b: Backend) => void,
) {
  backend = createMockBackend({ delayMs: 0, storage: null, library });
  prepare?.(backend);
  setBackend(backend);
  useNavStore.getState().openStorage();
  render(
    <I18nProvider locale="es">
      <App />
    </I18nProvider>,
  );
  return screen.findByRole('region', { name: 'Liberar espacio' });
}

async function review(b: HTMLElement, what: RegExp) {
  const row = await within(b).findByRole('listitem', { name: what });
  await userEvent.click(
    await within(row).findByRole('button', { name: 'Revisar…' }),
  );
  return screen.findByRole('dialog', { name: what });
}

describe('ReclaimBlock', () => {
  beforeEach(() => {
    resetLibraryStore();
    resetMyLibraryStore();
    resetSettingsStore();
    resetNavStore();
    resetStorageStore();
    resetStorageJobStore();
  });
  afterEach(() => {
    vi.restoreAllMocks();
    setBackend(null);
  });

  it('nothing_is_preselected', async () => {
    const dialog = await review(await block(), /Actualizaciones antiguas/);
    for (const box of within(dialog).getAllByRole('checkbox'))
      expect(box).not.toBeChecked();
    expect(
      within(dialog).getByRole('button', { name: 'Enviar a la Papelera' }),
    ).toBeDisabled();
    // Each says which one stays.
    expect(dialog).toHaveTextContent(/Se queda Aurora Tales \[v196608\]\.nsp/);
  });

  it('says_when_the_space_comes_back', async () => {
    const dialog = await review(await block(), /Actualizaciones antiguas/);
    expect(
      within(dialog).getByRole('radio', { name: 'A la Papelera' }),
    ).toBeChecked();
    expect(dialog).toHaveTextContent(
      'El espacio vuelve al vaciar la Papelera.',
    );
    await userEvent.click(
      within(dialog).getByRole('radio', { name: /_Duplicados/ }),
    );
    expect(dialog).toHaveTextContent(
      /El espacio no vuelve hasta que borres esa carpeta/,
    );
  });

  it('a demo that is a folder goes to the folder, and it is said', async () => {
    const dialog = await review(await block(), /Demos con el juego completo/);
    expect(dialog).toHaveTextContent(
      /Las demos que son una carpeta van siempre a _Duplicados/,
    );
  });

  it('a disk without a Trash is never sent there', async () => {
    const dialog = await review(
      await block('two-locations', (b) => {
        const real = b.libraryStorage.bind(b);
        vi.spyOn(b, 'libraryStorage').mockImplementation(async () => ({
          ...(await real()),
          without_trash: ['root-main'],
        }));
      }),
      /Actualizaciones antiguas/,
    );
    expect(
      within(dialog).getByRole('radio', { name: 'A la Papelera' }),
    ).toBeDisabled();
    expect(
      within(dialog).getByRole('radio', { name: /_Duplicados/ }),
    ).toBeChecked();
    expect(dialog).toHaveTextContent(/Macintosh HD.*no tiene Papelera/);
  });

  it('offline_locations_are_named_as_not_looked_at', async () => {
    expect(await block('two-roots')).toHaveTextContent(
      'No se ha mirado en TinyExt, que no está conectada.',
    );
  });

  it('nothing to free is said without a button', async () => {
    const b = await block('two-locations', (x) => {
      vi.spyOn(x, 'reclaimSuggestions').mockResolvedValue([]);
    });
    await waitFor(() => expect(b).toHaveTextContent('Ninguna'));
    expect(within(b).queryByRole('button', { name: 'Revisar…' })).toBeNull();
  });

  it('applied_reclaim_can_be_undone', async () => {
    const b = await block();
    const before = await backend.reclaimSuggestions();
    const dialog = await review(b, /Actualizaciones antiguas/);
    await userEvent.click(
      within(dialog).getByRole('checkbox', { name: 'Seleccionar todo' }),
    );
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Enviar a la Papelera' }),
    );
    const done = await screen.findByRole('dialog', { name: /apartados$/ });
    expect((await backend.reclaimSuggestions()).length).toBeLessThan(
      before.length,
    );
    await userEvent.click(
      within(done).getByRole('button', { name: 'Deshacer' }),
    );
    await screen.findByRole('dialog', { name: 'Archivos devueltos' });
    expect(await backend.reclaimSuggestions()).toEqual(before);
  });

  it('finds duplicates in the whole library and comes back here', async () => {
    const b = await block();
    const plan = vi.spyOn(backend, 'dedupePlan');
    await userEvent.click(within(b).getByRole('button', { name: 'Buscar' }));
    await waitFor(() =>
      expect(plan).toHaveBeenCalledWith(null, expect.anything()),
    );
    useNavStore.getState().closeDuplicates();
    expect(useNavStore.getState().screen).toBe('storage');
  });

  it('a demo with a licence inside stays and says why', async () => {
    const b = await block('two-locations', (backend) => {
      const real = backend.reclaimSuggestions.bind(backend);
      backend.reclaimSuggestions = async () =>
        (await real()).map((i) =>
          i.kind === 'demo'
            ? { ...i, licences: [`${i.files[0]}/LICDIR/demo.rap`] }
            : i,
        );
    });
    const dialog = await review(b, /Demos/);
    expect(dialog).toHaveTextContent(/licencia demo\.rap/);
    for (const box of within(dialog).getAllByRole('checkbox'))
      expect(box).toBeDisabled();
  });
});
