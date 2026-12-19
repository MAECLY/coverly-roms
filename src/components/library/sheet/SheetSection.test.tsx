import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, MOCK_LIBRARIES } from '@/ipc/mock/mockBackend';
import type { LibraryView } from '@/ipc/types';
import { useSheetStore } from '@/stores/sheetStore';
import { useViewStore } from '@/stores/viewStore';

import { SheetSection } from './SheetSection';

let lib: LibraryView;

async function open(search = '') {
  window.history.replaceState({}, '', `/${search}`);
  const b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    storage: null,
    pauseAfter: null,
  });
  setBackend(b);
  lib = await b.openLibrary(MOCK_LIBRARIES[1].path);
}

function section(locale: 'es' | 'en' = 'es', away = false) {
  render(
    <I18nProvider locale={locale}>
      <SheetSection
        generation={lib.generation}
        entryId={0}
        location={null}
        away={away}
      />
    </I18nProvider>,
  );
  return screen.getByRole('region', { name: /Ficha|Game sheet/ });
}

const row = (sec: HTMLElement, field: string) =>
  sec.querySelector<HTMLElement>(`.sheet-row[data-field="${field}"]`)!;

describe('SheetSection (tanda B §8.2)', () => {
  beforeEach(() => open());
  afterEach(() => {
    useSheetStore.getState().clear();
    useViewStore.getState().reset();
    setBackend(null);
    window.history.replaceState({}, '', '/');
  });

  it('shows each fact with where it came from, never a colour per source', async () => {
    const sec = section();
    await waitFor(() => expect(row(sec, 'developer')).toBeTruthy());
    const dev = row(sec, 'developer');
    expect(within(dev).getByText('Desarrolladora')).toBeInTheDocument();
    expect(dev.querySelector('.sheet-origin')?.textContent).toMatch(/GameTDB/);
    // One description in the panel, the UI language's.
    expect(
      sec.querySelectorAll('.sheet-row[data-field="description"]'),
    ).toHaveLength(1);
    expect(row(sec, 'description').textContent).toMatch(/\(español\)/);
    // The title is the panel's heading, not a row.
    expect(row(sec, 'title')).toBeNull();
    // Each age-rating organisation is its own row.
    expect(
      sec.querySelectorAll('.sheet-row[data-field="age-rating"]'),
    ).toHaveLength(2);
  });

  it('edits a field in place and reverts to the source by name', async () => {
    const user = userEvent.setup();
    const sec = section();
    await waitFor(() => expect(row(sec, 'developer')).toBeTruthy());
    await user.click(
      within(row(sec, 'developer')).getByRole('button', {
        name: 'Editar Desarrolladora',
      }),
    );
    const input = within(row(sec, 'developer')).getByRole('textbox', {
      name: 'Desarrolladora',
    });
    expect(input).toHaveFocus();
    await user.clear(input);
    await user.type(input, 'Mi estudio, Otro{Enter}');
    await waitFor(() =>
      expect(row(sec, 'developer').textContent).toMatch(/Mi estudio, Otro/),
    );
    expect(
      within(row(sec, 'developer')).getByText('Editado por ti'),
    ).toBeInTheDocument();
    await user.click(
      within(row(sec, 'developer')).getByRole('button', {
        name: 'Volver a GameTDB',
      }),
    );
    await waitFor(() =>
      expect(
        within(row(sec, 'developer')).queryByText('Editado por ti'),
      ).toBeNull(),
    );
  });

  it('Escape restores the row without saving', async () => {
    const user = userEvent.setup();
    const sec = section();
    await waitFor(() => expect(row(sec, 'players')).toBeTruthy());
    const before = row(sec, 'players').textContent;
    await user.click(
      within(row(sec, 'players')).getByRole('button', {
        name: 'Editar Jugadores',
      }),
    );
    const min = within(row(sec, 'players')).getByRole('textbox', {
      name: 'Mínimo',
    });
    await user.clear(min);
    await user.type(min, '3{Escape}');
    expect(row(sec, 'players').textContent).toBe(before);
    expect(
      within(row(sec, 'players')).getByRole('button', {
        name: 'Editar Jugadores',
      }),
    ).toHaveFocus();
  });

  it('refuses a value Rust would refuse, before sending it', async () => {
    const user = userEvent.setup();
    const sec = section();
    await waitFor(() => expect(row(sec, 'release-date')).toBeTruthy());
    await user.click(
      within(row(sec, 'release-date')).getByRole('button', {
        name: /^Editar Lanzamiento/,
      }),
    );
    const input = within(row(sec, 'release-date')).getByRole('textbox');
    await user.clear(input);
    await user.type(input, '2003-02-30{Enter}');
    expect(
      within(row(sec, 'release-date')).getByRole('alert'),
    ).toBeInTheDocument();
    expect(input).toHaveAttribute('aria-invalid', 'true');
  });

  it('an away game is read-only: no edit buttons, no refresh', async () => {
    const sec = section('es', true);
    await waitFor(() => expect(row(sec, 'developer')).toBeTruthy());
    expect(
      within(sec).queryAllByRole('button', { name: /^Editar/ }),
    ).toHaveLength(0);
    expect(
      within(sec).getByRole('button', { name: /Actualizar desde las fuentes/ }),
    ).toBeDisabled();
    // The full sheet still opens.
    expect(
      within(sec).getByRole('button', { name: /Ver ficha completa/ }),
    ).toBeEnabled();
  });

  it('opens the full sheet', async () => {
    const user = userEvent.setup();
    const sec = section('en');
    await user.click(
      within(sec).getByRole('button', { name: /Open full sheet/ }),
    );
    expect(useViewStore.getState().fullSheet).toEqual({
      generation: lib.generation,
      id: 0,
    });
  });

  it('refresh shows what each source said', async () => {
    const user = userEvent.setup();
    const sec = section('en');
    await waitFor(() => expect(row(sec, 'developer')).toBeTruthy());
    // The mock game was refreshed an hour ago (its ScreenScraper rows
    // come from that refresh).
    expect(within(sec).getByText(/^Refreshed /)).toBeInTheDocument();
    expect(within(sec).getByText('ScreenScraper: done')).toBeInTheDocument();
    await user.click(
      within(sec).getByRole('button', { name: /Refresh from sources/ }),
    );
    await waitFor(() =>
      expect(within(sec).getByText(/^Refreshed /)).toBeInTheDocument(),
    );
    expect(within(sec).getByText('GameTDB: done')).toBeInTheDocument();
  });
});

describe('SheetSection with the drive away (mockSheet=offline)', () => {
  beforeEach(() => open('?mockSheet=offline'));
  afterEach(() => {
    useSheetStore.getState().clear();
    setBackend(null);
    window.history.replaceState({}, '', '/');
  });

  it('shows the facts without any way to change them', async () => {
    const sec = section('en');
    await waitFor(() => expect(row(sec, 'developer')).toBeTruthy());
    expect(
      within(sec).queryAllByRole('button', { name: /^Edit / }),
    ).toHaveLength(0);
  });
});
