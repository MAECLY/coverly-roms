import {
  act,
  configure,
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { Root } from '@/Root';
import { setBackend } from '@/ipc/backend';
import { FIXTURE_NOW } from '@/ipc/mock/fixture';
import {
  createMockBackend,
  MOCK_LIBRARIES,
  type MockBackend,
  type MockOptions,
} from '@/ipc/mock/mockBackend';
import type { FillRequest, JobTotals, Media, SourceId } from '@/ipc/types';
import { DEFAULT_REGION_ORDER } from '@/lib/fill';
import { useCredentialsStore } from '@/stores/credentialsStore';
import { useJobStore } from '@/stores/jobStore';
import { resetLibraryStore, useLibraryStore } from '@/stores/libraryStore';
import { resetNavStore } from '@/stores/navStore';
import { resetSettingsStore, useSettingsStore } from '@/stores/settingsStore';
import { stubLayout } from '@/test/layout';
import { MemoryStorage } from '@/test/storage';

// Whole jobs through the app: a busy machine needs more than a second.
configure({ asyncUtilTimeout: 10_000 });
vi.setConfig({ testTimeout: 30_000 });

let backend: MockBackend;
let asked: FillRequest[];

interface Setup {
  opts?: MockOptions;
  key?: boolean;
  media?: Media[];
  language?: 'es' | 'en';
}

/** A finished fill, seen in Trabajos. */
async function finished({
  opts = {},
  key = true,
  media = ['cover', 'screenshot'],
  language = 'es',
}: Setup = {}) {
  backend = createMockBackend({
    delayMs: 0,
    now: FIXTURE_NOW,
    pauseAfter: null,
    storage: new MemoryStorage(),
    ...opts,
  });
  asked = [];
  const start = backend.startFill.bind(backend);
  vi.spyOn(backend, 'startFill').mockImplementation((g, r) => {
    asked.push(r);
    return start(g, r);
  });
  setBackend(backend);
  if (key) await backend.setCredential('steamgriddb-api-key', 'good');
  await useSettingsStore.getState().load();
  const on: SourceId[] = ['libretro', 'steamgriddb'];
  const { order } = useSettingsStore.getState().settings!.sources;
  await useSettingsStore.getState().update({
    general: { language },
    sources: {
      order: order.map((s) => ({ ...s, enabled: on.includes(s.id) })),
    },
  });
  await useLibraryStore.getState().open(MOCK_LIBRARIES[1].path);
  render(<Root />);
  const { generation } = useLibraryStore.getState().view!;
  const state = (s: string) =>
    waitFor(() => expect(useJobStore.getState().job?.state).toBe(s));
  await screen.findByRole('button', {
    name: language === 'es' ? /^Trabajos/ : /^Jobs/,
  });
  await act(async () => {
    await useJobStore.getState().start(generation, {
      entry_ids: null,
      media,
      strategy: 'rom-region',
      regions: [...DEFAULT_REGION_ORDER],
      overwrite: 'never',
    });
  });
  await state('planned');
  await act(async () => {
    await useJobStore.getState().run();
  });
  await state('done');
  await userEvent.click(
    screen.getByRole('button', {
      name: language === 'es' ? /^Trabajos/ : /^Jobs/,
    }),
  );
  return screen.findByRole('dialog', {
    name: language === 'es' ? 'Trabajos' : 'Jobs',
  });
}

/** Another result for the job on screen. */
function result(over: Partial<JobTotals>) {
  act(() =>
    useJobStore.setState(({ job }) => ({
      job: { ...job!, result: { ...job!.result!, ...over } },
    })),
  );
}

/** Each count as it reads: `label n why`. */
function lines(dialog: HTMLElement): string[] {
  const out: string[] = [];
  for (const c of within(dialog).getByLabelText(/^(Resultado|Result)$/)
    .children) {
    if (c.tagName === 'DT') out.push(c.textContent ?? '');
    else out.push(`${out.pop()} ${c.textContent}`);
  }
  return out;
}

const totals = () => useJobStore.getState().job!.result!;
const footer = (dialog: HTMLElement) =>
  within(
    within(dialog).getAllByRole('button', { name: 'Cerrar' }).at(-1)!
      .parentElement!,
  )
    .getAllByRole('button')
    .map((b) => b.textContent);

describe('the result of a fill', () => {
  let restore: () => void;
  beforeEach(() => {
    restore = stubLayout(1280, 800);
  });
  afterEach(() => {
    restore();
    setBackend(null);
    resetLibraryStore();
    resetNavStore();
    resetSettingsStore();
    useJobStore.getState().reset();
    vi.restoreAllMocks();
  });

  it('says the games first, then each count with its reason', async () => {
    const dialog = await finished({ opts: { sources: 'down' } });
    const t = totals();
    const { games, filled } = t.covers!;
    expect(dialog).toHaveTextContent(
      `Terminado en parte: ${t.filled} imágenes rellenadas`,
    );
    expect(dialog).toHaveTextContent(
      `${filled} de ${games} juegos sin portada ya la tienen; quedan ${games - filled}.`,
    );
    const all = lines(dialog);
    expect(all[0]).toBe(`Rellenadas ${t.filled} desde SteamGridDB`);
    // Screenshots nobody else offers, and the covers SteamGridDB lacks.
    const n =
      t.not_searched[0]!.count +
      t.not_searched_in.reduce((sum, g) => sum + g.count, 0);
    expect(all).toContain(
      `Sin buscar en libretro ${n} su servidor no respondía`,
    );
    expect(all).toContain(`Por revisar ${t.review} eliges tú la imagen`);
    // The counts say it: no second notice about the same thing.
    expect(within(dialog).queryByText(/no responde ahora/)).toBeNull();
  });

  it('gives every count its own words (en)', async () => {
    const dialog = await finished({ language: 'en', media: ['cover'] });
    result({
      filled: 1,
      from: ['libretro', 'steamgriddb'],
      replaced: 2,
      not_searched: [{ sources: ['steamgriddb'], count: 3 }],
      not_searched_in: [{ sources: ['libretro'], count: 4 }],
      review: 5,
      failed: 0,
      no_art: 6,
      not_offered: 7,
      skipped: 8,
      existing: 9,
      not_done: 10,
      covers: { games: 1, filled: 1 },
    });
    expect(dialog).toHaveTextContent('The game without a cover now has one.');
    expect(lines(dialog)).toEqual([
      'Filled 1 from libretro and SteamGridDB',
      'Replaced 2 with a backup',
      'Not searched 3 SteamGridDB was not responding',
      'Not searched in libretro 4 its server was not responding',
      'To review 5 you choose the image',
      'No art 6 searched, and no source has them',
      'Type not available 7 no active source offers that kind of image',
      'Skipped 8 you skipped them',
      'Already there 9 left as they were',
      'Not done 10 the job did not get to them',
    ]);
  });

  it('a source that asked to wait is not one that is down', async () => {
    const dialog = await finished({ opts: { sources: 'limited' } });
    expect(lines(dialog).join()).toMatch(
      /Sin buscar en libretro \d+ su servidor pedía esperar/,
    );
    expect(dialog).toHaveTextContent(
      'Los catálogos de nombres no responden; se ha seguido sin ellos.',
    );
  });

  it('games the catalogues could not name say so, and can be repeated', async () => {
    const dialog = await finished({ opts: { sources: 'limited' } });
    result({
      not_searched: [],
      not_searched_in: [{ sources: ['libretro-database'], count: 3 }],
      with_key: [],
      review: 0,
    });
    act(() =>
      useJobStore.setState(({ job }) => ({
        job: job && {
          ...job,
          plan: {
            ...job.plan!,
            search: {
              ...job.plan!.search,
              sources: [{ source: 'libretro-database', answered: 'nothing' }],
            },
          },
        },
      })),
    );
    expect(lines(dialog)).toContain(
      'Sin identificar 3 los catálogos de nombres no respondían',
    );
    // The count says it: no second notice about the same thing.
    expect(within(dialog).queryByText(/se ha seguido sin ellos/)).toBeNull();
    expect(footer(dialog).join()).toMatch(/Buscar/);
    act(() =>
      useJobStore.setState(({ job }) => ({
        stillDown: {
          job: job!.id,
          sources: ['libretro-database'],
          limited: [],
          at: FIXTURE_NOW,
        },
      })),
    );
    expect(dialog).toHaveTextContent(
      'el servidor de catálogos sigue sin responder',
    );
    expect(dialog).not.toHaveTextContent('libretro-database');
  });

  it('a source that refuses this version offers no repeat', async () => {
    const dialog = await finished({
      opts: { sources: 'app-rejected' },
      media: ['background'],
    });
    expect(dialog).toHaveTextContent('esta versión');
    expect(footer(dialog).join()).not.toMatch(/Buscar/);
  });

  it('without covers among the types, no games are counted', async () => {
    const dialog = await finished({ media: ['screenshot'] });
    expect(dialog).not.toHaveTextContent('juegos sin portada');
    expect(dialog).toHaveTextContent(/Terminado: \d+ imágenes rellenadas/);
  });

  it('a missing key is one line with a way to fix it, not a repeat', async () => {
    const dialog = await finished({ key: false, media: ['cover'] });
    expect(totals().with_key).toHaveLength(1);
    expect(dialog).toHaveTextContent('Terminado: ');
    expect(dialog).toHaveTextContent('SteamGridDB podría tener más.');
    expect(footer(dialog).join()).not.toContain('pendiente');
    expect(
      within(dialog).getByRole('button', { name: 'Configurar' }),
    ).toHaveAccessibleDescription('SteamGridDB podría tener más.');
  });

  it('a key saved since makes the repeat the way on, for those only', async () => {
    const dialog = await finished({ key: false, media: ['cover'] });
    result({ review: 0 });
    const n = totals().with_key[0]!.count;
    await backend.setCredential('steamgriddb-api-key', 'good');
    act(() => useCredentialsStore.getState().bump());
    const label =
      n === 1 ? 'Buscar la pendiente' : `Buscar las ${n} pendientes`;
    const again = await within(dialog).findByRole('button', { name: label });
    expect(footer(dialog)).toEqual(['Cerrar', label]);
    expect(dialog).not.toHaveTextContent('podría tener más');
    const job = useJobStore.getState().job!.id;
    await userEvent.click(again);
    await screen.findByRole('dialog', { name: 'Rellenar arte que falta' });
    expect(asked.at(-1)).toMatchObject({
      refresh_sources: ['steamgriddb'],
      pending: { job, sources: ['steamgriddb'] },
    });
  });

  it('a source still down starts no job and says when it was asked', async () => {
    const dialog = await finished({ opts: { sources: 'down' } });
    result({ review: 0 });
    const before = useJobStore.getState().job!.id;
    await userEvent.click(
      within(dialog).getByRole('button', { name: /^Buscar las \d+ pend/ }),
    );
    expect(
      await within(dialog).findByText(
        /^Comprobado a las .+: libretro sigue sin responder\. No se ha empezado ningún trabajo\.$/,
      ),
    ).toBeVisible();
    expect(asked).toHaveLength(1);
    // The keyboard is still where it was.
    expect(
      within(dialog).getByRole('button', { name: /^Buscar las \d+ pend/ }),
    ).toHaveFocus();
    expect(useJobStore.getState().job!.id).toBe(before);
  });

  it.each([
    ['es', 'ScreenScraper ha llegado a su límite de hoy'],
    ['en', 'ScreenScraper has reached its limit for today'],
  ] as const)('a daily limit is not an outage (%s)', async (language, why) => {
    const dialog = await finished({ language });
    result({
      review: 0,
      not_searched: [{ sources: ['screenscraper', 'libretro'], count: 3 }],
    });
    vi.spyOn(backend, 'checkFillSources').mockImplementation((_, sources) =>
      Promise.resolve(
        sources.map((source) => ({
          source: source as SourceId,
          answers: false,
          ...(source === 'screenscraper' && { trouble: 'exhausted' as const }),
          asked_at: FIXTURE_NOW,
        })),
      ),
    );
    await userEvent.click(
      within(dialog).getByRole('button', { name: /3 (pendientes|pending)$/ }),
    );
    const said = await within(dialog).findByText(new RegExp(why));
    expect(said).toHaveTextContent(
      language === 'es'
        ? 'libretro sigue sin responder y ScreenScraper'
        : 'libretro is still not responding and ScreenScraper',
    );
    expect(asked).toHaveLength(1);
  });

  it('what is ready or to review is settled before a search', async () => {
    const dialog = await finished({ opts: { sources: 'down-once' } });
    const { review } = totals();
    expect(review).toBeGreaterThan(0);
    const { sources } =
      totals().not_searched_in[0] ?? totals().not_searched[0]!;
    expect(footer(dialog)).toEqual(['Cerrar', `Revisar (${review})`]);
    act(() =>
      useJobStore.setState(({ job }) => ({ job: { ...job!, ready: review } })),
    );
    expect(footer(dialog)).toEqual(['Cerrar', `Rellenar (${review})`]);
    // Not from anywhere else either.
    const { job, repeatPending } = useJobStore.getState();
    expect(await repeatPending(sources)).toBe(false);
    expect(useJobStore.getState().job!.id).toBe(job!.id);
    expect(asked).toHaveLength(1);
    // Nothing left to lose: the search is back.
    act(() => useJobStore.setState({ job: { ...job!, ready: 0 } }));
    result({ review: 0 });
    expect(footer(dialog).join()).toMatch(/Buscar las \d+ pendientes/);
  });

  it('a job of another reading is not reviewed or written', async () => {
    const dialog = await finished();
    const note = /Este trabajo es de otra biblioteca o de una lectura anterior/;
    expect(dialog).not.toHaveTextContent(note);
    act(() =>
      useJobStore.setState(({ job }) => ({
        job: { ...job!, generation: job!.generation + 1, ready: 1 },
      })),
    );
    expect(footer(dialog)).toEqual(['Cerrar']);
    expect(dialog).toHaveTextContent(note);
    result({ review: 0, not_searched: [], not_searched_in: [], with_key: [] });
    expect(dialog).not.toHaveTextContent(note);
  });

  it('says nothing of the result while the job runs again', async () => {
    const dialog = await finished({ media: ['cover'] });
    result({ not_done: 50 });
    expect(lines(dialog).at(-1)).toBe(
      'Sin hacer 50 el trabajo no llegó a ellas',
    );
    act(() =>
      useJobStore.setState(({ job }) => ({
        job: { ...job!, state: 'applying' },
      })),
    );
    expect(within(dialog).queryByLabelText('Resultado')).toBeNull();
    expect(dialog).not.toHaveTextContent('Sin hacer');
    expect(within(dialog).queryByRole('button', { name: /CSV/ })).toBeNull();
  });

  it('a source that is back searches what was left and shows it first', async () => {
    const dialog = await finished({ opts: { sources: 'down-once' } });
    result({ review: 0 });
    const t = totals();
    const n = [...t.not_searched, ...t.not_searched_in].reduce(
      (sum, g) => sum + g.count,
      0,
    );
    await userEvent.click(
      within(dialog).getByRole('button', {
        name: `Buscar las ${n} pendientes`,
      }),
    );
    const wizard = await screen.findByRole('dialog', {
      name: 'Rellenar arte que falta',
    });
    await within(wizard).findByRole('table');
    const { job } = useJobStore.getState();
    expect(job!.state).toBe('planned');
    const { auto, review, none } = job!.plan!.totals;
    expect(auto + review + none).toBe(n);
    expect(
      within(wizard).queryByRole('columnheader', { name: 'Sin buscar' }),
    ).toBeNull();
  });

  it('what is left to review is reviewed and written from here', async () => {
    const dialog = await finished({ media: ['cover'] });
    const { filled, review } = totals();
    expect(footer(dialog)).toEqual(['Cerrar', `Revisar (${review})`]);
    await userEvent.click(
      within(dialog).getByRole('button', { name: `Revisar (${review})` }),
    );
    const queue = await screen.findByRole('dialog', { name: /Revisar/ });
    await userEvent.click(
      await within(queue).findByRole('button', { name: 'Aceptar' }),
    );
    await waitFor(() => expect(useJobStore.getState().job!.ready).toBe(1));
    await userEvent.keyboard('{Escape}');
    const back = await screen.findByRole('dialog', { name: 'Trabajos' });
    expect(footer(back)).toEqual([
      'Cerrar',
      `Revisar (${review - 1})`,
      'Rellenar (1)',
    ]);
    await userEvent.click(
      within(back).getByRole('button', { name: 'Rellenar (1)' }),
    );
    await waitFor(() => expect(totals().filled).toBe(filled + 1));
    expect(useJobStore.getState().job!.ready).toBe(0);
  });

  it('the dry run has a column for what was not searched, only then', async () => {
    await finished({ opts: { sources: 'down' } });
    await userEvent.keyboard('{Escape}');
    const { generation } = useLibraryStore.getState().view!;
    await act(async () => {
      await useJobStore.getState().start(generation, {
        entry_ids: null,
        media: ['cover', 'screenshot'],
        strategy: 'rom-region',
        regions: [...DEFAULT_REGION_ORDER],
        overwrite: 'never',
      });
    });
    await waitFor(() =>
      expect(useJobStore.getState().job?.state).toBe('planned'),
    );
    await userEvent.click(
      screen.getByRole('button', { name: 'Rellenar arte que falta' }),
    );
    const wizard = await screen.findByRole('dialog', {
      name: 'Rellenar arte que falta',
    });
    const table = await within(wizard).findByRole('table');
    expect(
      within(table)
        .getAllByRole('columnheader')
        .map((h) => h.textContent),
    ).toEqual([
      'Sistema',
      'Automáticas',
      'Por revisar',
      'Sin buscar',
      'Sin arte',
    ]);
    const { none, not_searched } = useJobStore.getState().job!.plan!.totals;
    const total = within(table).getByRole('row', { name: /^Total/ });
    expect(
      within(total)
        .getAllByRole('cell')
        .slice(-2)
        .map((c) => c.textContent),
    ).toEqual([String(not_searched), String(none - not_searched)]);
  });
});
