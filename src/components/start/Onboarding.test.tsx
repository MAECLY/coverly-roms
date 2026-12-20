import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import App from '@/App';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import {
  createMockBackend,
  MOCK_LIBRARY_HOME,
  type MockBackend,
} from '@/ipc/mock/mockBackend';
import { ONBOARDING_KEY, setOnboardingSkipped } from '@/lib/onboarding';
import { resetLibraryStore } from '@/stores/libraryStore';
import { resetMyLibraryStore } from '@/stores/myLibraryStore';
import { resetNavStore } from '@/stores/navStore';
import { resetSettingsStore } from '@/stores/settingsStore';

let backend: MockBackend;

function use(library: 'none' | 'two-roots', folder?: string) {
  backend = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    library,
    ...(folder ? { folder } : {}),
  });
  setBackend(backend);
}

async function block() {
  render(
    <I18nProvider locale="es">
      <App />
    </I18nProvider>,
  );
  return screen.findByRole('region', { name: 'Mi biblioteca' });
}

const click = (el: HTMLElement) => userEvent.click(el);

describe('onboarding (library A.2 D50/D51)', () => {
  beforeEach(() => {
    resetLibraryStore();
    resetMyLibraryStore();
    resetSettingsStore();
    resetNavStore();
    setOnboardingSkipped(false);
  });
  afterEach(() => {
    setBackend(null);
    setOnboardingSkipped(false);
  });

  it('choose_is_a_radio_group_and_continue_waits_for_a_choice', async () => {
    use('none');
    const lib = await block();
    expect(await within(lib).findByText('Paso 1 de 3')).toBeInTheDocument();
    const title = within(lib).getByRole('heading', {
      name: 'Crea tu biblioteca',
    });
    expect(title).toHaveFocus();
    const group = within(lib).getByRole('radiogroup', {
      name: 'Cómo empezar',
    });
    const radios = within(group).getAllByRole('radio');
    expect(radios).toHaveLength(2);
    expect(radios.every((r) => r.getAttribute('aria-checked') === 'false'));
    expect(
      within(lib).getByRole('button', { name: 'Continuar' }),
    ).toBeDisabled();
    await click(within(group).getByRole('radio', { name: 'Empiezo de cero' }));
    expect(
      within(lib).getByRole('button', { name: 'Continuar' }),
    ).toBeEnabled();
    expect(
      within(group).getByRole('radio', { name: 'Empiezo de cero' }),
    ).toHaveAccessibleDescription(
      'Coverly crea tu carpeta de juegos con una carpeta por sistema y te explica qué va en cada una.',
    );
  });

  it('not_now_leaves_the_invitation_and_is_remembered', async () => {
    use('none');
    const lib = await block();
    await click(await within(lib).findByRole('button', { name: 'Ahora no' }));
    expect(
      within(lib).getByRole('button', { name: 'Crear biblioteca…' }),
    ).toBeInTheDocument();
    expect(localStorage.getItem(ONBOARDING_KEY)).toBe('skipped');
    await click(
      within(lib).getByRole('button', { name: 'Ver la guía de primer uso' }),
    );
    expect(await within(lib).findByText('Paso 1 de 3')).toBeInTheDocument();
    expect(localStorage.getItem(ONBOARDING_KEY)).toBeNull();
  });

  it('have_reads_the_folder_then_creates_the_library', async () => {
    use('none', MOCK_LIBRARY_HOME);
    const lib = await block();
    await click(
      await within(lib).findByRole('radio', { name: 'Ya tengo juegos' }),
    );
    await click(within(lib).getByRole('button', { name: 'Continuar' }));
    expect(within(lib).getByText('Paso 2 de 3')).toBeInTheDocument();
    await click(within(lib).getByRole('button', { name: 'Elegir carpeta…' }));
    // The summary is still step 2: «Listo» is the only step 3.
    expect(
      await within(lib).findByText(
        /Coverly solo escribe aquí cuando tú lo pides/,
      ),
    ).toBeInTheDocument();
    expect(within(lib).getByText('Paso 2 de 3')).toBeInTheDocument();
    // Focus moves in an effect after the summary renders: on a slow
    // runner the text can be there a tick before the focus.
    await waitFor(() =>
      expect(
        within(lib).getByRole('heading', { name: '~/Documents/ROMS' }),
      ).toHaveFocus(),
    );
    expect(within(lib).getByLabelText('Nombre')).toHaveValue('Mi biblioteca');
    expect(
      within(lib).getByText(
        'Esta carpeta será tu ubicación principal. No se mueve nada al crear la biblioteca.',
      ),
    ).toBeInTheDocument();
    await click(within(lib).getByRole('button', { name: 'Crear biblioteca' }));
    expect(
      await within(lib).findByRole('heading', {
        name: 'Listo: tu biblioteca está en ~/Documents/ROMS.',
      }),
    ).toBeInTheDocument();
    // Nothing to undo: no folder was made.
    expect(
      within(lib).queryByRole('button', {
        name: 'Deshacer las carpetas creadas',
      }),
    ).toBeNull();
    await click(within(lib).getByRole('button', { name: 'Abrir biblioteca' }));
    await waitFor(() =>
      expect(
        screen.queryByRole('region', { name: 'Mi biblioteca' }),
      ).toBeNull(),
    );
  });

  it('have_an_empty_folder_says_it_can_be_created_anyway', async () => {
    use('none', '/Volumes/Nuevo/Juegos');
    const lib = await block();
    await click(
      await within(lib).findByRole('radio', { name: 'Ya tengo juegos' }),
    );
    await click(within(lib).getByRole('button', { name: 'Continuar' }));
    await click(within(lib).getByRole('button', { name: 'Elegir carpeta…' }));
    expect(
      await within(lib).findByText(
        'No hay juegos en esta carpeta todavía. Puedes crearla igual y añadirlos después.',
      ),
    ).toBeInTheDocument();
  });

  it('have_offers_the_suggested_folder', async () => {
    use('none');
    const lib = await block();
    await click(
      await within(lib).findByRole('radio', { name: 'Ya tengo juegos' }),
    );
    await click(within(lib).getByRole('button', { name: 'Continuar' }));
    await click(
      within(lib).getByRole('button', { name: 'Usar ~/Documents/ROMS' }),
    );
    // The summary is still step 2: «Listo» is the only step 3.
    expect(
      await within(lib).findByText(
        /Coverly solo escribe aquí cuando tú lo pides/,
      ),
    ).toBeInTheDocument();
    expect(within(lib).getByText('Paso 2 de 3')).toBeInTheDocument();
  });

  it('fresh_lists_systems_by_family_with_nothing_picked', async () => {
    use('none');
    const lib = await block();
    await click(
      await within(lib).findByRole('radio', { name: 'Empiezo de cero' }),
    );
    await click(within(lib).getByRole('button', { name: 'Continuar' }));
    expect(
      await within(lib).findByRole('group', { name: 'Consolas' }),
    ).toBeInTheDocument();
    expect(
      within(lib).getByRole('group', { name: 'Portátiles' }),
    ).toBeVisible();
    expect(
      within(lib)
        .getAllByRole('checkbox')
        .every((c) => c.getAttribute('aria-checked') === 'false'),
    ).toBe(true);
    expect(within(lib).getByLabelText('Dónde guardar tus juegos')).toHaveValue(
      '/Users/me/Documents/ROMs',
    );
    expect(
      within(lib).getByRole('button', { name: 'Crear biblioteca y carpetas' }),
    ).toBeDisabled();
    // The tree uses PS4 and SNES while nothing is picked.
    const tree = within(lib).getByRole('figure', {
      name: 'Así se organiza cada juego',
    });
    expect(within(tree).getByText('Sony PlayStation 4/')).toBeInTheDocument();
    expect(within(tree).getByText('el juego base')).toBeInTheDocument();
    expect(
      within(tree).getByText('los juegos retro van sueltos en su sistema'),
    ).toBeInTheDocument();
  });

  it('fresh_search_then_select_all_picks_only_what_is_shown', async () => {
    use('none');
    const lib = await block();
    await click(
      await within(lib).findByRole('radio', { name: 'Empiezo de cero' }),
    );
    await click(within(lib).getByRole('button', { name: 'Continuar' }));
    await within(lib).findByRole('group', { name: 'Consolas' });
    await userEvent.type(
      within(lib).getByRole('searchbox', { name: 'Buscar sistema…' }),
      'game boy',
    );
    const shown = within(lib).getAllByRole('checkbox');
    expect(shown.length).toBeGreaterThan(0);
    // With a search, the button says it picks only what is shown.
    await click(
      within(lib).getByRole('button', {
        name: `Elegir los ${shown.length} visibles`,
      }),
    );
    expect(
      within(lib).getByText(`Sistemas elegidos: ${shown.length}`),
    ).toBeInTheDocument();
    await click(within(lib).getByRole('button', { name: 'Quitar todos' }));
    expect(within(lib).getByText('Sistemas elegidos: 0')).toBeInTheDocument();
    expect(
      within(lib).queryByRole('button', { name: 'Quitar todos' }),
    ).not.toBeInTheDocument();
  });

  it('fresh_creates_folders_then_undo_removes_them', async () => {
    use('none');
    const lib = await block();
    await click(
      await within(lib).findByRole('radio', { name: 'Empiezo de cero' }),
    );
    await click(within(lib).getByRole('button', { name: 'Continuar' }));
    await click(
      await within(lib).findByRole('checkbox', { name: 'Sony PlayStation 4' }),
    );
    await click(
      within(lib).getByRole('checkbox', { name: 'Game Boy Advance' }),
    );
    const tree = within(lib).getByRole('figure', {
      name: 'Así se organiza cada juego',
    });
    expect(within(tree).getByText('Game Boy Advance/')).toBeInTheDocument();
    expect(within(tree).getByText('Nombre del juego (USA).gba')).toBeVisible();
    await click(
      within(lib).getByRole('button', { name: 'Crear biblioteca y carpetas' }),
    );
    expect(
      await within(lib).findByRole('heading', {
        name: 'Listo: tu biblioteca está en ~/Documents/ROMs.',
      }),
    ).toBeInTheDocument();
    await click(
      within(lib).getByRole('button', {
        name: 'Deshacer las carpetas creadas',
      }),
    );
    expect(
      await within(lib).findByText('Se han quitado 2 carpetas vacías.'),
    ).toBeInTheDocument();
    expect(
      within(lib).queryByRole('button', {
        name: 'Deshacer las carpetas creadas',
      }),
    ).toBeNull();
  });

  it('fresh_on_a_folder_with_files_offers_already_have_games', async () => {
    use('none', MOCK_LIBRARY_HOME);
    const lib = await block();
    await click(
      await within(lib).findByRole('radio', { name: 'Empiezo de cero' }),
    );
    await click(within(lib).getByRole('button', { name: 'Continuar' }));
    await click(
      await within(lib).findByRole('checkbox', { name: 'Sony PlayStation 4' }),
    );
    await click(within(lib).getByRole('button', { name: 'Cambiar…' }));
    await click(
      within(lib).getByRole('button', { name: 'Crear biblioteca y carpetas' }),
    );
    expect(
      await within(lib).findByText(
        'Esa carpeta ya tiene archivos. ¿La usamos como «Ya tengo juegos»?',
      ),
    ).toBeInTheDocument();
    await click(within(lib).getByRole('button', { name: 'Ya tengo juegos' }));
    // The summary is still step 2: «Listo» is the only step 3.
    expect(
      await within(lib).findByText(
        /Coverly solo escribe aquí cuando tú lo pides/,
      ),
    ).toBeInTheDocument();
    expect(within(lib).getByText('Paso 2 de 3')).toBeInTheDocument();
  });

  it('tour_with_a_library_explains_without_creating', async () => {
    use('two-roots');
    const lib = await block();
    await click(
      await within(lib).findByRole('button', {
        name: 'Ver la guía de primer uso',
      }),
    );
    expect(
      within(lib).getByRole('heading', { name: 'Guía de primer uso' }),
    ).toBeInTheDocument();
    expect(within(lib).queryByText('Paso 1 de 3')).toBeNull();
    await click(within(lib).getByRole('radio', { name: 'Empiezo de cero' }));
    await click(within(lib).getByRole('button', { name: 'Continuar' }));
    expect(
      await within(lib).findByRole('figure', {
        name: 'Así se organiza cada juego',
      }),
    ).toBeInTheDocument();
    expect(within(lib).queryByRole('checkbox')).toBeNull();
    expect(
      within(lib).queryByRole('button', {
        name: 'Crear biblioteca y carpetas',
      }),
    ).toBeNull();
    await click(within(lib).getByRole('button', { name: 'Atrás' }));
    await click(within(lib).getByRole('button', { name: 'Cerrar la guía' }));
    expect(
      within(lib).getByRole('heading', { name: 'Mi biblioteca', level: 3 }),
    ).toBeInTheDocument();
    // Closing the tour is not «Ahora no».
    expect(localStorage.getItem(ONBOARDING_KEY)).toBeNull();
  });

  it('tour_already_have_games_adds_a_location', async () => {
    use('two-roots', '/Volumes/Nuevo/Juegos');
    const lib = await block();
    await click(
      await within(lib).findByRole('button', {
        name: 'Ver la guía de primer uso',
      }),
    );
    await click(within(lib).getByRole('radio', { name: 'Ya tengo juegos' }));
    await act(() =>
      click(within(lib).getByRole('button', { name: 'Continuar' })),
    );
    expect(
      await within(lib).findByText('/Volumes/Nuevo/Juegos'),
    ).toBeInTheDocument();
    expect(
      within(lib).queryByRole('heading', { name: 'Guía de primer uso' }),
    ).toBeNull();
  });
});
