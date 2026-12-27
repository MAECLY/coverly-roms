/**
 * What the mock has seen of each service: the browser's stand-in for
 * Rust's `integrations::status` and `board`. `?mockServices=` starts with
 * something seen: `both` libretro down and no key; `down` libretro down
 * with SteamGridDB working (the second check finds it back); `aged` the
 * same, a while ago; `ok` everything in use answers; `offline` no
 * connection; `limited` SteamGridDB asks to wait.
 */
import type {
  IntegrationView,
  KeyCheck,
  ServiceState,
  ServiceStatus,
  SourceTrouble,
} from '../types';

export const MOCK_SERVICES_SCENARIOS = [
  'both',
  'down',
  'aged',
  'ok',
  'offline',
  'limited',
] as const;
export type MockServicesScenario = (typeof MOCK_SERVICES_SCENARIOS)[number];

/** Seconds a state is told as current (Rust's constants). */
const FRESH: Partial<Record<ServiceState, number>> = {
  ok: 30 * 60,
  down: 15 * 60,
  partial: 15 * 60,
  offline: 5 * 60,
  limited: 10 * 60,
  'limited-daily': 24 * 3600,
};
const REST = 60;

const OF_TROUBLE: Partial<Record<SourceTrouble['kind'], ServiceState>> = {
  auth: 'refused',
  exhausted: 'limited-daily',
  'not-responding': 'down',
  closed: 'down',
  limited: 'limited',
  offline: 'offline',
  'app-rejected': 'app-rejected',
};
const OF_CHECK: Partial<Record<KeyCheck, ServiceState>> = {
  ok: 'ok',
  invalid: 'refused',
  offline: 'offline',
  unavailable: 'down',
  'rate-limited': 'limited',
};

export type MockServices = ReturnType<typeof createMockServices>;

export function createMockServices(opts: {
  now: () => number;
  scenario: MockServicesScenario | null;
}) {
  const { now, scenario } = opts;
  const seen = new Map<string, ServiceStatus>();
  const checked = new Map<string, number>();
  const listeners = new Set<() => void>();
  /** Checks of libretro that still fail; of any service, when offline. */
  let failures = { down: 1, aged: 0, both: Infinity }[scenario as string] ?? 0;
  if (scenario === 'offline') failures = 2;
  /** Whether this check finds no connection: the first two do. */
  const noConnection = () => {
    if (scenario !== 'offline' || failures === 0) return false;
    failures -= 1;
    return true;
  };

  const note = (id: string, state: ServiceState, at = now()) => {
    const was = seen.get(id);
    const fresh = FRESH[state];
    const answered = state === 'ok' ? at : was?.answered_at;
    seen.set(id, {
      state,
      since: was?.state === state ? (was.since ?? at) : at,
      at,
      ...(fresh !== undefined && { fresh_until: at + fresh }),
      ...(answered !== undefined && { answered_at: answered }),
    });
  };
  const seed = (state: ServiceState, minutes: number, ...ids: string[]) => {
    for (const id of ids) note(id, state, now() - minutes * 60);
  };
  const usual = ['steamgriddb', 'libretro-database', 'retroachievements'];
  switch (scenario) {
    case 'both':
      seed('ok', 4, 'libretro-database');
      seed('down', 6, 'libretro');
      break;
    case 'down':
      seed('ok', 4, ...usual);
      seed('down', 6, 'libretro');
      break;
    case 'aged':
      seed('ok', 34, ...usual);
      seed('down', 32, 'libretro');
      break;
    case 'ok':
      seed('ok', 4, 'libretro', ...usual);
      break;
    case 'offline':
      seed('ok', 130, 'libretro', ...usual);
      seed('offline', 2, 'libretro', ...usual);
      break;
    case 'limited':
      seed('ok', 4, 'libretro');
      seed('limited', 3, 'steamgriddb');
      break;
    case null:
  }
  const changed = () => listeners.forEach((cb) => cb());

  return {
    changed,
    onChanged(cb: () => void) {
      listeners.add(cb);
      return () => void listeners.delete(cb);
    },
    note,
    noteTrouble(t: SourceTrouble) {
      const state = OF_TROUBLE[t.kind];
      if (state) note(t.source, state);
    },
    noteCheck(id: string, verdict: KeyCheck) {
      const state = OF_CHECK[verdict];
      if (state) note(id, state);
    },
    /** A key changed: what the old one was told says nothing now. */
    forget(id: string) {
      const s = seen.get(id)?.state;
      if (s !== 'down' && s !== 'offline') seen.delete(id);
    },
    noConnection,
    /** libretro's own check: its server, not a key. */
    checkLibretro(down: boolean): KeyCheck {
      if (noConnection()) return 'offline';
      if (failures > 0) {
        failures -= 1;
        return 'unavailable';
      }
      return down ? 'unavailable' : 'ok';
    },
    /** Seconds until `id` may be asked again, or null. */
    restOf(id: string): number | null {
      const s = seen.get(id);
      const until = Math.max(
        (checked.get(id) ?? -Infinity) + REST,
        (s?.state === 'limited' || s?.state === 'limited-daily'
          ? s.fresh_until
          : undefined) ?? -Infinity,
      );
      return until > now() ? until - now() : null;
    },
    checkedNow: (id: string) => void checked.set(id, now()),
    /** Rust's `service_status`, from the card and what was seen. */
    statusOf(card: Omit<IntegrationView, 'status'>): ServiceStatus {
      const s = seen.get(card.id);
      if (s?.state === 'app-rejected') return { ...s };
      if (!card.built) return { state: 'not-in-build' };
      if (!card.enabled) return { state: 'off' };
      if (card.reason?.kind === 'keychain') return { state: 'keychain' };
      if (card.state === 'not-configured') return { state: 'not-set-up' };
      if (card.state === 'quota') {
        const at = card.quota_at ?? now();
        return {
          state: 'limited-daily',
          since: at,
          at,
          fresh_until: at + FRESH['limited-daily']!,
        };
      }
      return s ? { ...s } : { state: 'unchecked' };
    },
  };
}
