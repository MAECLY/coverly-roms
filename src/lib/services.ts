/**
 * How each service stands, as the status item and its list say it
 * (integration status spec §2, §3). Rust decides the state from what was
 * seen; here it gets its words, its place and its one action. Pure: the
 * time comes in, so «hace 4 min» and «no respondía a las 15:42» are tested.
 */
import type {
  CatalogStatus,
  IntegrationView,
  ServiceState,
  ServiceStatus,
} from '@/ipc/types';

import { integration, integrationName } from './integrations';

/** The state of a service of the backend, or the own words of the Switch
 * catalogue and of the updates. */
export type ServiceKind =
  | ServiceState
  | `catalog-${Exclude<CatalogStatus['state'], 'off'>}`
  | 'updates-current'
  | 'updates-available'
  | 'updates-failed';

export type ServiceTone = 'warn' | 'quiet' | 'good';
export type ServiceIcon =
  'warning' | 'offline' | 'key' | 'clock' | 'check' | 'unchecked' | 'off';
export type ServiceAction =
  'setup' | 'key' | 'account' | 'update' | 'check' | 'details';

/** What the updater knows (`useUpdateStore`), in one word. */
export interface UpdatesFacts {
  kind: 'unchecked' | 'checking' | 'current' | 'available' | 'failed';
  /** Checked by itself when Coverly opened. */
  launch?: boolean;
  /** Milliseconds, like the store's. */
  checkedAt: number | null;
}

export interface Service {
  id: string;
  kind: ServiceKind;
  /** Nobody has asked for a while: told in the past, never hidden. */
  past: boolean;
  tone: ServiceTone;
  icon: ServiceIcon;
  /** Something to look at, on and well, or not in use. */
  group: 'attention' | 'on' | 'off';
  status: ServiceStatus;
  /** The date of the Switch catalogue's data (ISO). */
  updated?: string;
  /** The updater looked when Coverly opened. */
  launch?: boolean;
}

export interface Texts {
  t: (key: string, vars?: Record<string, string | number>) => string;
  locale: string;
  /** Unix seconds. */
  now: number;
}

/** The notice about the connection: one, whatever it reaches. */
export const CONNECTION = 'connection';
export const LIBRETRO = 'libretro';
const STEAMGRIDDB = 'steamgriddb';
const SCREENSCRAPER = 'screenscraper';
/** The art sources that can have covers. */
const COVERS: readonly string[] = [
  LIBRETRO,
  STEAMGRIDDB,
  SCREENSCRAPER,
  'gametdb',
];
/** Names that take a plural verb in Spanish. */
const PLURAL: readonly string[] = [LIBRETRO, 'libretro-database', 'updates'];

const K = 'integrations.status';
const many = (id: string) => (PLURAL.includes(id) ? 'Many' : '');
const isAccount = (id: string) => integration(id)?.kind === 'account';

const WARN: readonly ServiceKind[] = [
  'app-rejected',
  'keychain',
  'limited-daily',
  'limited',
  'refused',
  'down',
  'offline',
  'partial',
  'catalog-failed-old',
  'catalog-failed-none',
  'catalog-rejected',
  'catalog-remove-failed',
  'updates-failed',
];
const ICON: Partial<Record<ServiceKind, ServiceIcon>> = {
  'not-in-build': 'off',
  off: 'off',
  'not-set-up': 'key',
  'limited-daily': 'clock',
  limited: 'clock',
  offline: 'offline',
  ok: 'check',
  unchecked: 'unchecked',
  'catalog-pending': 'clock',
  'catalog-downloading': 'clock',
  'catalog-ready': 'check',
  'updates-current': 'check',
  'updates-available': 'clock',
};

function service(
  id: string,
  kind: ServiceKind,
  status: ServiceStatus,
  now: number,
  enabled = true,
): Service {
  const past = status.fresh_until !== undefined && now >= status.fresh_until;
  const warn = WARN.includes(kind);
  const good =
    kind === 'ok' || kind === 'catalog-ready' || kind === 'updates-current';
  const off = !enabled || kind === 'off' || kind === 'not-in-build';
  return {
    id,
    kind,
    past,
    tone: past ? 'quiet' : warn ? 'warn' : good ? 'good' : 'quiet',
    icon: ICON[kind] ?? 'warning',
    group: off ? 'off' : warn || kind === 'not-set-up' ? 'attention' : 'on',
    status,
  };
}

/** Every service of the list, from the backend's views and the two that
 * keep their own state. */
export function servicesFrom({
  views,
  catalog,
  updates,
  now,
}: {
  views: readonly IntegrationView[];
  catalog: CatalogStatus | null;
  updates: UpdatesFacts;
  now: number;
}): Service[] {
  const unseen: ServiceStatus = { state: 'unchecked' };
  return views.map((v) => {
    if (v.id === 'switch-catalog' && v.enabled && catalog) {
      if (catalog.state === 'off') return service(v.id, 'off', unseen, now);
      const s = service(v.id, `catalog-${catalog.state}`, unseen, now);
      return 'updated' in catalog ? { ...s, updated: catalog.updated } : s;
    }
    if (v.id === 'updates') {
      const kind: ServiceKind =
        updates.kind === 'unchecked' || updates.kind === 'checking'
          ? 'unchecked'
          : `updates-${updates.kind}`;
      const at =
        updates.checkedAt === null
          ? {}
          : { at: Math.floor(updates.checkedAt / 1000) };
      const s = service(v.id, kind, { ...unseen, ...at }, now);
      return updates.launch ? { ...s, launch: true } : s;
    }
    return service(v.id, v.status.state, v.status, now, v.enabled);
  });
}

const isOffline = (s: Service) => s.group !== 'off' && s.kind === 'offline';

/** One notice for the connection, however many services it reaches. */
function connection(services: readonly Service[]): Service | null {
  const all = services.filter(isOffline);
  const first = all[0];
  if (!first) return null;
  const since = Math.min(...all.map((s) => s.status.since ?? Infinity));
  // As current as the last one that noticed it.
  const last = all.reduce((a, b) =>
    (b.status.fresh_until ?? 0) > (a.status.fresh_until ?? 0) ? b : a,
  );
  return {
    ...last,
    id: CONNECTION,
    status: {
      ...last.status,
      ...(Number.isFinite(since) && { since }),
    },
  };
}

/** What needs attention, the connection first. */
export function attention(services: readonly Service[]): Service[] {
  const net = connection(services);
  const others = services.filter(
    (s) => s.group === 'attention' && s.kind !== 'offline',
  );
  return net ? [net, ...others] : others;
}

/** The others that are on. Without a connection, what was last known. */
export function rest(services: readonly Service[]): Service[] {
  return services
    .filter((s) => s.group === 'on' || isOffline(s))
    .map((s) => {
      if (s.kind !== 'offline') return s;
      const at = s.status.answered_at;
      const known: Service = {
        ...s,
        kind: at === undefined ? 'unchecked' : 'ok',
        icon: at === undefined ? 'unchecked' : 'check',
        past: true,
        tone: 'quiet',
        group: 'on',
        status: at === undefined ? { state: 'unchecked' } : { state: 'ok', at },
      };
      return known;
    });
}

export const notInUse = (services: readonly Service[]) =>
  services.filter((s) => s.group === 'off');

/** Kinds that no request can change: something is missing first. */
const NO_POINT: readonly ServiceKind[] = [
  'app-rejected',
  'keychain',
  'not-set-up',
];

/** One request can say how it stands. */
function checkable(s: Service): boolean {
  if (s.id === CONNECTION) return true;
  if (s.group === 'off' || NO_POINT.includes(s.kind)) return false;
  if (!s.past && (s.kind === 'limited' || s.kind === 'limited-daily'))
    return false;
  return Boolean(integration(s.id)?.test);
}

/** What «Comprobar ahora» asks. ScreenScraper only by itself: nobody has
 * measured whether its account check uses up the daily quota. */
export function checkableNow(services: readonly Service[]): string[] {
  return services
    .filter((s) => s.id !== SCREENSCRAPER && checkable(s))
    .map((s) => s.id);
}

export function actionOf(s: Service): ServiceAction {
  switch (s.kind) {
    case 'not-set-up':
    case 'keychain':
      return 'setup';
    case 'refused':
      return isAccount(s.id) ? 'account' : 'key';
    case 'app-rejected':
      return 'update';
    default:
      return checkable(s) ? 'check' : 'details';
  }
}

/* ---------- Words ---------- */

const clock = (at: number, locale: string) =>
  new Intl.DateTimeFormat(locale, { timeStyle: 'short' }).format(at * 1000);
const day = (at: number | string, locale: string) =>
  new Intl.DateTimeFormat(locale, {
    day: 'numeric',
    month: 'short',
    // A date without a time is a day, not midnight in Greenwich.
    ...(typeof at === 'string' && { timeZone: 'UTC' }),
  }).format(typeof at === 'string' ? new Date(at) : at * 1000);

/** «a las 15:42» today, «el 25 dic» any other day. */
export function whenOf(at: number, { t, locale, now }: Texts): string {
  const date = new Date(at * 1000);
  if (date.toDateString() !== new Date(now * 1000).toDateString())
    return t(`${K}.on`, { date: day(at, locale) });
  const time = clock(at, locale);
  return t(/^1\D/.test(time) ? `${K}.atOne` : `${K}.at`, { time });
}

/** «Desde las 15:42»: the hour without its preposition. */
const sinceWhen = (at: number, tx: Texts) =>
  whenOf(at, tx).replace(/^(a|at|on) /, '');

/** «hace 4 min», «ahora». */
function ago(at: number, { locale, now }: Texts): string {
  const f = new Intl.RelativeTimeFormat(locale, {
    numeric: 'auto',
    style: 'short',
  });
  const s = Math.max(0, now - at);
  if (s < 60) return f.format(0, 'second');
  if (s < 3600) return f.format(-Math.floor(s / 60), 'minute');
  if (s < 86_400) return f.format(-Math.floor(s / 3600), 'hour');
  return f.format(-Math.floor(s / 86_400), 'day');
}

const upper = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
const lower = (s: string) => s.charAt(0).toLowerCase() + s.slice(1);

/** The text of `key`, or null when the catalogue has none. */
function maybe(tx: Texts, key: string, vars?: Record<string, string>) {
  const text = tx.t(key, vars);
  return text === key ? null : text;
}

/** The name as a title: «Imágenes de libretro». */
export function nameOf(id: string, tx: Texts): string {
  const own = maybe(tx, `${K}.name.${id}`);
  if (own) return own;
  const entry = integration(id);
  return entry ? integrationName(entry, tx.t) : id;
}

/** The name inside a sentence: «imágenes de libretro». */
export const nameWithin = (id: string, tx: Texts) =>
  maybe(tx, `${K}.in.${id}`) ?? nameOf(id, tx);

/** The name that starts a sentence: «Las imágenes de libretro». */
const nameFirst = (id: string, tx: Texts) =>
  maybe(tx, `${K}.the.${id}`) ?? nameOf(id, tx);

/** The state in a few words. */
export function wordOf(s: Service, tx: Texts): string {
  const { t, locale } = tx;
  const at = s.status.at;
  const plural = many(s.id);
  switch (s.kind) {
    case 'ok':
      if (at === undefined) return t(`${K}.word.unchecked`);
      return s.past
        ? t(`${K}.past.ok${plural}`, { when: whenOf(at, tx) })
        : t(`${K}.word.ok${plural}`, { ago: ago(at, tx) });
    case 'down':
      if (s.past) return t(`${K}.past.down${plural}`);
      return t(
        s.status.closed ? `${K}.word.closed` : `${K}.word.down${plural}`,
      );
    case 'partial': {
      if (s.past) return t(`${K}.past.down${plural}`);
      const n = s.status.missing ?? 0;
      return t(`${K}.word.partial${plural}${n === 1 ? 'One' : ''}`, { n });
    }
    case 'limited':
      return t(`${K}.${s.past ? 'past' : 'word'}.limited${plural}`);
    case 'limited-daily':
      return s.past && at !== undefined
        ? t(`${K}.past.limited-daily`, { when: whenOf(at, tx) })
        : t(`${K}.word.limited-daily`);
    case 'refused':
    case 'not-set-up':
      return t(`${K}.word.${s.kind}${isAccount(s.id) ? 'Account' : ''}`);
    case 'catalog-ready':
      return t(`${K}.word.catalog-ready`, { date: day(s.updated!, locale) });
    case 'updates-current':
      return s.launch || at === undefined
        ? t(`${K}.word.updates-launch`)
        : t(`${K}.word.updates-current`, { ago: ago(at, tx) });
    default:
      return t(`${K}.word.${s.kind}`);
  }
}

/** What the service is for. */
export const purposeOf = (id: string, tx: Texts) => tx.t(`${K}.for.${id}`);

const isDown = (s: Service) =>
  s.kind === 'down' && !s.past && s.group === 'attention';

/** What stops working, since when, and who covers it. */
export function effectOf(
  s: Service,
  all: readonly Service[],
  tx: Texts,
): string {
  const { t, locale } = tx;
  const other = (id: string) => all.find((o) => o.id === id);
  const effect = () => {
    if (s.id === LIBRETRO) {
      if (s.kind === 'partial') return t(`${K}.effect.libretroPartial`);
      if (other(STEAMGRIDDB)?.kind === 'ok')
        return t(`${K}.effect.libretroCovered`);
    }
    return t(`${K}.effect.${s.id}`);
  };
  switch (s.kind) {
    case 'app-rejected':
      return t(`${K}.effect.app-rejected`, { name: nameOf(s.id, tx) });
    case 'catalog-failed-old':
      return t(`${K}.effect.catalog-failed-old`, {
        date: day(s.updated!, locale),
      });
    case 'catalog-failed-none':
      return t(`${K}.effect.catalog-failed-none`);
    case 'catalog-rejected':
      return t('integrations.switchCatalog.rejected');
    case 'catalog-remove-failed':
      return t('integrations.switchCatalog.removeFailed');
    case 'not-set-up': {
      if (s.id !== STEAMGRIDDB) return effect();
      const libretro = other(LIBRETRO);
      const only = libretro && isDown(libretro);
      return `${only ? t(`${K}.effect.steamgriddbOnly`) : effect()} ${t(`${K}.effect.free`)}`;
    }
  }
  const { at, since, fresh_until } = s.status;
  if (s.past && at !== undefined) {
    const nobody = t(`${K}.past.nobody`, { when: upper(whenOf(at, tx)) });
    return `${nobody} ${t(`${K}.past.still`, { effect: lower(effect()) })}`;
  }
  if (s.kind === 'limited' && fresh_until !== undefined)
    return `${t(`${K}.until`, { when: sinceWhen(fresh_until, tx) })} ${effect()}`;
  if (s.kind === 'keychain' || s.kind === 'limited-daily') return effect();
  return since === undefined
    ? effect()
    : `${t(`${K}.since`, { when: sinceWhen(since, tx) })} ${effect()}`;
}

/* ---------- The one line of the bar ---------- */

export type Summary = {
  tone: 'warn' | 'quiet';
  icon: ServiceIcon | 'checking';
  /** How many notices need attention. */
  count: number;
  say:
    | { kind: 'checking' | 'noCovers' | 'good' | 'unchecked' }
    | { kind: 'one'; service: Service }
    | { kind: 'several' | 'severalPast' | 'severalMissing'; n: number };
};

export function summarize(
  services: readonly Service[],
  checking: boolean,
): Summary {
  if (checking)
    return {
      tone: 'quiet',
      icon: 'checking',
      count: 0,
      say: { kind: 'checking' },
    };
  const blocks = attention(services);
  const count = blocks.length;
  const missing = blocks.filter((s) => s.kind === 'not-set-up');
  const past = blocks.filter((s) => s.past);
  const now = blocks.filter((s) => !s.past && s.kind !== 'not-set-up');
  const one = (s: Service, tone: Summary['tone']): Summary => ({
    tone,
    icon: s.icon,
    count,
    say: { kind: 'one', service: s },
  });

  if (now[0]) {
    if (now[0].id === CONNECTION) return one(now[0], 'warn');
    const covers = services.filter(
      (s) => COVERS.includes(s.id) && s.group !== 'off',
    );
    const could = (s: Service) =>
      s.group === 'on' || s.past || s.kind === 'partial';
    const base = { tone: 'warn', icon: 'warning', count } as const;
    if (now.some((s) => COVERS.includes(s.id)) && !covers.some(could)) {
      // With only one source on, its own words say more.
      if (covers.length > 1) return { ...base, say: { kind: 'noCovers' } };
    }
    return now.length === 1
      ? one(now[0], 'warn')
      : { ...base, say: { kind: 'several', n: now.length } };
  }
  if (past[0])
    return past.length === 1
      ? one(past[0], 'quiet')
      : {
          tone: 'quiet',
          icon: 'warning',
          count,
          say: { kind: 'severalPast', n: past.length },
        };
  if (missing[0])
    return missing.length === 1
      ? one(missing[0], 'quiet')
      : {
          tone: 'quiet',
          icon: 'key',
          count,
          say: { kind: 'severalMissing', n: missing.length },
        };
  const answered = services.some((s) => s.group === 'on' && s.kind === 'ok');
  return {
    tone: 'quiet',
    icon: answered ? 'check' : 'unchecked',
    count: 0,
    say: { kind: answered ? 'good' : 'unchecked' },
  };
}

/** One service in a sentence: «imágenes de libretro no responden». */
function sayOne(s: Service, tx: Texts): string {
  const { t } = tx;
  const name = nameWithin(s.id, tx);
  const plural = many(s.id);
  const when = s.status.at === undefined ? '' : whenOf(s.status.at, tx);
  if (s.id === CONNECTION)
    return s.past ? t(`${K}.say.pastOffline`, { when }) : t(`${K}.say.offline`);
  switch (s.kind) {
    case 'down':
    case 'partial':
      if (s.past) return t(`${K}.say.pastDown${plural}`, { name, when });
      if (s.kind === 'down') return t(`${K}.say.down${plural}`, { name });
      break;
    case 'limited':
      return s.past
        ? t(`${K}.say.pastLimited${plural}`, { name, when })
        : t(`${K}.say.limited${plural}`, { name });
    case 'limited-daily':
      return s.past
        ? t(`${K}.say.pastLimitedDaily`, { name, when })
        : t(`${K}.say.limited-daily`, { name });
    case 'refused':
      return t(`${K}.say.refused${isAccount(s.id) ? 'Account' : ''}`, {
        name,
      });
    case 'not-set-up':
      return t(`${K}.say.missing${isAccount(s.id) ? 'Account' : ''}`, {
        name,
      });
  }
  return t(`${K}.say.problem`, { name, word: lower(wordOf(s, tx)) });
}

/** The whole sentence: the tooltip and the accessible name. */
export function summaryText({ say }: Summary, tx: Texts): string {
  const { t } = tx;
  const what =
    say.kind === 'one'
      ? sayOne(say.service, tx)
      : 'n' in say
        ? t(`${K}.say.${say.kind}`, { n: say.n })
        : t(`${K}.say.${say.kind}`);
  return t(`${K}.bar`, { what });
}

/* ---------- What a check, or the use of Coverly, found ---------- */

/** What a check found, always with the name of the service. */
export function outcomeOf(
  before: Service | undefined,
  after: Service,
  tx: Texts,
): string {
  const { t } = tx;
  const name = nameFirst(after.id, tx);
  const plural = many(after.id);
  const failed = before?.kind === 'down' || before?.kind === 'offline';
  switch (after.kind) {
    case 'ok':
      return t(`${K}.toast.${failed ? 'again' : 'ok'}${plural}`, { name });
    case 'offline':
      return t(
        `${K}.toast.${before?.kind === 'offline' ? 'stillOffline' : 'offline'}`,
      );
    case 'down':
      return t(
        `${K}.toast.${before?.kind === 'down' ? 'still' : 'down'}${plural}`,
        { name },
      );
    case 'refused':
      return t(`${K}.toast.refused${isAccount(after.id) ? 'Account' : ''}`, {
        name,
      });
    case 'limited':
      return t(`${K}.toast.limited${plural}`, { name });
    case 'limited-daily':
      return t(`${K}.toast.limited-daily`, { name });
    default:
      return t(`${K}.toast.other`, { name, word: lower(wordOf(after, tx)) });
  }
}

const FAILING: readonly ServiceKind[] = [
  'app-rejected',
  'keychain',
  'limited-daily',
  'limited',
  'refused',
  'down',
  'offline',
  'partial',
];

/** What changed by itself between two looks and is worth saying: a
 * service that became a problem, or that answers again. Never an age. */
export function changesOf(
  before: readonly Service[],
  after: readonly Service[],
  tx: Texts,
): string[] {
  const said = new Set<string>();
  for (const s of after) {
    const was = before.find((b) => b.id === s.id);
    if (!was || s.group === 'off' || was.kind === s.kind) continue;
    const fails = FAILING.includes(s.kind);
    const back = s.kind === 'ok' && FAILING.includes(was.kind);
    if (!fails && !back) continue;
    // One sentence for the connection, not one per service.
    if (back && was.kind === 'offline') said.add(tx.t(`${K}.toast.online`));
    else said.add(outcomeOf(was, s, tx));
  }
  return [...said];
}
