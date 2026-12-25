// The jobs panel across locations (library A.2 D54–D57, §24.5).
import { act, render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { JobsPanel } from '@/components/fill/JobsPanel';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { createMockBackend } from '@/ipc/mock/mockBackend';
import type { JobHistoryItem, JobView, LibraryView } from '@/ipc/types';
import { useJobStore } from '@/stores/jobStore';
import { twoLocationView } from '@/test/twoLocations';

const paused = (over: Partial<JobView> = {}): JobView =>
  ({
    id: 4,
    generation: 1,
    state: 'paused',
    progress: null,
    paused: {
      phase: 'apply',
      kind: 'volume',
      detail: '/Volumes/TinyExt',
      location: { id: 'loc-tiny', label: 'TinyExt' },
    },
    plan: null,
    decided: 0,
    skipped: 0,
    journals: ['j-main', 'j-tiny'],
    locations: [
      { id: 'loc-main', label: 'Macintosh HD', state: 'done' },
      { id: 'loc-tiny', label: 'TinyExt', state: 'paused' },
    ],
    locations_written: ['loc-main'],
    result: null,
    error: null,
    ...over,
  }) as JobView;

const hist = (over: Partial<JobHistoryItem>): JobHistoryItem => ({
  job: 'j',
  root: '/Users/me/ROMS',
  created_at: '2026-12-19T10:00:00Z',
  entries: 1,
  complete: true,
  undone: false,
  kind: 'fill',
  undoable: true,
  ...over,
});

function panel(view: LibraryView) {
  return render(
    <I18nProvider locale="es">
      <JobsPanel view={view} onClose={() => undefined} />
    </I18nProvider>,
  );
}

describe('jobs panel across locations', () => {
  beforeEach(() => {
    setBackend(createMockBackend({ delayMs: 0, storage: null }));
    useJobStore.getState().reset();
    // The panel loads the history on open; these tests set it.
    useJobStore.setState({ loadHistory: () => Promise.resolve() });
  });
  afterEach(() => {
    useJobStore.getState().reset();
    vi.restoreAllMocks();
    setBackend(null);
  });

  it('pause_names_the_drive', () => {
    useJobStore.setState({ job: paused() });
    panel(twoLocationView());
    const banner = screen.getByRole('alert');
    expect(banner).toHaveTextContent(
      'En pausa: TinyExt se ha desconectado. Conéctalo para continuar.',
    );
    expect(
      within(banner).getByRole('button', { name: 'Continuar sin TinyExt' }),
    ).toBeEnabled();
  });

  it('resume_enabled_only_when_location_online', async () => {
    const resume = vi.fn(() => Promise.resolve(true));
    useJobStore.setState({ job: paused(), resume });
    const { rerender } = panel(twoLocationView({ tiny: 'offline' }));
    const button = screen.getByRole('button', { name: 'Reanudar' });
    expect(button).toHaveAttribute('aria-disabled', 'true');
    act(() => button.focus());
    expect(await screen.findByRole('tooltip')).toHaveTextContent(
      'Conecta TinyExt para continuar.',
    );
    await userEvent.click(button);
    expect(resume).not.toHaveBeenCalled();
    // The reconnect refresh shows it online: the button works, and
    // nothing resumed on its own.
    rerender(
      <I18nProvider locale="es">
        <JobsPanel
          view={twoLocationView({ tiny: 'online' })}
          onClose={() => undefined}
        />
      </I18nProvider>,
    );
    const ready = screen.getByRole('button', { name: 'Reanudar' });
    expect(ready).not.toHaveAttribute('aria-disabled');
    expect(resume).not.toHaveBeenCalled();
    await userEvent.click(ready);
    expect(resume).toHaveBeenCalledTimes(1);
  });

  it('skip_location_calls_backend', async () => {
    const skipLocation = vi.fn(() => Promise.resolve(true));
    useJobStore.setState({ job: paused(), skipLocation });
    panel(twoLocationView());
    await userEvent.click(
      screen.getByRole('button', { name: 'Continuar sin TinyExt' }),
    );
    expect(skipLocation).toHaveBeenCalledTimes(1);
  });

  it('part_list_only_with_two_parts', () => {
    useJobStore.setState({ job: paused() });
    const { unmount } = panel(twoLocationView());
    expect(screen.getByText('Portadas en 2 ubicaciones')).toBeInTheDocument();
    expect(screen.getByText('Hecho')).toBeInTheDocument();
    expect(screen.getAllByText('En pausa').length).toBeGreaterThan(0);
    unmount();
    useJobStore.setState({
      job: paused({
        locations: [{ id: 'loc-main', label: 'Macintosh HD', state: 'paused' }],
        paused: { phase: 'apply', kind: 'rate-limit', detail: '' },
      }),
    });
    panel(twoLocationView());
    expect(screen.queryByText(/ubicaciones$/)).toBeNull();
    expect(screen.queryByText('Hecho')).toBeNull();
    // An ordinary pause keeps «Reanudar» and has no skip.
    expect(screen.getByRole('button', { name: 'Reanudar' })).toBeEnabled();
    expect(screen.queryByRole('button', { name: /^Continuar sin/ })).toBeNull();
  });

  it('history_folds_a_group_into_one_row', () => {
    useJobStore.setState({
      history: [
        hist({
          job: 'a',
          group: 'g1',
          entries: 3,
          location: { id: 'loc-main', label: 'Macintosh HD' },
        }),
        hist({
          job: 'b',
          group: 'g1',
          entries: 4,
          location: { id: 'loc-tiny', label: 'TinyExt' },
        }),
      ],
    });
    panel(twoLocationView());
    const list = screen.getByRole('list', { name: 'Historial' });
    const rows = within(list).getAllByRole('listitem');
    expect(rows).toHaveLength(1);
    expect(rows[0]).toHaveTextContent('2 ubicaciones');
    expect(rows[0]).toHaveTextContent('7 archivos');
  });

  it('structure_row_offers_its_undo_not_resume', async () => {
    useJobStore.setState({
      history: [
        hist({ job: 's1', kind: 'structure', entries: 3, complete: true }),
      ],
    });
    panel(twoLocationView());
    const list = screen.getByRole('list', { name: 'Historial' });
    const row = within(list).getByRole('listitem');
    expect(row).toHaveTextContent('Estructura de la biblioteca');
    expect(within(row).queryByRole('button', { name: 'Reanudar' })).toBeNull();
    expect(
      within(row).queryByRole('button', { name: /Deshacer la organización/ }),
    ).toBeNull();
    expect(
      within(row).getByRole('button', {
        name: 'Deshacer las carpetas creadas',
      }),
    ).toBeInTheDocument();
  });

  it('a move of pictures has its name and its undo, not a resume', () => {
    useJobStore.setState({
      history: [hist({ job: 'c1', kind: 'covers', complete: false })],
    });
    panel(twoLocationView());
    const row = within(
      screen.getByRole('list', { name: 'Historial' }),
    ).getByRole('listitem');
    expect(row).toHaveTextContent('Imágenes movidas de carpeta');
    expect(within(row).queryByRole('button', { name: 'Reanudar' })).toBeNull();
    expect(
      within(row).getByRole('button', {
        name: /^Deshacer las imágenes movidas/,
      }),
    ).toBeEnabled();
  });
});
