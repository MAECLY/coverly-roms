import { describe, expect, it } from 'vitest';

import { translate, type Locale } from '@/i18n/core';
import type { IntegrationView, ServiceState, ServiceStatus } from '@/ipc/types';

import {
  actionOf,
  attention,
  checkableNow,
  effectOf,
  outcomeOf,
  rest,
  servicesFrom,
  summarize,
  summaryText,
  wordOf,
  type Texts,
  type UpdatesFacts,
} from './services';

/** 2026-12-26 16:00, local time. */
const NOW = new Date(2026, 11, 26, 16, 0).getTime() / 1000;
const MIN = 60;
/** 15:42. */
const SEEN = NOW - 18 * MIN;

const texts = (locale: Locale): Texts => ({
  t: (key, vars) => translate(locale, key, vars),
  locale,
  now: NOW,
});
const es = texts('es');
const en = texts('en');
/** `3:42 PM` has a narrow space that nobody types. */
const plain = (s: string) => s.replace(/[\u202f\u00a0]/g, ' ');

type Given = ServiceState | ServiceStatus;
const DEFAULTS: Record<string, Given> = {
  libretro: 'unchecked',
  steamgriddb: 'unchecked',
  screenscraper: 'off',
  'switch-catalog': 'unchecked',
  updates: 'unchecked',
  igdb: 'off',
  retroachievements: 'unchecked',
  gametdb: 'off',
  wikidata: 'unchecked',
  x360db: 'unchecked',
  'libretro-database': 'unchecked',
};

function views(given: Record<string, Given> = {}): IntegrationView[] {
  return Object.entries({ ...DEFAULTS, ...given }).map(([id, g]) => {
    const status = typeof g === 'string' ? { state: g } : g;
    return {
      id,
      enabled: status.state !== 'off',
      built: status.state !== 'not-in-build',
      fields: [],
      state: 'saved',
      status,
    };
  });
}

const IDLE: UpdatesFacts = { kind: 'unchecked', checkedAt: null };
const services = (
  given: Record<string, Given> = {},
  updates: UpdatesFacts = IDLE,
) =>
  servicesFrom({
    views: views(given),
    catalog: {
      state: 'ready',
      count: 3,
      updated: '2026-12-21',
      fallback: false,
    },
    updates,
    now: NOW,
  });

const ok = (minutes = 4): ServiceStatus => ({
  state: 'ok',
  since: NOW - minutes * MIN,
  at: NOW - minutes * MIN,
  fresh_until: NOW + (30 - minutes) * MIN,
});
/** Seen at 15:42; told as current unless `aged`. */
const seen = (state: ServiceState, aged = false): ServiceStatus => ({
  state,
  since: SEEN,
  at: SEEN,
  fresh_until: aged ? NOW - 1 : NOW + 5 * MIN,
});

function bar(given: Record<string, Given>, checking = false) {
  const s = summarize(services(given), checking);
  return {
    tone: s.tone,
    icon: s.icon,
    count: s.count,
    es: plain(summaryText(s, es)),
    en: plain(summaryText(s, en)),
  };
}

describe('the status item, one row of the table each', () => {
  it.each<[string, Record<string, Given>, ReturnType<typeof bar>]>([
    [
      'offline',
      { libretro: seen('offline'), steamgriddb: seen('offline') },
      {
        tone: 'warn',
        icon: 'offline',
        count: 1,
        es: 'Integraciones: sin conexión',
        en: 'Integrations: offline',
      },
    ],
    [
      'no art source can answer',
      { libretro: seen('down'), steamgriddb: 'not-set-up' },
      {
        tone: 'warn',
        icon: 'warning',
        count: 2,
        es: 'Integraciones: no se pueden buscar portadas',
        en: 'Integrations: covers cannot be searched',
      },
    ],
    [
      'one down, several words',
      { libretro: seen('down'), steamgriddb: ok() },
      {
        tone: 'warn',
        icon: 'warning',
        count: 1,
        es: 'Integraciones: imágenes de libretro no responden',
        en: 'Integrations: libretro images not responding',
      },
    ],
    [
      'one down',
      { wikidata: seen('down') },
      {
        tone: 'warn',
        icon: 'warning',
        count: 1,
        es: 'Integraciones: Wikidata no responde',
        en: 'Integrations: Wikidata not responding',
      },
    ],
    [
      'a key rejected',
      { steamgriddb: seen('refused') },
      {
        tone: 'warn',
        icon: 'warning',
        count: 1,
        es: 'Integraciones: SteamGridDB rechazó la clave',
        en: 'Integrations: SteamGridDB rejected the key',
      },
    ],
    [
      'an account rejected',
      { screenscraper: seen('refused') },
      {
        tone: 'warn',
        icon: 'warning',
        count: 1,
        es: 'Integraciones: ScreenScraper rechazó la cuenta',
        en: 'Integrations: ScreenScraper rejected the account',
      },
    ],
    [
      'one that asks to wait',
      { steamgriddb: seen('limited') },
      {
        tone: 'warn',
        icon: 'clock',
        count: 1,
        es: 'Integraciones: SteamGridDB pide esperar',
        en: 'Integrations: SteamGridDB asks to wait',
      },
    ],
    [
      'a quota used up',
      { screenscraper: seen('limited-daily') },
      {
        tone: 'warn',
        icon: 'clock',
        count: 1,
        es: 'Integraciones: cuota de ScreenScraper agotada',
        en: 'Integrations: ScreenScraper quota used up',
      },
    ],
    [
      'this version is not accepted',
      { screenscraper: seen('app-rejected') },
      {
        tone: 'warn',
        icon: 'warning',
        count: 1,
        es: 'Integraciones: ScreenScraper (no acepta esta versión de Coverly)',
        en: 'Integrations: ScreenScraper (does not accept this version of Coverly)',
      },
    ],
    [
      'several with a problem',
      { steamgriddb: seen('refused'), wikidata: seen('down') },
      {
        tone: 'warn',
        icon: 'warning',
        count: 2,
        es: 'Integraciones: 2 con problemas',
        en: 'Integrations: 2 with problems',
      },
    ],
    [
      'one seen failing some time ago',
      { libretro: seen('down', true), steamgriddb: ok() },
      {
        tone: 'quiet',
        icon: 'warning',
        count: 1,
        es: 'Integraciones: imágenes de libretro no respondían a las 15:42',
        en: 'Integrations: libretro images not responding at 3:42 PM',
      },
    ],
    [
      'offline some time ago',
      { libretro: seen('offline', true) },
      {
        tone: 'quiet',
        icon: 'offline',
        count: 1,
        es: 'Integraciones: sin conexión a las 15:42',
        en: 'Integrations: offline at 3:42 PM',
      },
    ],
    [
      'one without a key',
      { steamgriddb: 'not-set-up' },
      {
        tone: 'quiet',
        icon: 'key',
        count: 1,
        es: 'Integraciones: SteamGridDB sin clave',
        en: 'Integrations: SteamGridDB has no key',
      },
    ],
    [
      'one without an account',
      { retroachievements: 'not-set-up' },
      {
        tone: 'quiet',
        icon: 'key',
        count: 1,
        es: 'Integraciones: RetroAchievements sin cuenta',
        en: 'Integrations: RetroAchievements has no account',
      },
    ],
    [
      'somebody answered and nothing is wrong',
      { libretro: ok(), steamgriddb: ok(45) },
      {
        tone: 'quiet',
        icon: 'check',
        count: 0,
        es: 'Integraciones: sin avisos',
        en: 'Integrations: nothing to report',
      },
    ],
    [
      'nobody was asked',
      {},
      {
        tone: 'quiet',
        icon: 'unchecked',
        count: 0,
        es: 'Integraciones: sin comprobar',
        en: 'Integrations: not checked',
      },
    ],
  ])('%s', (_, given, want) => {
    expect(bar(given)).toEqual(want);
  });

  it('while it checks it says only that', () => {
    expect(bar({ libretro: seen('down') }, true)).toEqual({
      tone: 'quiet',
      icon: 'checking',
      count: 0,
      es: 'Integraciones: comprobando…',
      en: 'Integrations: checking…',
    });
  });

  it('counts only services that are on', () => {
    const off = services({ libretro: ok() });
    expect(off.filter((s) => s.group === 'off').map((s) => s.id)).toEqual([
      'screenscraper',
      'igdb',
      'gametdb',
    ]);
    expect(summarize(off, false).count).toBe(0);
  });

  it('GameTDB could still answer: covers can be searched', () => {
    const s = bar({
      libretro: seen('down'),
      steamgriddb: 'not-set-up',
      gametdb: 'unchecked',
    });
    expect(s.es).toBe('Integraciones: imágenes de libretro no responden');
  });

  it('an outage on another day says the day', () => {
    const at = NOW - 26 * 60 * MIN;
    const s = bar({
      wikidata: { state: 'down', since: at, at, fresh_until: at + 900 },
    });
    expect(s.es).toBe('Integraciones: Wikidata no respondía el 25 dic');
    expect(s.en).toBe('Integrations: Wikidata not responding on Dec 25');
  });
});

const word = (given: Given, id = 'steamgriddb') => {
  const all = services({ [id]: given });
  const s = all.find((x) => x.id === id)!;
  return [plain(wordOf(s, es)), plain(wordOf(s, en))];
};

describe('the word of each state', () => {
  it.each<[Given, string, string, string]>([
    [
      'not-in-build',
      'screenscraper',
      'No disponible en esta versión',
      'Not available in this version',
    ],
    ['off', 'igdb', 'Desactivado', 'Off'],
    [
      'keychain',
      'steamgriddb',
      'No se pudo leer el llavero',
      'The keychain could not be read',
    ],
    ['not-set-up', 'steamgriddb', 'Sin clave', 'No key'],
    ['not-set-up', 'screenscraper', 'Sin cuenta', 'No account'],
    [
      seen('limited-daily'),
      'screenscraper',
      'Cuota agotada por hoy',
      'Quota used up for today',
    ],
    [seen('limited'), 'libretro', 'Piden esperar', 'Ask to wait'],
    [seen('refused'), 'steamgriddb', 'Clave rechazada', 'Key rejected'],
    [seen('down'), 'steamgriddb', 'No responde', 'Not responding'],
    [seen('down'), 'libretro', 'No responden', 'Not responding'],
    [
      { ...seen('down'), closed: true },
      'screenscraper',
      'Cerrado por ahora por saturación',
      'Closed for now, too busy',
    ],
    [
      { ...seen('partial'), missing: 2 },
      'libretro',
      'Responden, pero faltan 2 sistemas',
      'Responding, but 2 systems are missing',
    ],
    [
      { ...seen('partial'), missing: 1 },
      'libretro',
      'Responden, pero falta 1 sistema',
      'Responding, but 1 system is missing',
    ],
    [ok(), 'steamgriddb', 'Respondió hace 4 min', 'Answered 4 min. ago'],
    [
      seen('ok', true),
      'libretro',
      'Respondieron a las 15:42',
      'Answered at 3:42 PM',
    ],
    ['unchecked', 'wikidata', 'Sin comprobar', 'Not checked'],
    [seen('down', true), 'libretro', 'No respondían', 'Were not responding'],
  ])('%j of %s', (given, id, spanish, english) => {
    expect(word(given, id)).toEqual([spanish, english]);
  });

  it('the Switch catalogue and the updates keep their own words', () => {
    const at = {
      kind: 'current',
      launch: true,
      checkedAt: NOW * 1000,
    } as const;
    const all = services({}, at);
    const of = (id: string) =>
      wordOf(
        all.find((s) => s.id === id)!,
        es,
      );
    expect(of('switch-catalog')).toBe('Listo, datos del 21 dic');
    expect(of('updates')).toBe('Al día, visto al abrir');
    const failed = servicesFrom({
      views: views(),
      catalog: { state: 'failed-old', updated: '2026-12-21' },
      updates: { kind: 'failed', checkedAt: null },
      now: NOW,
    });
    expect(attention(failed).map((s) => wordOf(s, es))).toEqual([
      'No se pudo actualizar',
      'No se pudo comprobar',
    ]);
    expect(attention(failed).map((s) => effectOf(s, failed, es))).toEqual([
      'Se usan los datos del 21 dic.',
      'Coverly funciona igual; no sabrás si hay versión nueva.',
    ]);
  });
});

describe('what each one affects', () => {
  const effect = (given: Record<string, Given>, id: string, tx = es) => {
    const all = services(given);
    return plain(
      effectOf(
        attention(all).find((s) => s.id === id)!,
        all,
        tx,
      ),
    );
  };

  it('libretro is covered by SteamGridDB only when that one works', () => {
    expect(effect({ libretro: seen('down') }, 'libretro')).toBe(
      'Desde las 15:42. No se pueden buscar portadas, capturas, pantallas de título ni logos.',
    );
    expect(
      effect({ libretro: seen('down'), steamgriddb: ok() }, 'libretro', en),
    ).toBe(
      'Since 3:42 PM. Screenshots and title screens cannot be searched; covers and logos come from SteamGridDB.',
    );
  });

  it('a missing key says what it would add', () => {
    expect(effect({ steamgriddb: 'not-set-up' }, 'steamgriddb')).toBe(
      'Los juegos que libretro no tiene se quedan sin portada, y no se buscan fondos ni iconos. La clave es gratuita.',
    );
    expect(
      effect(
        { libretro: seen('down'), steamgriddb: 'not-set-up' },
        'steamgriddb',
      ),
    ).toBe(
      'Ahora mismo es la única que podría dar portadas. La clave es gratuita.',
    );
  });

  it('an old outage does not say that it goes on', () => {
    expect(effect({ libretro: seen('down', true) }, 'libretro')).toBe(
      'A las 15:42, y nadie ha vuelto a preguntar. Si sigue igual, no se pueden buscar portadas, capturas, pantallas de título ni logos.',
    );
  });

  it('a version that is not accepted is nobody’s account', () => {
    expect(
      effect({ screenscraper: seen('app-rejected') }, 'screenscraper'),
    ).toBe(
      'ScreenScraper no acepta esta versión de Coverly. Tu cuenta no tiene la culpa.',
    );
  });

  it('without a connection there is one notice, and the last known below', () => {
    const all = services({
      libretro: { ...seen('offline'), answered_at: NOW - 60 * MIN },
      steamgriddb: seen('offline'),
    });
    expect(attention(all).map((s) => s.id)).toEqual(['connection']);
    const rows = rest(all);
    const of = (id: string) => rows.find((s) => s.id === id)!;
    expect(wordOf(of('libretro'), es)).toBe('Respondieron a las 15:00');
    expect(wordOf(of('steamgriddb'), es)).toBe('Sin comprobar');
  });
});

describe('what can be done', () => {
  const action = (given: Given, id = 'steamgriddb') => {
    const all = services({ [id]: given });
    return actionOf(attention(all).find((s) => s.id === id)!);
  };

  it('one action per state', () => {
    expect(action('not-set-up')).toBe('setup');
    expect(action('keychain')).toBe('setup');
    expect(action(seen('refused'))).toBe('key');
    expect(action(seen('refused'), 'screenscraper')).toBe('account');
    expect(action(seen('app-rejected'), 'screenscraper')).toBe('update');
    expect(action(seen('down'))).toBe('check');
    expect(action(seen('limited'))).toBe('details');
    expect(action(seen('limited', true))).toBe('check');
    expect(action(seen('limited-daily'))).toBe('details');
    // Nobody can ask Wikidata without a reason.
    expect(action(seen('down'), 'wikidata')).toBe('details');
  });

  it('«Comprobar ahora» leaves out what must not be asked', () => {
    const all = services({
      steamgriddb: seen('limited'),
      screenscraper: seen('down'),
      igdb: 'not-set-up',
      retroachievements: seen('refused'),
      wikidata: seen('down'),
    });
    expect(checkableNow(all)).toEqual(['libretro', 'retroachievements']);
  });
});

describe('what a check found', () => {
  const said = (
    before: Given,
    after: Given,
    id = 'libretro',
    tx = es,
  ): string => {
    const of = (g: Given) => services({ [id]: g }).find((s) => s.id === id)!;
    return outcomeOf(of(before), of(after), tx);
  };

  it('always names the service', () => {
    expect(said(seen('down'), seen('down'))).toBe(
      'Las imágenes de libretro siguen sin responder.',
    );
    expect(said(seen('down'), ok(0))).toBe(
      'Las imágenes de libretro ya responden.',
    );
    expect(said(seen('down'), ok(0), 'libretro', en)).toBe(
      'libretro images are responding again.',
    );
    expect(said('unchecked', ok(0), 'steamgriddb')).toBe(
      'SteamGridDB responde.',
    );
    expect(said(seen('offline'), seen('offline'))).toBe(
      'Sigue sin haber conexión.',
    );
    expect(said('unchecked', seen('refused'), 'steamgriddb')).toBe(
      'SteamGridDB rechazó la clave.',
    );
  });
});
