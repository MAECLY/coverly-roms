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
import type {
  FillRequest,
  JobView,
  SearchOutcome,
  SearchSummary,
  SourceId,
} from '@/ipc/types';
import { useCredentialsStore } from '@/stores/credentialsStore';
import { useJobStore } from '@/stores/jobStore';
import { resetLibraryStore, useLibraryStore } from '@/stores/libraryStore';
import { resetNavStore } from '@/stores/navStore';
import { resetSettingsStore, useSettingsStore } from '@/stores/settingsStore';
import { NO_TALLY } from '@/test/fill';
import { stubLayout } from '@/test/layout';
import { MemoryStorage } from '@/test/storage';

// Whole searches through the app: a busy machine needs more than a second.
configure({ asyncUtilTimeout: 10_000 });
vi.setConfig({ testTimeout: 30_000 });

const ALL: readonly SourceId[] = [
  'libretro',
  'steamgriddb',
  'screenscraper',
  'gametdb',
  'titledb',
  'embedded',
];

let backend: MockBackend;
let asked: FillRequest[];

/** The whole app, with these sources on. SteamGridDB has no key. */
async function setup(
  opts: MockOptions = {},
  on: readonly SourceId[] = ['libretro', 'steamgriddb', 'embedded'],
  language: 'es' | 'en' = 'es',
) {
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
  await useSettingsStore.getState().load();
  await useSettingsStore.getState().update({
    general: { language },
    sources: { order: ALL.map((id) => ({ id, enabled: on.includes(id) })) },
  });
  await useLibraryStore.getState().open(MOCK_LIBRARIES[1].path);
  render(<Root />);
}

const FILL = { es: 'Rellenar arte que falta', en: 'Fill missing art' };

async function openWizard(language: 'es' | 'en' = 'es') {
  await userEvent.click(screen.getByRole('button', { name: FILL[language] }));
  return screen.findByRole('dialog', { name: FILL[language] });
}

/** To the step before the search. */
async function toOverwrite(dialog: HTMLElement) {
  await userEvent.click(
    within(dialog).getByRole('radio', { name: /Toda la biblioteca/ }),
  );
  for (let i = 0; i < 3; i += 1)
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Siguiente' }),
    );
}

async function search() {
  const dialog = await openWizard();
  await toOverwrite(dialog);
  await userEvent.click(
    within(dialog).getByRole('button', { name: 'Vista previa (simulación)' }),
  );
  return dialog;
}

const title = (name: string) =>
  screen.findByRole('heading', { level: 3, name });

/** The buttons that say something, in order (not the dialog's ×). */
const footer = (dialog: HTMLElement) =>
  within(dialog)
    .getAllByRole('button')
    .map((b) => b.textContent ?? '')
    .filter(Boolean);

/** A finished dry run whose plan came out like this. */
function planned(
  outcome: SearchOutcome,
  over: Partial<SearchSummary> = {},
  counts = { auto: 0, review: 0, none: 4 },
) {
  act(() =>
    useJobStore.setState(({ job }) => ({
      job: {
        ...job!,
        plan: {
          ...job!.plan!,
          totals: { not_searched: 0, ...counts },
          troubles: [],
          search: {
            outcome,
            sources: [],
            not_searched: 0,
            not_offered: 0,
            ...over,
          },
        },
      } satisfies JobView,
    })),
  );
}

describe('a fill with nothing to write', () => {
  let restore: () => void;
  beforeEach(() => {
    restore = stubLayout(1280, 800);
    resetSettingsStore();
    resetLibraryStore();
    resetNavStore();
    useJobStore.getState().reset();
  });
  afterEach(() => {
    restore();
    setBackend(null);
    vi.restoreAllMocks();
  });

  it('nobody could answer: says who, why and since when, and never «Ejecutar (0)»', async () => {
    await setup({ sources: 'down' });
    const dialog = await search();
    const h = await title('No se ha podido buscar arte');
    expect(h).toHaveFocus();
    expect(dialog).toHaveTextContent(
      'Ninguna de tus fuentes en línea puede responder ahora. No se ha escrito nada.',
    );
    const [libretro, sgdb] = within(
      within(dialog).getByRole('list', { name: 'Fuentes en línea' }),
    ).getAllByRole('listitem');
    expect(libretro).toHaveTextContent(
      /^libretroNo responde · comprobado a las \d+:\d\d.*Ahora mismo su servidor no entrega ninguna imagen\. El fallo es suyo: tu equipo y tus juegos están bien\.$/,
    );
    expect(sgdb).toHaveTextContent(
      'SteamGridDBSin claveCon una clave gratuita, Coverly busca ahí portadas, fondos, logos e iconos. Se guarda en el llavero de tu equipo.',
    );
    expect(within(dialog).queryByText(/Ejecutar/)).not.toBeInTheDocument();
    expect(footer(dialog)).toEqual([
      'Cerrar',
      'Buscar otra vez',
      'Configurar SteamGridDB',
    ]);
    expect(
      within(dialog).getByText(
        /se ha quedado sin buscar|se han quedado sin buscar/,
      ),
    ).not.toBeVisible();
  });

  it('a repeat asks the failed sources again and does not read like the first time', async () => {
    await setup({ sources: 'down' }, ['libretro']);
    const dialog = await search();
    await title('No se ha podido buscar arte');
    expect(footer(dialog)).toEqual(['Cerrar', 'Buscar otra vez']);
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Buscar otra vez' }),
    );
    await within(dialog).findByText(
      /^Se ha vuelto a preguntar a las .* y libretro sigue sin responder\. No se ha escrito nada\.$/,
    );
    expect(asked.map((r) => r.refresh_sources)).toEqual([
      undefined,
      ['libretro'],
    ]);
    expect(asked[1]).toEqual({ ...asked[0], refresh_sources: ['libretro'] });
    expect(await title('No se ha podido buscar arte')).toHaveFocus();
  });

  it('a repeat that works leads to the plan', async () => {
    await setup({ sources: 'down-once' }, ['libretro']);
    const dialog = await search();
    await title('No se ha podido buscar arte');
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Buscar otra vez' }),
    );
    expect(
      await within(dialog).findByRole('button', { name: /^Ejecutar \([1-9]/ }),
    ).toBeEnabled();
  });

  it('says that it is asking before it looks game by game', async () => {
    await setup({ sources: 'down' }, ['libretro']);
    const dialog = await search();
    await title('No se ha podido buscar arte');
    // The moment before, held still.
    act(() =>
      useJobStore.setState(({ job }) => ({
        job: { ...job!, state: 'gathering', plan: null },
        progress: {
          job: job!.id,
          phase: 'gather',
          done: 0,
          total: 0,
          label: '',
          asking: 'libretro',
          tally: NO_TALLY,
        },
      })),
    );
    expect(await title('Preguntando a libretro…')).toHaveFocus();
    expect(dialog).toHaveTextContent(
      'Se comprueba si su servidor entrega imágenes',
    );
    expect(within(dialog).queryByText(/0 de 0/)).not.toBeInTheDocument();
  });

  it.each<[SearchOutcome, Partial<SearchSummary>, string, string, string[]]>([
    [
      'no-source',
      {},
      'No hay ninguna fuente en línea activada',
      'Coverly solo ha mirado dentro de tus juegos. No se ha escrito nada.',
      ['Cerrar', 'Elegir fuentes'],
    ],
    [
      'no-offer',
      { not_offered: 4 },
      'Tus fuentes no ofrecen este arte',
      'Ninguna fuente activa tiene estos tipos de imagen para estos sistemas. No se ha escrito nada.',
      ['Cerrar', 'Elegir fuentes'],
    ],
    [
      'partial',
      {
        sources: [
          { source: 'libretro', answered: 'all', asked_at: FIXTURE_NOW },
          {
            source: 'steamgriddb',
            answered: 'nothing',
            trouble: 'exhausted',
            asked_at: FIXTURE_NOW,
          },
        ],
      },
      'No se ha encontrado arte, y falta alguna fuente',
      'Las fuentes que respondieron no tienen estas imágenes. No se ha escrito nada.',
      ['Cerrar', 'Buscar otra vez'],
    ],
    [
      'full',
      {
        sources: [
          { source: 'libretro', answered: 'all', asked_at: FIXTURE_NOW },
        ],
        catalogues: ['gametdb'],
      },
      'Ninguna fuente tiene el arte que falta',
      'Se ha buscado en libretro y GameTDB. No se ha escrito nada.',
      ['Cerrar'],
    ],
  ])(
    '%s has its own answer and buttons',
    async (outcome, over, name, text, buttons) => {
      await setup({}, ['libretro']);
      const dialog = await search();
      await within(dialog).findByRole('table');
      planned(outcome, over);
      expect(await title(name)).toHaveFocus();
      expect(dialog).toHaveTextContent(text);
      expect(footer(dialog)).toEqual(buttons);
    },
  );

  it('each source that did not answer says how, and what to do', async () => {
    await setup({ sources: 'down' });
    const dialog = await search();
    await title('No se ha podido buscar arte');
    const row = (trouble: 'limited' | 'closed' | 'offline' | 'app-rejected') =>
      planned('none', {
        sources: [
          {
            source: 'libretro',
            answered: 'nothing',
            trouble,
            asked_at: FIXTURE_NOW,
          },
        ],
      });
    for (const [trouble, state, cause] of [
      ['limited', 'Pide esperar', 'Prueba en unos minutos.'],
      ['closed', 'Cerrado por ahora', 'Está saturado.'],
      ['offline', 'Sin conexión', 'Revisa tu conexión a internet.'],
      ['app-rejected', 'No acepta esta versión', 'no tiene la culpa'],
    ] as const) {
      row(trouble);
      const list = within(dialog).getByRole('list', {
        name: 'Fuentes en línea',
      });
      expect(list).toHaveTextContent(state);
      expect(list).toHaveTextContent(cause);
    }
  });

  it('says that games were not identified, the catalogues being down', async () => {
    await setup({}, ['libretro']);
    const dialog = await search();
    await within(dialog).findByRole('table');
    planned('partial', {
      sources: [
        { source: 'libretro', answered: 'all', asked_at: FIXTURE_NOW },
        {
          source: 'libretro-database',
          answered: 'nothing',
          trouble: 'not-responding',
          asked_at: FIXTURE_NOW,
        },
      ],
    });
    await title('No se ha encontrado arte, y falta alguna fuente');
    const [, row] = within(
      within(dialog).getByRole('list', { name: 'Fuentes en línea' }),
    ).getAllByRole('listitem');
    expect(row).toHaveTextContent(
      /^Catálogos de nombres ?No responde · comprobado a las .*Sin ellos no se reconocen algunos juegos\. Prueba más tarde\.$/,
    );
    expect(footer(dialog)).toEqual(['Cerrar', 'Buscar otra vez']);
  });

  it('a complete library says so, without a word about sources', async () => {
    await setup({ sources: 'down' });
    const dialog = await search();
    await title('No se ha podido buscar arte');
    planned('nothing', {}, { auto: 0, review: 0, none: 0 });
    await title('No hay nada que rellenar aquí');
    expect(
      within(dialog).queryByRole('list', { name: 'Fuentes en línea' }),
    ).toBeNull();
    expect(within(dialog).queryByRole('note')).toBeNull();
    expect(footer(dialog)).toEqual(['Cerrar']);
  });

  it('with images to review and none to write, Review is the way on', async () => {
    await setup({}, ['libretro']);
    const dialog = await search();
    await within(dialog).findByRole('table');
    planned('full', {}, { auto: 0, review: 3, none: 1 });
    expect(within(dialog).getByRole('table')).toBeVisible();
    expect(footer(dialog)).toEqual([
      'Descartar el plan',
      'Cerrar',
      'Revisar (3)',
    ]);
  });

  it('a key saved in Settings leaves the same wizard, ready to search again', async () => {
    await setup({ sources: 'down' });
    const dialog = await search();
    await title('No se ha podido buscar arte');
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Configurar SteamGridDB' }),
    );
    await userEvent.type(await screen.findByLabelText('Clave de API'), 'good');
    await userEvent.click(
      screen.getByRole('button', { name: 'Guardar Clave de API' }),
    );
    await waitFor(() =>
      expect(useCredentialsStore.getState().changes).toBeGreaterThan(0),
    );
    await userEvent.click(screen.getByRole('button', { name: 'Volver' }));
    const back = await screen.findByRole('dialog', { name: FILL.es });
    expect(back).toHaveTextContent(
      'Has cambiado las fuentes. Busca otra vez para usarlas.',
    );
    // What it knew about the sources is out of date.
    expect(
      within(back).queryByRole('list', { name: 'Fuentes en línea' }),
    ).toBeNull();
    expect(footer(back)).toEqual(['Cerrar', 'Buscar otra vez']);
    await userEvent.click(
      within(back).getByRole('button', { name: 'Buscar otra vez' }),
    );
    expect(
      await within(back).findByRole('button', { name: /^Ejecutar \([1-9]/ }),
    ).toBeEnabled();
    expect(back).not.toHaveTextContent('Has cambiado las fuentes');
  });

  it('closing it is done with it: the wizard starts afresh', async () => {
    await setup({ sources: 'down' });
    const dialog = await search();
    await title('No se ha podido buscar arte');
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Cerrar' }),
    );
    const again = await openWizard();
    expect(within(again).getByText('Paso 1 de 5')).toBeInTheDocument();
  });

  it('Trabajos never says that a search nobody answered is ready or finished', async () => {
    await setup({ sources: 'down' });
    const wizard = await search();
    await title('No se ha podido buscar arte');
    await userEvent.click(
      within(wizard).getByRole('button', { name: 'Cerrar' }),
    );
    await userEvent.click(screen.getByRole('button', { name: /^Trabajos/ }));
    const dialog = await screen.findByRole('dialog', { name: 'Trabajos' });
    await title('No se pudo buscar');
    expect(dialog).toHaveTextContent(
      'Ninguna de tus fuentes en línea pudo entregar arte. No se ha escrito nada.',
    );
    expect(dialog).not.toHaveTextContent(/Simulación lista|Terminado/);
    await userEvent.click(
      within(dialog).getByRole('button', { name: 'Buscar otra vez' }),
    );
    // Followed where it was asked for.
    expect(await screen.findByRole('dialog', { name: FILL.es })).toBeVisible();
    await title('No se ha podido buscar arte');
  });

  it('a search of a library read again since cannot be repeated: it points to a new fill', async () => {
    await setup({ sources: 'down' });
    const wizard = await search();
    await title('No se ha podido buscar arte');
    await userEvent.click(
      within(wizard).getByRole('button', { name: 'Cerrar' }),
    );
    act(() => {
      const { last } = useJobStore.getState();
      useJobStore.setState({ last: { ...last!, generation: -1 } });
    });
    await userEvent.click(screen.getByRole('button', { name: /^Trabajos/ }));
    const dialog = await screen.findByRole('dialog', { name: 'Trabajos' });
    const point = 'Para volver a buscar, empieza un relleno nuevo.';
    await title('No se pudo buscar');
    expect(dialog).toHaveTextContent(point);
    const offered = () =>
      within(dialog).queryByRole('button', {
        name: /Buscar otra vez|Configurar/,
      });
    expect(offered()).toBeNull();
    // The key was saved since: what it knew is out of date.
    act(() => useCredentialsStore.getState().bump());
    expect(dialog).toHaveTextContent(point);
    expect(dialog).not.toHaveTextContent('Busca otra vez');
    expect(
      within(dialog).queryByRole('list', { name: 'Fuentes en línea' }),
    ).toBeNull();
    expect(offered()).toBeNull();
  });

  it('a source this build lacks is said beside a plan with images', async () => {
    await setup({}, ['libretro']);
    const dialog = await search();
    await within(dialog).findByRole('table');
    act(() =>
      useJobStore.setState(({ job }) => ({
        job: {
          ...job!,
          plan: {
            ...job!.plan!,
            troubles: [{ source: 'screenscraper', kind: 'not-in-build' }],
          },
        } satisfies JobView,
      })),
    );
    expect(dialog).toHaveTextContent(
      'Esta versión de Coverly no puede usar ScreenScraper, así que no se ha buscado ahí.',
    );
    expect(within(dialog).queryByRole('note')).toBeNull();
  });

  it('a plan that writes nothing is refused, like in Rust', async () => {
    await setup({ sources: 'down' }, ['libretro']);
    await search();
    await title('No se ha podido buscar arte');
    await expect(
      backend.runFill(useJobStore.getState().job!.id),
    ).rejects.toMatchObject({ code: 'nothing-to-write' });
  });

  it('the step before the search says what is known of each source', async () => {
    await setup({}, ['libretro', 'steamgriddb', 'gametdb', 'embedded']);
    const dialog = await openWizard();
    await toOverwrite(dialog);
    const list = await within(dialog).findByRole('list', {
      name: 'Dónde se va a buscar',
    });
    await waitFor(() => expect(list).toHaveTextContent('Sin clave'));
    const rows = within(list).getAllByRole('listitem');
    expect(rows.map((r) => r.textContent)).toEqual([
      'libretroSin comprobarSe le pregunta al empezar la vista previa.',
      'SteamGridDBSin claveNo se buscará ahí. Configurar SteamGridDB',
      'GameTDBSe busca en su listaNo necesita clave.',
    ]);
    // Back from Settings, the keyboard is where it was.
    await userEvent.click(
      within(list).getByRole('button', { name: 'Configurar SteamGridDB' }),
    );
    await userEvent.click(
      await screen.findByRole('button', { name: 'Volver' }),
    );
    expect(
      await screen.findByRole('button', { name: 'Configurar SteamGridDB' }),
    ).toHaveFocus();
  });

  it('without an online source, the step before the search leads to them', async () => {
    await setup({}, ['embedded']);
    const dialog = await openWizard();
    await toOverwrite(dialog);
    expect(dialog).toHaveTextContent(
      'No hay ninguna fuente en línea activada. Coverly solo mirará dentro de tus juegos.',
    );
  });

  it('speaks English', async () => {
    await setup({ sources: 'down' }, ['libretro', 'steamgriddb'], 'en');
    const dialog = await openWizard('en');
    await userEvent.click(
      within(dialog).getByRole('radio', { name: /Whole library/ }),
    );
    for (const name of ['Next', 'Next', 'Next', 'Preview (dry run)'])
      await userEvent.click(within(dialog).getByRole('button', { name }));
    await title('Art could not be searched');
    expect(dialog).toHaveTextContent(
      'None of your online sources can answer right now. Nothing was written.',
    );
    expect(dialog).toHaveTextContent(/Not responding · checked at /);
    expect(footer(dialog)).toEqual([
      'Close',
      'Search again',
      'Set up SteamGridDB',
    ]);
  });
});
