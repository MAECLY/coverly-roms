import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { I18nProvider } from '@/i18n/I18nProvider';
import { setBackend } from '@/ipc/backend';
import { BackendError } from '@/ipc/errors';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import { createMockBackend, type MockBackend } from '@/ipc/mock/mockBackend';
import type {
  JobHistoryItem,
  OrganizeItem,
  OrganizeJobView,
  OrganizeUndoReport,
} from '@/ipc/types';
import { autoItem, discItem, planOf } from '@/test/organizeFixtures';

import { OrganizeResult } from './OrganizeResult';

function view(patch: Partial<OrganizeJobView> = {}): OrganizeJobView {
  return {
    job: 'organize-0001',
    plan_id: 1,
    state: 'done',
    progress: null,
    target_root: '/Volumes/SD',
    layout: 'anbernic-stock',
    error: null,
    report: {
      job: 'organize-0001',
      moved: 1,
      copied: 1,
      extracted: 0,
      skipped: 1,
      failed: 1,
      set_aside: 0,
      paused: null,
      pause_reason: null,
      resumable_items: [],
      items: [
        { item: 0, status: 'moved', targets: ['/Volumes/SD/ROMS/GBA/a.gba'] },
        {
          item: 1,
          status: 'copied-not-removed',
          targets: ['/Volumes/SD/ROMS/GB/b.gb'],
        },
        {
          item: 2,
          status: 'skipped',
          reason: 'changed-since-plan',
          targets: [],
        },
        {
          item: 3,
          status: 'failed',
          kind: 'write-denied',
          detail: 'denied',
          targets: [],
        },
      ],
    },
    ...patch,
  };
}

function show(
  job: OrganizeJobView,
  error: BackendError | null = null,
  handlers = { onOpen: vi.fn(), onUndo: vi.fn(), onResume: vi.fn() },
) {
  render(
    <I18nProvider locale="en">
      <OrganizeResult
        job={job}
        plan={null}
        undo={null}
        error={error}
        {...handlers}
      />
    </I18nProvider>,
  );
  return handlers;
}

describe('OrganizeResult', () => {
  let b: MockBackend;
  beforeEach(() => {
    b = createMockBackend({ delayMs: 0, now: FIXTURE_NOW, storage: null });
    setBackend(b);
  });
  afterEach(() => {
    vi.restoreAllMocks();
    setBackend(null);
  });

  it('labels every outcome and counts copies that kept their original', async () => {
    show(view());
    expect(
      screen.getByText('Moved: 1 · Copied: 1 · Skipped: 1 · Errors: 1'),
    ).toBeInTheDocument();
    expect(
      screen.getByText('Copied without removing the original: 1'),
    ).toBeInTheDocument();
    // The per-file outcomes wait behind a closed disclosure.
    const details = screen.getByRole('button', {
      name: 'What happened to each file',
    });
    expect(details).toHaveAttribute('aria-expanded', 'false');
    expect(screen.queryByText('a.gba · Moved')).not.toBeInTheDocument();
    await userEvent.click(details);
    expect(details).toHaveAttribute('aria-expanded', 'true');
    expect(screen.getByText('a.gba · Moved')).toBeInTheDocument();
    expect(
      screen.getByText("b.gb · Copied; the original couldn't be removed"),
    ).toBeInTheDocument();
    expect(
      screen.getByText('#2 · Skipped: changed since the proposal'),
    ).toBeInTheDocument();
    expect(screen.getByText('#3 · Error: Write denied')).toBeInTheDocument();
  });

  it('names a licence that stayed behind its moved game, in sight', () => {
    const base = view();
    show(
      view({
        report: {
          ...base.report!,
          items: [
            {
              item: 0,
              status: 'moved',
              targets: ['/Volumes/SD/PS3/Resistance/Resistance.pkg'],
              licences_left: ['/Users/me/pile/BLUS30001.rap'],
            },
          ],
        },
      }),
    );
    const line = screen.getByText(
      (_, el) =>
        el?.tagName === 'LI' &&
        el.textContent ===
          'BLUS30001.rap · The licence stayed where it was: it could not be moved with its game',
    );
    // A file name is a path: in mono, the sentence in the body face.
    expect(within(line).getByText('BLUS30001.rap')).toHaveClass('font-mono');
    expect(line).not.toHaveClass('font-mono');
  });

  it('names a save that could not go with its game, in sight', () => {
    const base = view();
    show(
      view({
        report: {
          ...base.report!,
          items: [
            {
              item: 0,
              status: 'moved',
              targets: ['/Volumes/SD/GBA/Alpha/Alpha.gba'],
              companions_left: ['/Users/me/pile/Alpha.sav'],
            },
          ],
        },
      }),
    );
    expect(
      screen.getByText(
        (_, el) =>
          el?.tagName === 'LI' &&
          el.textContent ===
            'Alpha.sav · It stayed where it was: it could not go with its game',
      ),
    ).toBeVisible();
  });

  it('names the file a program had open, in sight', () => {
    const base = view();
    show(
      view({
        report: {
          ...base.report!,
          items: [
            {
              item: 0,
              status: 'copied-not-removed',
              targets: [
                '/Volumes/SD/GBA/Alpha.gba',
                '/Volumes/SD/GBA/Alpha.sav',
              ],
              in_use: ['/Users/me/pile/Alpha.sav'],
            },
          ],
        },
      }),
    );
    expect(
      screen.getByText(
        (_, el) =>
          el?.tagName === 'LI' &&
          el.textContent ===
            'Alpha.sav · A program had it open, so the original stays. What it saves from now on is only in the original: close it and move the game again',
      ),
    ).toBeVisible();
  });

  it('a stopped job says what stays and still offers open and undo', async () => {
    const h = show(view({ state: 'cancelled' }));
    expect(
      screen.getByText(
        'Stopped. What was already organised stays; Undo puts it back.',
      ),
    ).toBeInTheDocument();
    const opener = screen.getByRole('button', { name: 'Undo 2 files' });
    await userEvent.click(opener);
    // Undo asks first, as it does from the history; focus starts on Keep.
    expect(h.onUndo).not.toHaveBeenCalled();
    let confirm = screen.getByRole('alertdialog', {
      name: 'Undo this organisation?',
    });
    expect(confirm).toHaveAccessibleDescription(
      /files go back where they were/,
    );
    expect(within(confirm).getByRole('button', { name: 'Keep' })).toHaveFocus();
    await userEvent.click(
      within(confirm).getByRole('button', { name: 'Keep' }),
    );
    expect(h.onUndo).not.toHaveBeenCalled();
    expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument();
    expect(opener).toHaveFocus();
    await userEvent.click(opener);
    confirm = screen.getByRole('alertdialog', {
      name: 'Undo this organisation?',
    });
    await userEvent.click(
      within(confirm).getByRole('button', { name: 'Undo 2 files' }),
    );
    expect(h.onUndo).toHaveBeenCalledWith(false);
    await userEvent.click(screen.getByRole('button', { name: 'Open library' }));
    expect(h.onOpen).toHaveBeenCalled();
  });

  it('a failed job without a journal offers neither open nor undo', () => {
    show(view({ state: 'failed', job: null, report: null }));
    expect(
      screen.queryByRole('button', { name: 'Open library' }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole('button', { name: /^Undo( \d+ files)?$/ }),
    ).not.toBeInTheDocument();
  });

  it('an undo of several jobs counts the files of every organise job', () => {
    const job = (id: string, restored: number, modified: number) => ({
      job: id,
      removed: [],
      restored: Array.from({ length: restored }, (_, i) => `/r/${id}/${i}`),
      skipped_modified: Array.from({ length: modified }, (_, i) => `/m/${i}`),
      skipped_occupied: [],
      dirs_removed: [],
      archive_lost: [],
    });
    render(
      <I18nProvider locale="en">
        <OrganizeResult
          job={view()}
          plan={null}
          undo={{
            report: [
              job('fill-0004', 9, 9),
              job('organize-0002', 2, 1),
              job('organize-0001', 3, 0),
            ],
            later_jobs: [
              {
                job: 'fill-0004',
                root: '/Volumes/SD',
                created_at: '2026-10-17T10:40:00Z',
                entries: 18,
                complete: true,
                undone: true,
                kind: 'fill',
                undoable: true,
              },
              {
                job: 'organize-0002',
                root: '/Volumes/SD',
                created_at: '2026-10-17T10:32:00Z',
                entries: 3,
                complete: true,
                undone: true,
                kind: 'organize',
                undoable: true,
              },
            ],
          }}
          error={null}
          onOpen={vi.fn()}
          onUndo={vi.fn()}
          onResume={vi.fn()}
        />
      </I18nProvider>,
    );
    expect(screen.getByRole('status')).toHaveTextContent(
      'Restored: 5 · Left alone because they changed: 1',
    );
  });

  it('names the later jobs by kind and date, and undoes them all on request', async () => {
    const later: JobHistoryItem = {
      job: 'fill-0003',
      root: '/Volumes/SD',
      created_at: '2026-10-17T10:32:00Z',
      entries: 4,
      complete: true,
      undone: false,
      kind: 'fill',
      undoable: true,
    };
    vi.spyOn(b, 'jobHistory').mockResolvedValue([later]);
    const h = show(view(), new BackendError('later-jobs', 'fill-0003, gone'));
    expect(
      await screen.findByText(/^These must be undone first: Covers .+, gone$/),
    ).toBeInTheDocument();
    await userEvent.click(
      screen.getByRole('button', { name: 'Undo all in order' }),
    );
    expect(h.onUndo).toHaveBeenCalledWith(true);
  });

  it('result_counts_extracted_and_kept_note', async () => {
    const plan = planOf([
      autoItem(0, 'a.gba', 'gba', 'ROMS/GBA'),
      discItem(1),
      discItem(2, { sources: ['Tetris Plus.zip'] }),
    ]);
    render(
      <I18nProvider locale="es">
        <OrganizeResult
          job={view({
            report: {
              job: 'organize-0001',
              moved: 1,
              copied: 0,
              extracted: 2,
              skipped: 0,
              failed: 0,
              set_aside: 0,
              paused: null,
              pause_reason: null,
              resumable_items: [],
              items: [
                { item: 0, status: 'moved', targets: ['/SD/ROMS/GBA/a.gba'] },
                {
                  item: 1,
                  status: 'extracted',
                  targets: ['/SD/ROMS/PS/x.cue'],
                },
                {
                  item: 2,
                  status: 'extracted-kept',
                  targets: ['/SD/ROMS/PS/y.cue'],
                },
              ],
            },
          })}
          plan={plan}
          undo={null}
          error={null}
          onOpen={vi.fn()}
          onUndo={vi.fn()}
          onResume={vi.fn()}
        />
      </I18nProvider>,
    );
    expect(
      screen.getByText(
        'Movidos: 1 · Copiados: 0 · Omitidos: 0 · Errores: 0 · Extraídos: 2',
      ),
    ).toBeInTheDocument();
    // The archive that stayed is said in sight, with its name.
    expect(
      screen.getByText(
        'Tetris Plus.zip · Extraído; el comprimido se queda porque este disco no tiene papelera',
      ),
    ).toBeInTheDocument();
    // Undo counts every placed item, extracted ones too.
    expect(
      screen.getByRole('button', { name: 'Deshacer 3 archivos' }),
    ).toBeInTheDocument();
    await userEvent.click(
      screen.getByRole('button', { name: 'Qué ha pasado con cada archivo' }),
    );
    expect(
      screen.getByText(
        'Next Tetris, The.zip · Extraído · El comprimido se ha enviado a la papelera',
      ),
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        'Tetris Plus.zip · Extraído; el comprimido se queda donde estaba',
      ),
    ).toBeInTheDocument();
  });

  it('no extracted count when nothing was extracted', () => {
    show(view());
    expect(screen.queryByText(/Extracted/)).not.toBeInTheDocument();
  });

  it('undo_archive_lost_message', () => {
    const report: OrganizeUndoReport = {
      job: 'organize-0001',
      removed: [],
      restored: [],
      skipped_modified: [],
      skipped_occupied: [],
      dirs_removed: [],
      archive_lost: ['/pile/Next Tetris, The.zip'],
    };
    render(
      <I18nProvider locale="es">
        <OrganizeResult
          job={view()}
          plan={null}
          undo={{ report: [report], later_jobs: [] }}
          error={null}
          onOpen={vi.fn()}
          onUndo={vi.fn()}
          onResume={vi.fn()}
        />
      </I18nProvider>,
    );
    const alert = screen
      .getByText(
        'No se pudo recuperar el comprimido de la papelera; los archivos extraídos se quedan',
      )
      .closest('[role]')!;
    expect(alert).toHaveTextContent('Next Tetris, The.zip');
  });
  it('names the created folders an undo keeps for the user files in them', () => {
    const report: OrganizeUndoReport = {
      job: 'organize-0001',
      removed: [],
      restored: ['/pile/Pokemon Y.cia'],
      skipped_modified: [],
      skipped_occupied: [],
      dirs_removed: ['/Volumes/SD/3DS/Pokemon Y (World)/Updates'],
      dirs_kept: ['/Volumes/SD/3DS/Pokemon Y (World)', '/Volumes/SD/3DS'],
      archive_lost: [],
    };
    render(
      <I18nProvider locale="es">
        <OrganizeResult
          job={view()}
          plan={null}
          undo={{ report: [report], later_jobs: [] }}
          error={null}
          onOpen={vi.fn()}
          onUndo={vi.fn()}
          onResume={vi.fn()}
        />
      </I18nProvider>,
    );
    const alert = screen
      .getByText('Estas carpetas se quedan porque no están vacías')
      .closest('[role]')!;
    const items = within(alert as HTMLElement).getAllByRole('listitem');
    expect(items.map((li) => li.textContent)).toEqual([
      '/Volumes/SD/3DS/Pokemon Y (World)',
      '/Volumes/SD/3DS',
    ]);
  });

  it('a_duplicate_the_trash_lost_is_not_called_an_archive', () => {
    // A copy set aside to the Trash and an extracted archive sent there
    // too: neither is in the Trash any more when the job is undone.
    const plan = {
      ...planOf([
        {
          ...autoItem(0, 'dup/Tetris (USA).gb', 'gb', 'ROMS/GB'),
          action: 'set-aside',
          keeper: 'ROMS/GB/Tetris (USA).gb',
          relation: 'exact',
          reason: { kind: 'tie' },
          dest: '_Duplicados/dup/Tetris (USA).gb',
        } as OrganizeItem,
        autoItem(1, 'Next Tetris, The.zip', 'gb', 'ROMS/GB', {
          transfer: { kind: 'extract', archive_after: 'trash' },
        } as Partial<OrganizeItem>),
      ]),
      mode: 'move' as const,
      set_aside_trash: true,
    };
    const job = view({
      report: {
        ...view().report!,
        moved: 0,
        copied: 0,
        extracted: 1,
        skipped: 0,
        failed: 0,
        set_aside: 1,
        items: [
          { item: 0, status: 'trashed', targets: ['/T/Tetris (USA).gb'] },
          { item: 1, status: 'extracted', targets: ['/pile/ROMS/GB/n.gb'] },
        ],
      },
    });
    const report: OrganizeUndoReport = {
      job: 'organize-0001',
      removed: [],
      restored: [],
      skipped_modified: [],
      skipped_occupied: [],
      dirs_removed: [],
      archive_lost: ['/pile/dup/Tetris (USA).gb', '/pile/Next Tetris, The.zip'],
    };
    render(
      <I18nProvider locale="en">
        <OrganizeResult
          job={job}
          plan={plan}
          undo={{ report: [report], later_jobs: [] }}
          error={null}
          onOpen={vi.fn()}
          onUndo={vi.fn()}
          onResume={vi.fn()}
        />
      </I18nProvider>,
    );
    // The copy is just gone (its keeper stays in the library): no
    // "the extracted files stay" for it.
    expect(
      screen.getByText('Not in the Trash any more: /pile/dup/Tetris (USA).gb'),
    ).toBeInTheDocument();
    const archive = screen.getByText(/extracted files stay/).closest('[role]')!;
    expect(archive).toHaveTextContent('Next Tetris, The.zip');
    expect(archive).not.toHaveTextContent('Tetris (USA).gb');
  });
  it('lists the items answered «No» as not confirmed (adjustments D16)', async () => {
    const user = userEvent.setup();
    const plan = planOf([
      autoItem(0, 'a.gba', 'gba', 'GBA'),
      autoItem(4, 'Bloodborne', 'ps4', 'PS4'),
    ]);
    render(
      <I18nProvider locale="es">
        <OrganizeResult
          job={view()}
          plan={plan}
          undo={null}
          error={null}
          declined={[4]}
          onOpen={vi.fn()}
          onUndo={vi.fn()}
          onResume={vi.fn()}
        />
      </I18nProvider>,
    );
    await user.click(
      screen.getByRole('button', { name: 'Qué ha pasado con cada archivo' }),
    );
    expect(
      screen.getByText('Bloodborne · No confirmado; se queda donde está'),
    ).toBeInTheDocument();
  });
});
