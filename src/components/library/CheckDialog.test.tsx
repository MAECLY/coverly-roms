import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { toast, Toaster } from '@/components/ui/toaster';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { BackendError } from '@/ipc/errors';
import type { CheckSummary } from '@/ipc/libraryDTypes';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, type MockBackend } from '@/ipc/mock/mockBackend';
import type { LibraryView } from '@/ipc/types';
import { resetCheckStore, useCheckStore } from '@/stores/checkStore';
import { useFilterStore } from '@/stores/filterStore';
import { useLibraryStore } from '@/stores/libraryStore';
import { useNavStore } from '@/stores/navStore';

import { CheckDialog } from './CheckDialog';
import { CheckStatus } from './CheckStatus';
import { LibraryCheckEvents } from './LibraryCheckEvents';

let b: MockBackend;
let view: LibraryView;

const SUMMARY: CheckSummary = {
  checked: 1214,
  good: 1102,
  bad: 3,
  unknown: 109,
  offline_skipped: 38,
  ra_hashed: 0,
  cancelled: false,
};

beforeEach(async () => {
  resetCheckStore();
  useFilterStore.getState().reset();
  b = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    storage: null,
    library: 'two-roots',
  });
  setBackend(b);
  const full = await b.openMyLibrary();
  // The second location is away.
  view = {
    ...full,
    locations: full.locations.map((l, i) => ({
      ...l,
      state: i === 0 ? 'online' : 'offline',
    })),
  };
  act(() => useLibraryStore.setState({ status: 'ready', view }));
});
afterEach(() => {
  act(() => {
    toast.dismiss();
    useLibraryStore.setState({ status: 'idle', view: null });
  });
  vi.restoreAllMocks();
  setBackend(null);
});

const inEs = (el: React.ReactNode) =>
  render(<I18nProvider locale="es">{el}</I18nProvider>);

const at = (i: number) =>
  view.entries.filter((e) => e.game_id && (e.location ?? 0) === i).length;

describe('CheckDialog', () => {
  it('dialog_counts_offline_and_starts', async () => {
    const start = vi
      .spyOn(b, 'startLibraryCheck')
      .mockResolvedValue({ task: 3 });
    act(() => useCheckStore.getState().open());
    inEs(<CheckDialog view={view} />);
    const dialog = screen.getByRole('dialog', {
      name: 'Comprobar la biblioteca',
    });
    expect(at(0)).toBeGreaterThan(1);
    expect(at(1)).toBeGreaterThan(0);
    expect(dialog).toHaveTextContent(
      `${at(0)} juegos en 1 ubicación conectada`,
    );
    expect(dialog).toHaveTextContent(
      `en «${view.locations[1]!.label}» sin conectar`,
    );
    expect(dialog).toHaveTextContent(
      'Coverly solo lee los archivos; no cambia ninguno.',
    );
    // Without an account the achievements are off, with the way to it.
    const ra = screen.getByRole('checkbox', {
      name: /Logros de RetroAchievements/,
    });
    expect(ra).toBeDisabled();
    expect(
      screen.getByRole('button', { name: 'Configurar' }),
    ).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Comprobar' }));
    expect(start).toHaveBeenCalledWith({ kind: 'all' }, true, false, true);
    expect(useCheckStore.getState().dialog).toBeNull();
    expect(useCheckStore.getState().running?.task).toBe(3);
  });

  it('dialog_for_a_selection_checks_those_games', async () => {
    const start = vi
      .spyOn(b, 'startLibraryCheck')
      .mockResolvedValue({ task: 3 });
    const ids = view.entries
      .filter((e) => e.game_id && (e.location ?? 0) === 0)
      .slice(0, 2)
      .map((e) => e.game_id!);
    act(() => useCheckStore.getState().open(ids));
    inEs(<CheckDialog view={view} />);
    expect(screen.getByRole('dialog')).toHaveTextContent('2 juegos en');
    await userEvent.click(screen.getByRole('button', { name: 'Comprobar' }));
    expect(start).toHaveBeenCalledWith(
      { kind: 'games', ids },
      true,
      false,
      true,
    );
  });

  it('nothing_ticked_cannot_start_and_a_refusal_is_said', async () => {
    vi.spyOn(b, 'startLibraryCheck').mockRejectedValue(
      new BackendError('busy'),
    );
    act(() => useCheckStore.getState().open());
    inEs(<CheckDialog view={view} />);
    const go = screen.getByRole('button', { name: 'Comprobar' });
    const integrity = screen.getByRole('checkbox', {
      name: /Integridad frente a los catálogos/,
    });
    await userEvent.click(integrity);
    expect(go).toBeDisabled();
    await userEvent.click(integrity);
    await userEvent.click(go);
    expect(await screen.findByRole('alert')).toBeInTheDocument();
    expect(useCheckStore.getState().dialog).not.toBeNull();
  });

  it('progress_and_cancel', async () => {
    const cancel = vi
      .spyOn(b, 'cancelLibraryCheck')
      .mockResolvedValue(undefined);
    inEs(<CheckStatus />);
    act(() =>
      useCheckStore.getState().onProgress({
        task: 5,
        done: 312,
        total: 1214,
        phase: 'files',
      }),
    );
    expect(screen.getByText('Comprobando 312 de 1214')).toBeInTheDocument();
    expect(screen.getByRole('progressbar')).toHaveAttribute(
      'aria-valuenow',
      '26',
    );
    await userEvent.click(screen.getByRole('button', { name: 'Cancelar' }));
    expect(cancel).toHaveBeenCalledWith(5);
  });

  it('idle_status_opens_the_dialog', async () => {
    inEs(<CheckStatus />);
    await userEvent.click(
      screen.getByRole('button', { name: 'Comprobar la biblioteca…' }),
    );
    expect(useCheckStore.getState().dialog).toEqual({ ids: null });
  });

  it('toast_applies_bad_filter', async () => {
    let done: ((e: { task: number; summary: CheckSummary }) => void) | null =
      null;
    vi.spyOn(b, 'onLibraryCheck').mockImplementation(async (_p, d) => {
      done = d;
      return () => undefined;
    });
    useFilterStore.getState().setQuery('zelda');
    act(() => useNavStore.getState().openSettings());
    inEs(
      <>
        <LibraryCheckEvents />
        <Toaster />
      </>,
    );
    await waitFor(() => expect(done).not.toBeNull());
    act(() => done!({ task: 9, summary: SUMMARY }));
    expect(
      await screen.findByText(
        'Comprobados 1214: 1102 correctos, 3 defectuosos, 109 desconocidos',
      ),
    ).toBeInTheDocument();
    await userEvent.click(
      screen.getByRole('button', { name: 'Ver defectuosos' }),
    );
    const f = useFilterStore.getState().filters;
    expect(f.integrity).toEqual(['bad']);
    expect(f.query).toBe('');
    expect(useNavStore.getState().screen).toBe('main');
  });

  it('a_late_start_answer_does_not_revive_a_finished_check', async () => {
    vi.spyOn(b, 'startLibraryCheck').mockImplementation(async () => {
      useCheckStore.getState().onDone({ task: 4, summary: SUMMARY });
      return { task: 4 };
    });
    await useCheckStore.getState().start(
      { kind: 'all' },
      {
        integrity: true,
        ra: false,
        downloadDats: true,
      },
    );
    expect(useCheckStore.getState().running).toBeNull();
  });
});
