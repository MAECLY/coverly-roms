import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import App from '@/App';
import { JobsPanel } from '@/components/fill/JobsPanel';
import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import {
  createMockBackend,
  MOCK_LIBRARIES,
  type MockOptions,
} from '@/ipc/mock/mockBackend';
import { BackendError } from '@/ipc/errors';
import { mockClass, mockFailure } from '@/ipc/mock/mockJobs';
import { DEFAULT_REGION_ORDER } from '@/lib/fill';
import { useJobStore } from '@/stores/jobStore';
import { resetLibraryStore, useLibraryStore } from '@/stores/libraryStore';
import { resetStorageJobStore } from '@/stores/storageJobStore';
import { useNavStore } from '@/stores/navStore';
import { useDedupeStore } from '@/stores/dedupeStore';
import { useOrganizeStore } from '@/stores/organizeStore';
import type { ItemErrorKind, JobView } from '@/ipc/types';
import { stageAfter } from '@/components/progress/seatQueue';
import { NO_TALLY } from '@/test/fill';
import { stubLayout } from '@/test/layout';

import en from '../../../locales/en/ui.json';
import es from '../../../locales/es/ui.json';

async function running(opts: MockOptions = {}, locale: 'en' | 'es' = 'en') {
  const backend = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    pauseAfter: null,
    ...opts,
  });
  setBackend(backend);
  resetLibraryStore();
  useJobStore.getState().reset();
  await useLibraryStore.getState().open(MOCK_LIBRARIES[1].path);
  render(
    <I18nProvider locale={locale}>
      <App />
    </I18nProvider>,
  );
  const view = useLibraryStore.getState().view!;
  await useJobStore.getState().start(view.generation, {
    entry_ids: null,
    media: ['cover'],
    strategy: 'rom-region',
    regions: [...DEFAULT_REGION_ORDER],
    overwrite: 'never',
  });
  await waitFor(() =>
    expect(useJobStore.getState().job?.state).toBe('planned'),
  );
  await act(() => useJobStore.getState().run());
  return { backend, view };
}

async function openPanel(name = 'Jobs') {
  await userEvent.click(
    screen.getByRole('button', { name: new RegExp(`^${name}`) }),
  );
  return screen.findByRole('dialog', { name });
}

describe('Jobs panel', () => {
  let restore: () => void;
  beforeEach(() => {
    resetStorageJobStore();
    restore = stubLayout(1280, 800);
  });
  afterEach(() => {
    restore();
    setBackend(null);
  });

  it('shows_the_pause_reason_and_resumes', async () => {
    await running({ pauseAfter: 3 });
    await waitFor(() =>
      expect(useJobStore.getState().job?.state).toBe('paused'),
    );
    const dialog = await openPanel();
    // What the search met is said when it goes on: here it would read
    // against the pause.
    act(() =>
      useJobStore.setState(({ job }) => ({
        job: job && {
          ...job,
          plan: {
            ...job.plan!,
            troubles: [
              { source: 'libretro', kind: 'limited' },
              { source: 'libretro-database', kind: 'not-responding' },
            ],
          },
        },
      })),
    );
    expect(within(dialog).queryByText(/The search went on/)).toBeNull();
    expect(within(dialog).queryByText(/name catalogues/)).toBeNull();
    const banner = within(dialog).getByRole('alert');
    expect(banner).toHaveTextContent(
      'Paused: the art server is limiting requests.',
    );
    await userEvent.click(
      within(banner).getByRole('button', { name: 'Resume' }),
    );
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    expect(
      await within(dialog).findByText(/^Finished: \d+ images filled$/),
    ).toBeInTheDocument();
  });

  it('lists per-item errors with their reasons', async () => {
    const { view } = await running();
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    const dialog = await openPanel();
    const failing = view.entries.filter(
      (e) =>
        e.art.cover === 'missing' &&
        mockClass(e.id, 'cover') === 'auto' &&
        mockFailure(e.id) !== null,
    );
    expect(failing.length).toBeGreaterThan(0);
    const list = await within(dialog).findByRole('list', {
      name: `Problems (${failing.length})`,
    });
    expect(within(list).getAllByRole('listitem')).toHaveLength(failing.length);
    const first = failing[0]!;
    const reasons: Partial<Record<ItemErrorKind, string>> = {
      'no-art': 'No art found',
      network: 'Network error',
      decode: 'Not a usable image',
      'name-invalid': 'Name not valid on SD cards',
    };
    const reason = reasons[mockFailure(first.id)!]!;
    expect(
      within(list).getAllByText(new RegExp(reason)).length,
    ).toBeGreaterThan(0);
  });

  it('undo asks for confirmation and restores the library', async () => {
    const { view } = await running();
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    const missing = view.entries.filter(
      (e) => e.art.cover === 'missing',
    ).length;
    const dialog = await openPanel();
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Undo last job' }),
    );
    expect(within(dialog).getByText(/Undo the last job\?/)).toBeInTheDocument();
    await userEvent.click(within(dialog).getByRole('button', { name: 'Undo' }));
    expect(await within(dialog).findByText(/^Undone: /)).toBeInTheDocument();
    expect(
      await screen.findByText(`${missing} without cover`),
    ).toBeInTheDocument();
    expect(within(dialog).getByText('Undone')).toBeInTheDocument();
  });

  it('undo_reports_kept_files', async () => {
    const { backend } = await running();
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    vi.spyOn(backend, 'undoLastJob').mockResolvedValue({
      job: 'mock-0001',
      removed: 2,
      restored: 1,
      kept: 1,
      entries: [],
    });
    const dialog = await openPanel();
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Undo last job' }),
    );
    await userEvent.click(within(dialog).getByRole('button', { name: 'Undo' }));
    expect(
      await within(dialog).findByText(
        'Undone: 2 removed, 1 restored, 1 kept because you changed them.',
      ),
    ).toBeInTheDocument();
  });

  it('cancels a running job', async () => {
    await running({ delayMs: 40 });
    const dialog = await openPanel();
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Cancel' }),
    );
    await waitFor(() =>
      expect(useJobStore.getState().job?.state).toBe('cancelled'),
    );
    expect(await within(dialog).findByText('Cancelled')).toBeInTheDocument();
  });

  it('keeps a history of jobs', async () => {
    await running();
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    const dialog = await openPanel();
    const history = await within(dialog).findByRole('list', {
      name: 'History',
    });
    expect(within(history).getAllByRole('listitem')).toHaveLength(1);
    expect(within(history).getByText('Complete')).toBeInTheDocument();
  });

  it('does not list what is being written now as a job that stopped', async () => {
    const { backend } = await running();
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    const [real] = await backend.jobHistory();
    vi.spyOn(backend, 'jobHistory').mockResolvedValue([
      { ...real!, job: 'now', entries: 0, complete: false },
      { ...real!, job: 'before', entries: 2, complete: false },
    ]);
    const dialog = await openPanel();
    const history = await within(dialog).findByRole('list', {
      name: 'History',
    });
    const rows = () => within(history).getAllByRole('listitem').length;
    await waitFor(() => expect(rows()).toBe(2));
    const job = useJobStore.getState().job!;
    act(() =>
      useJobStore.setState({
        job: { ...job, state: 'applying', result: null },
      }),
    );
    expect(rows()).toBe(1);
    expect(within(history).getByText('2 files')).toBeInTheDocument();
    // Paused, it did stop.
    act(() =>
      useJobStore.setState({
        job: {
          ...job,
          state: 'paused',
          result: null,
          paused: { phase: 'apply', kind: 'rate-limit', detail: 'libretro' },
        },
      }),
    );
    expect(rows()).toBe(2);
  });

  it('says one file, not one files, in the history', async () => {
    const { backend } = await running();
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    const [real] = await backend.jobHistory();
    vi.spyOn(backend, 'jobHistory').mockResolvedValue([
      { ...real!, job: 'one', entries: 1 },
      { ...real!, job: 'two', entries: 2 },
    ]);
    const dialog = await openPanel();
    const history = await within(dialog).findByRole('list', {
      name: 'History',
    });
    await waitFor(() =>
      expect(within(history).getAllByRole('listitem')).toHaveLength(2),
    );
    expect(within(history).getByText('1 file')).toBeInTheDocument();
    expect(within(history).getByText('2 files')).toBeInTheDocument();
  });

  it('survives history entries with unreadable dates', async () => {
    const { backend } = await running();
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    const [real] = await backend.jobHistory();
    vi.spyOn(backend, 'jobHistory').mockResolvedValue([
      { ...real!, job: 'bad-1', created_at: '' },
      { ...real!, job: 'bad-2', created_at: 'not a date \u202e' },
      real!,
    ]);
    const dialog = await openPanel();
    const history = await within(dialog).findByRole('list', {
      name: 'History',
    });
    await waitFor(() =>
      expect(within(history).getAllByRole('listitem')).toHaveLength(3),
    );
    expect(within(history).getAllByText('Unknown date')).toHaveLength(2);
  });

  it('a_move_says_from_and_to_and_resumes_in_its_own_dialog', async () => {
    const { backend } = await running();
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    const [real] = await backend.jobHistory();
    vi.spyOn(backend, 'jobHistory').mockResolvedValue([
      {
        ...real!,
        job: 'storage-0001',
        kind: 'organize',
        complete: false,
        undone: false,
        moved: { from: 'Macintosh HD', to: 'TinyExt', games: 12 },
      },
    ]);
    const resume = vi
      .spyOn(backend, 'organizeResume')
      .mockRejectedValue(new BackendError('job-running'));
    const dialog = await openPanel();
    const row = (
      await within(dialog).findByText(
        '12 games moved from Macintosh HD to TinyExt',
      )
    ).closest('li')!;
    await userEvent.click(within(row).getByRole('button', { name: 'Resume' }));
    await waitFor(() => expect(resume).toHaveBeenCalledWith('storage-0001'));
    expect(useNavStore.getState().screen).toBe('main');
  });

  it('a_job_that_frees_space_says_so_and_resumes_in_its_own_dialog', async () => {
    const { backend } = await running();
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    const [real] = await backend.jobHistory();
    vi.spyOn(backend, 'jobHistory').mockResolvedValue([
      {
        ...real!,
        job: 'storage-0002',
        kind: 'organize',
        complete: false,
        undone: false,
        reclaimed: 2,
      },
    ]);
    const resume = vi
      .spyOn(backend, 'organizeResume')
      .mockRejectedValue(new BackendError('job-running'));
    const dialog = await openPanel();
    const row = (
      await within(dialog).findByText('Space: 2 items set aside')
    ).closest('li')!;
    await userEvent.click(within(row).getByRole('button', { name: 'Resume' }));
    await waitFor(() => expect(resume).toHaveBeenCalledWith('storage-0002'));
    expect(useNavStore.getState().screen).toBe('main');
  });

  it('labels organise jobs and resumes an interrupted one', async () => {
    const { backend } = await running();
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    const [real] = await backend.jobHistory();
    vi.spyOn(backend, 'jobHistory').mockResolvedValue([
      {
        ...real!,
        job: 'organize-0002',
        root: '/Users/demo/Downloads/roms',
        kind: 'organize',
        complete: false,
        undone: false,
      },
      { ...real!, job: 'organize-0001', kind: 'organize', complete: true },
      real!,
    ]);
    const resume = vi
      .spyOn(backend, 'organizeResume')
      .mockRejectedValue(new BackendError('no-plan', 'organize-0002'));
    const dialog = await openPanel();
    const history = await within(dialog).findByRole('list', {
      name: 'History',
    });
    await waitFor(() =>
      expect(within(history).getAllByRole('listitem')).toHaveLength(3),
    );
    const [interrupted, organised, fill] =
      within(history).getAllByRole('listitem');
    expect(within(organised!).getByText('Organisation')).toBeInTheDocument();
    expect(within(fill!).getByText('Covers')).toBeInTheDocument();
    expect(
      within(organised!).queryByRole('button', { name: 'Resume' }),
    ).not.toBeInTheDocument();
    expect(within(interrupted!).getByText('Interrupted')).toBeInTheDocument();
    await userEvent.click(
      within(interrupted!).getByRole('button', { name: 'Resume' }),
    );
    await waitFor(() => expect(resume).toHaveBeenCalledWith('organize-0002'));
    expect(useNavStore.getState()).toMatchObject({
      screen: 'organize',
      organizeSource: '/Users/demo/Downloads/roms',
    });
    expect(useOrganizeStore.getState().source).toBe(
      '/Users/demo/Downloads/roms',
    );
    act(() => {
      useOrganizeStore.getState().reset();
      useNavStore.getState().closeOrganize();
    });
  });

  it('jobs_panel_dedupe_undo_uses_organize_undo', async () => {
    const { backend, view } = await running();
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    const [real] = await backend.jobHistory();
    const dedupe = {
      ...real!,
      job: 'dedupe-0001',
      root: view.root,
      kind: 'dedupe' as const,
      entries: 3,
      complete: true,
      undone: false,
    };
    vi.spyOn(backend, 'jobHistory').mockResolvedValue([
      dedupe,
      { ...real!, undone: true },
    ]);
    // The toolbar's "Duplicates 3" from the plan this job applied.
    useDedupeStore.setState({ counts: { [view.root]: 3, '/other': 2 } });
    const undo = vi.spyOn(backend, 'organizeUndo').mockResolvedValue({
      report: [
        {
          job: 'dedupe-0001',
          removed: [],
          restored: ['/a.gba', '/b.gba', '/c.gba'],
          skipped_modified: [],
          skipped_occupied: [],
          dirs_removed: [],
          archive_lost: [],
        },
      ],
      later_jobs: [],
    });
    const dialog = await openPanel();
    const list = await within(dialog).findByRole('list', { name: 'History' });
    await waitFor(() =>
      expect(within(list).getAllByRole('listitem')).toHaveLength(2),
    );
    const [row] = within(list).getAllByRole('listitem');
    expect(within(row!).getByText('Duplicates')).toBeInTheDocument();
    // A dedupe job is not the fill job "Undo last job" undoes.
    expect(
      within(dialog).getByRole('button', { name: 'Undo last job' }),
    ).toBeDisabled();
    await userEvent.click(
      within(row!).getByRole('button', { name: /^Undo the duplicates of / }),
    );
    const confirm = screen.getByRole('alertdialog', {
      name: 'Put 3 files back?',
    });
    await userEvent.click(
      within(confirm).getByRole('button', { name: 'Put back 3 files' }),
    );
    await waitFor(() =>
      expect(undo).toHaveBeenCalledWith('dedupe-0001', false),
    );
    expect(
      await within(dialog).findByText(
        'Restored: 3 · Left alone because they changed: 0',
      ),
    ).toBeInTheDocument();
    // The copies are back: the toolbar asks to look again, for this
    // library only.
    expect(useDedupeStore.getState().counts).toEqual({ '/other': 2 });
  });

  it('jobs_panel_undoes_the_last_job_of_any_location', async () => {
    const { backend, view } = await running();
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    const [real] = await backend.jobHistory();
    useLibraryStore.setState({
      view: {
        ...view,
        locations: [
          view.locations[0]!,
          { ...view.locations[0]!, index: 1, id: 'second', path: '/second' },
        ],
      },
    });
    vi.spyOn(backend, 'jobHistory').mockResolvedValue([
      {
        ...real!,
        root: '/second',
        location: { id: 'second', label: 'Second' },
        undone: false,
      },
    ]);
    const dialog = await openPanel();
    await waitFor(() =>
      expect(
        within(dialog).getByRole('button', { name: 'Undo last job' }),
      ).toBeEnabled(),
    );
  });

  it('jobs_panel_lists_copies_the_trash_lost', async () => {
    const { backend, view } = await running();
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    const [real] = await backend.jobHistory();
    vi.spyOn(backend, 'jobHistory').mockResolvedValue([
      {
        ...real!,
        job: 'dedupe-0001',
        root: view.root,
        kind: 'dedupe',
        entries: 2,
        complete: true,
        undone: false,
      },
    ]);
    vi.spyOn(backend, 'organizeUndo').mockResolvedValue({
      report: [
        {
          job: 'dedupe-0001',
          removed: [],
          restored: ['/lib/GB/a.gb'],
          skipped_modified: [],
          skipped_occupied: [],
          dirs_removed: [],
          archive_lost: ['/lib/GB/Tetris (1).gb'],
        },
      ],
      later_jobs: [],
    });
    const dialog = await openPanel();
    const list = await within(dialog).findByRole('list', { name: 'History' });
    const row = await within(list).findByRole('listitem');
    await userEvent.click(
      within(row).getByRole('button', { name: /^Undo the duplicates of / }),
    );
    await userEvent.click(
      within(screen.getByRole('alertdialog')).getByRole('button', {
        name: 'Put back 2 files',
      }),
    );
    expect(
      await within(dialog).findByText(
        'Not in the Trash any more: /lib/GB/Tetris (1).gb',
      ),
    ).toBeInTheDocument();
  });

  it('resumes_an_interrupted_dedupe_job_on_the_duplicates_screen', async () => {
    const { backend, view } = await running();
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    const [real] = await backend.jobHistory();
    vi.spyOn(backend, 'jobHistory').mockResolvedValue([
      {
        ...real!,
        job: 'dedupe-0002',
        root: view.root,
        kind: 'dedupe',
        complete: false,
        undone: false,
      },
    ]);
    const resume = vi
      .spyOn(backend, 'dedupeResume')
      .mockRejectedValue(new BackendError('no-plan', 'dedupe-0002'));
    const dialog = await openPanel();
    const row = await within(
      await within(dialog).findByRole('list', { name: 'History' }),
    ).findByRole('listitem');
    expect(within(row).getByText('Interrupted')).toBeInTheDocument();
    await userEvent.click(within(row).getByRole('button', { name: 'Resume' }));
    await waitFor(() => expect(resume).toHaveBeenCalledWith('dedupe-0002'));
    expect(useNavStore.getState()).toMatchObject({
      screen: 'duplicates',
      duplicatesRoot: view.root,
    });
    expect(useDedupeStore.getState().root).toBe(view.root);
    act(() => {
      useDedupeStore.getState().reset();
      useNavStore.getState().closeDuplicates();
    });
  });

  it('does_not_offer_undo_last_job_for_an_organise_job', async () => {
    // Like Rust: the library's undo is for fill jobs; an organise job is
    // undone from the organise screen (it checks later jobs first).
    const { backend } = await running();
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    const [real] = await backend.jobHistory();
    vi.spyOn(backend, 'jobHistory').mockResolvedValue([
      { ...real!, job: 'organize-0001', kind: 'organize', complete: true },
      { ...real!, undone: true },
    ]);
    const dialog = await openPanel();
    const history = await within(dialog).findByRole('list', {
      name: 'History',
    });
    await waitFor(() =>
      expect(within(history).getAllByRole('listitem')).toHaveLength(2),
    );
    expect(
      within(dialog).getByRole('button', { name: 'Undo last job' }),
    ).toBeDisabled();
  });

  it('names_extras_jobs_by_game_and_undoes_them_without_a_resume', async () => {
    // Extras spec D10: an Extras job is listed with its kind and game, never
    // as an organise job, and undone from the history like one.
    const { backend } = await running();
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    const [real] = await backend.jobHistory();
    const plain = {
      ...real!,
      job: 'extras-0001',
      kind: 'extras' as const,
      entries: 2,
      complete: true,
      undone: false,
    };
    const extras = {
      ...plain,
      job: 'extras-0002',
      game: 'Tidewalker (USA)',
      complete: false,
    };
    vi.spyOn(backend, 'jobHistory').mockResolvedValue([extras, plain]);
    const undo = vi.spyOn(backend, 'organizeUndo').mockResolvedValue({
      report: [
        {
          job: 'extras-0002',
          removed: ['/t.flac'],
          restored: ['/u.flac'],
          skipped_modified: [],
          skipped_occupied: [],
          dirs_removed: [],
          archive_lost: [],
        },
      ],
      later_jobs: [],
    });
    const dialog = await openPanel();
    const list = await within(dialog).findByRole('list', { name: 'History' });
    await waitFor(() =>
      expect(within(list).getAllByRole('listitem')).toHaveLength(2),
    );
    const [interrupted, unnamed] = within(list).getAllByRole('listitem');
    expect(
      within(interrupted!).getByText('Extras of Tidewalker (USA)'),
    ).toBeInTheDocument();
    expect(within(unnamed!).getByText('Extras')).toBeInTheDocument();
    expect(
      within(unnamed!).getByRole('button', { name: /^Undo the extras of \S/ }),
    ).toBeInTheDocument();
    // Nothing to resume an Extras change on: it is undone or kept.
    expect(
      within(interrupted!).queryByRole('button', { name: 'Resume' }),
    ).not.toBeInTheDocument();
    await userEvent.click(
      within(interrupted!).getByRole('button', {
        name: /^Undo the extras of Tidewalker \(USA\) from /,
      }),
    );
    const confirm = screen.getByRole('alertdialog', {
      name: /^Undo the extras of Tidewalker \(USA\) from .+\?$/,
    });
    await userEvent.click(
      within(confirm).getByRole('button', { name: 'Undo 2 files' }),
    );
    await waitFor(() =>
      expect(undo).toHaveBeenCalledWith('extras-0002', false),
    );
  });

  it('undoes_an_organise_job_from_its_history_row_after_confirming', async () => {
    // Organise spec §4.3: undo is also available later from the job history.
    const { backend, view } = await running();
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    const [real] = await backend.jobHistory();
    const organised = {
      ...real!,
      job: 'organize-0001',
      kind: 'organize' as const,
      complete: true,
      undone: false,
    };
    const history = vi
      .spyOn(backend, 'jobHistory')
      .mockResolvedValue([organised, { ...real!, undone: true }]);
    const undo = vi.spyOn(backend, 'organizeUndo').mockResolvedValue({
      report: [
        {
          job: 'organize-0001',
          removed: [],
          restored: ['/a.gba', '/b.gba'],
          skipped_modified: ['/c.gba'],
          skipped_occupied: [],
          dirs_removed: [],
          archive_lost: [],
        },
      ],
      later_jobs: [],
    });
    const dialog = await openPanel();
    const list = await within(dialog).findByRole('list', { name: 'History' });
    await waitFor(() =>
      expect(within(list).getAllByRole('listitem')).toHaveLength(2),
    );
    const [row, fill] = within(list).getAllByRole('listitem');
    expect(
      within(fill!).queryByRole('button', { name: /^Undo/ }),
    ).not.toBeInTheDocument();
    const opener = within(row!).getByRole('button', {
      name: /^Undo the organisation of /,
    });
    await userEvent.click(opener);
    expect(undo).not.toHaveBeenCalled();
    // The confirmation interrupts, and focus starts on the safe action.
    let confirm = screen.getByRole('alertdialog', {
      name: /^Undo the organisation of .+\?$/,
    });
    expect(within(confirm).getByRole('button', { name: 'Keep' })).toHaveFocus();
    // Keeping it changes nothing and gives focus back to the row.
    await userEvent.click(
      within(confirm).getByRole('button', { name: 'Keep' }),
    );
    expect(undo).not.toHaveBeenCalled();
    expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument();
    expect(opener).toHaveFocus();
    await userEvent.click(opener);
    confirm = screen.getByRole('alertdialog', {
      name: /^Undo the organisation of .+\?$/,
    });
    expect(confirm).toHaveAccessibleDescription(
      /files go back where they were/,
    );
    history.mockResolvedValue([
      { ...organised, undone: true },
      { ...real!, undone: true },
    ]);
    await userEvent.click(
      within(confirm).getByRole('button', { name: /^Undo \d+ files$/ }),
    );
    await waitFor(() =>
      expect(undo).toHaveBeenCalledWith('organize-0001', false),
    );
    expect(
      await within(dialog).findByText(
        'Restored: 2 · Left alone because they changed: 1',
      ),
    ).toBeInTheDocument();
    await waitFor(() =>
      expect(within(list).getAllByText('Undone')).toHaveLength(2),
    );
    // The open library is rescanned on close: its ROMs moved.
    const open = vi.spyOn(useLibraryStore.getState(), 'open');
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Close' }),
    );
    expect(open).toHaveBeenCalledWith(view.root, view.profile.id);
  });

  it('reads the folder again when more than pictures went back', async () => {
    const { backend, view } = await running();
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    const [real] = await backend.jobHistory();
    const covers = {
      ...real!,
      job: 'covers-0001',
      kind: 'covers' as const,
      complete: true,
      undone: false,
    };
    const later = { ...covers, job: 'dedupe-0002', kind: 'dedupe' as const };
    vi.spyOn(backend, 'jobHistory').mockResolvedValue([later, covers]);
    vi.spyOn(backend, 'organizeUndo')
      .mockRejectedValueOnce(new BackendError('later-jobs', 'dedupe-0002'))
      .mockResolvedValueOnce({ report: [], later_jobs: [later] });
    useDedupeStore.setState({ counts: { [view.root]: 3 } });
    const dialog = await openPanel();
    // What «Undo last job» takes back is a move, and it says so.
    await userEvent.click(
      await within(dialog).findByRole('button', { name: 'Undo last job' }),
    );
    expect(
      within(dialog).getByText(/go back to the folder they were in/),
    ).toBeInTheDocument();
    await userEvent.click(within(dialog).getByRole('button', { name: 'Keep' }));
    const list = within(dialog).getByRole('list', { name: 'History' });
    const row = within(list).getAllByRole('listitem')[1]!;
    await userEvent.click(within(row).getByRole('button', { name: /^Undo/ }));
    await userEvent.click(
      within(screen.getByRole('alertdialog')).getByRole('button', {
        name: /^(Undo|Put back|Move)/,
      }),
    );
    await userEvent.click(
      await within(dialog).findByRole('button', { name: /^Undo (them|all)/ }),
    );
    await waitFor(() => expect(useDedupeStore.getState().counts).toEqual({}));
    const open = vi.spyOn(useLibraryStore.getState(), 'open');
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Close' }),
    );
    expect(open).toHaveBeenCalledWith(view.root, view.profile.id);
  });

  it('lists_the_later_jobs_and_undoes_all_in_order_from_the_history', async () => {
    const { backend } = await running();
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    const [real] = await backend.jobHistory();
    vi.spyOn(backend, 'jobHistory').mockResolvedValue([
      { ...real!, job: 'fill-0009', undone: false },
      {
        ...real!,
        job: 'organize-0001',
        kind: 'organize',
        complete: true,
        undone: false,
      },
    ]);
    const undo = vi
      .spyOn(backend, 'organizeUndo')
      .mockRejectedValueOnce(new BackendError('later-jobs', 'fill-0009'))
      .mockResolvedValueOnce({ report: [], later_jobs: [] });
    const dialog = await openPanel();
    const list = await within(dialog).findByRole('list', { name: 'History' });
    await waitFor(() =>
      expect(within(list).getAllByRole('listitem')).toHaveLength(2),
    );
    const row = within(list).getAllByRole('listitem')[1]!;
    await userEvent.click(
      within(row).getByRole('button', { name: /^Undo the organisation of / }),
    );
    await userEvent.click(
      within(screen.getByRole('alertdialog')).getByRole('button', {
        name: /^Undo \d+ files$/,
      }),
    );
    expect(
      await within(dialog).findByText(/^These must be undone first: Covers /),
    ).toBeInTheDocument();
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Undo all in order' }),
    );
    await waitFor(() =>
      expect(undo).toHaveBeenLastCalledWith('organize-0001', true),
    );
  });

  it('moves focus into the undo confirmation and back', async () => {
    await running();
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    const dialog = await openPanel();
    const undo = within(dialog).getByRole('button', { name: 'Undo last job' });
    await userEvent.click(undo);
    expect(within(dialog).getByRole('button', { name: 'Keep' })).toHaveFocus();
    await userEvent.click(within(dialog).getByRole('button', { name: 'Keep' }));
    expect(
      within(dialog).getByRole('button', { name: 'Undo last job' }),
    ).toHaveFocus();
  });

  it('keeps focus inside the dialog after undoing', async () => {
    await running();
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    const dialog = await openPanel();
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Undo last job' }),
    );
    await userEvent.click(within(dialog).getByRole('button', { name: 'Undo' }));
    await within(dialog).findByText(/^Undone: /);
    await waitFor(() =>
      expect(dialog.contains(document.activeElement)).toBe(true),
    );
  });

  it('lists recorded item errors of a failed job', async () => {
    const { backend } = await running();
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    const job = useJobStore.getState().job!;
    const [item] = await backend.fillJobItems(job.id, 'failed');
    vi.spyOn(backend, 'fillJobItems').mockResolvedValue([
      { ...item!, index: 9001, name: 'Known.zip' },
      {
        ...item!,
        index: 9002,
        name: 'Unknown.zip',
        outcome: { status: 'failed', error: null, message: null },
      },
    ]);
    act(() =>
      useJobStore.setState({
        job: { ...job, state: 'failed', error: 'boom', result: null },
      }),
    );
    const dialog = await openPanel();
    const list = await within(dialog).findByRole('list', {
      name: 'Problems (2)',
    });
    const rows = within(list).getAllByRole('listitem');
    expect(rows[1]).toHaveTextContent('Unknown problem');
    expect(rows[1]).not.toHaveTextContent('Disk error');
  });

  it('speaks Spanish', async () => {
    await running({}, 'es');
    await waitFor(() => expect(useJobStore.getState().job?.state).toBe('done'));
    const dialog = await openPanel('Trabajos');
    expect(
      within(dialog).getByRole('button', {
        name: 'Deshacer el último trabajo',
      }),
    ).toBeInTheDocument();
  });
});

describe('Jobs panel readout', () => {
  let now = 0;
  beforeEach(() => {
    now = 0;
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] });
    vi.spyOn(performance, 'now').mockImplementation(() => now);
  });
  afterEach(() => {
    vi.restoreAllMocks();
    vi.useRealTimers();
    setBackend(null);
  });

  const JOB: JobView = {
    id: 7,
    generation: 1,
    state: 'applying',
    progress: null,
    paused: null,
    plan: null,
    decided: 0,
    skipped: 0,
    ready: 0,
    journals: [],
    locations: [],
    locations_written: [],
    result: null,
    error: null,
  };

  async function panel(locale: 'en' | 'es' = 'en') {
    setBackend(
      createMockBackend({ delayMs: 0, now: FIXTURE_NOW, pauseAfter: null }),
    );
    resetLibraryStore();
    useJobStore.getState().reset();
    await useLibraryStore.getState().open(MOCK_LIBRARIES[1].path);
    const view = useLibraryStore.getState().view!;
    act(() => useJobStore.setState({ job: JOB, ...heard(0) }));
    render(
      <I18nProvider locale={locale}>
        <JobsPanel view={view} onClose={() => {}} />
      </I18nProvider>,
    );
    return screen.findByRole('dialog');
  }

  const progressAt = (done: number) => ({
    job: JOB.id,
    phase: 'apply' as const,
    done,
    total: 120,
    label: 'Snes/Chrono Trigger (USA).sfc',
    tally: { ...NO_TALLY, filled: done },
  });

  /** What the store holds once that event is heard. */
  const heard = (done: number) => {
    const progress = progressAt(done);
    return { progress, stage: stageAfter(null, progress) };
  };

  /** Elements whose whole text is `text` (numbers sit in their own span). */
  const textIs = (text: string) => (_: string, el: Element | null) =>
    el?.textContent === text;

  /** One cover every 2 s for `seconds`, the clock and the timers together. */
  function cover(from: number, seconds: number) {
    for (let s = 1; s <= seconds; s++) {
      act(() => {
        now += 1000;
        vi.advanceTimersByTime(1000);
        useJobStore.setState(heard(from + Math.floor(s / 2)));
      });
    }
  }

  it('shows no rate or time left before 5 covers', async () => {
    const dialog = await panel();
    cover(0, 4);
    expect(useJobStore.getState().progress?.done).toBe(2);
    expect(within(dialog).queryAllByText(/per minute/)).toHaveLength(0);
    expect(within(dialog).queryByText(/left|Working out/)).toBeNull();
  });

  it('waits for 5 covers even after a long, slow run', async () => {
    const dialog = await panel();
    // One cover every 8 s: 4 covers in 32 s, a rate the hook can measure.
    for (let s = 1; s <= 32; s++) {
      act(() => {
        now += 1000;
        vi.advanceTimersByTime(1000);
        useJobStore.setState(heard(Math.floor(s / 8)));
      });
    }
    expect(useJobStore.getState().progress?.done).toBe(4);
    expect(within(dialog).queryAllByText(/per minute/)).toHaveLength(0);
    expect(within(dialog).queryByText(/left|Working out/)).toBeNull();
  });

  it('shows covers per minute and time left after 20 s', async () => {
    const dialog = await panel();
    cover(0, 18);
    // 9 covers, but under 20 s of run: still nothing.
    expect(within(dialog).queryAllByText(/per minute/)).toHaveLength(0);
    cover(9, 42);
    expect(useJobStore.getState().progress?.done).toBe(30);
    expect(
      within(dialog).getAllByText(textIs('30 per minute'))[0],
    ).toBeInTheDocument();
    // 90 covers left at 30 a minute.
    expect(
      within(dialog).getByText('About 3 minutes left'),
    ).toBeInTheDocument();
    const label = within(dialog).getByText('Snes/Chrono Trigger (USA).sfc');
    expect(label).toHaveClass('mono');
    expect(within(dialog).getByRole('progressbar')).toHaveAttribute(
      'aria-valuetext',
      'Writing art: 31 of 120',
    );
  });

  it('keeps a still picture of what it wrote, and drops that of a search', async () => {
    const dialog = await panel();
    const done = { ...JOB, state: 'done' as const };
    const apply = stageAfter(null, {
      ...progressAt(120),
      landed: ['filled', 'filled', 'failed'],
    })!;
    act(() =>
      useJobStore.setState({ job: done, progress: null, stage: apply }),
    );
    const picture = within(dialog).getByRole('img', {
      name: 'The images drop into their slots',
    });
    expect(picture).toHaveAttribute('data-still');
    expect(within(dialog).queryByRole('progressbar')).toBeNull();
    act(() =>
      useJobStore.setState({ stage: { ...apply, phase: 'gather' as const } }),
    );
    expect(within(dialog).queryByRole('img')).toBeNull();
  });

  // jsdom has no layout: that it does not move is that nothing that comes and
  // goes is above it, in a dialog whose height is not that of its content.
  it('keeps Cancel in its place from the start of a write to its pause', async () => {
    const dialog = await panel();
    act(() => useJobStore.setState({ progress: null, stage: null }));
    const cancel = within(dialog).getByRole('button', { name: 'Cancel' });
    const above = () => {
      const all = [...dialog.querySelectorAll('*')];
      return all
        .slice(0, all.indexOf(cancel))
        .map((el) => `${el.tagName} ${el.className.toString()}`);
    };
    const [before, size] = [above(), dialog.className];
    expect(size).toMatch(/(^| )h-\[/);
    const same = () => {
      expect(within(dialog).getAllByRole('button', { name: 'Cancel' })).toEqual(
        [cancel],
      );
      expect(above()).toEqual(before);
      expect(dialog.className).toBe(size);
    };
    act(() => useJobStore.setState(heard(3)));
    same();
    const troubles = (['libretro', 'steamgriddb'] as const).map((source) => ({
      source,
      kind: 'not-responding' as const,
    }));
    const progress = { ...progressAt(4), troubles };
    act(() =>
      useJobStore.setState({ progress, stage: stageAfter(null, progress) }),
    );
    expect(within(dialog).getAllByText(/not responding/)).toHaveLength(2);
    same();
    act(() =>
      useJobStore.setState({
        progress: null,
        job: {
          ...JOB,
          state: 'paused',
          paused: { phase: 'apply', kind: 'rate-limit', detail: 'libretro' },
        },
      }),
    );
    same();
  });

  it('hides the rate and the time left while paused', async () => {
    const dialog = await panel();
    cover(0, 60);
    expect(
      within(dialog).getAllByText(textIs('30 per minute'))[0],
    ).toBeInTheDocument();
    act(() =>
      useJobStore.setState({
        job: {
          ...JOB,
          state: 'paused',
          paused: { phase: 'apply', kind: 'rate-limit', detail: 'thegamesdb' },
        },
      }),
    );
    expect(within(dialog).queryAllByText(/per minute/)).toHaveLength(0);
    expect(within(dialog).queryByText(/left$/)).toBeNull();
  });

  it('speaks Spanish with the numbers in mono', async () => {
    const dialog = await panel('es');
    cover(0, 60);
    const rate = within(dialog).getAllByText(textIs('30 por minuto'))[0]!;
    expect(within(rate).getByText('30').closest('.mono')).not.toBeNull();
    expect(
      within(dialog).getByText('Quedan unos 3 minutos'),
    ).toBeInTheDocument();
  });
});

// Typecheck fails here when an ItemErrorKind is added without a label.
const KINDS: Record<ItemErrorKind, true> = {
  'no-art': true,
  network: true,
  decode: true,
  'write-denied': true,
  'disk-full': true,
  'name-invalid': true,
  'outside-root': true,
  'volume-gone': true,
  io: true,
};

describe('Item error labels', () => {
  it('both locales name every item error kind', () => {
    const kinds = Object.keys(KINDS).sort();
    expect(Object.keys(en.jobs.error).sort()).toEqual(kinds);
    expect(Object.keys(es.jobs.error).sort()).toEqual(kinds);
  });
});
