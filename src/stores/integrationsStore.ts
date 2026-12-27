/**
 * How the services stand, for the status item and whoever else shows it
 * (integration status spec §3.5). Rust decides and says when something
 * changed; reading it sends nothing and never opens the keychain. Only
 * `check` asks a service, one at a time.
 */
import { create } from 'zustand';

import { getBackend } from '@/ipc/backend';
import { toBackendError, type BackendError } from '@/ipc/errors';
import type { CatalogStatus, IntegrationView, ServiceCheck } from '@/ipc/types';

export type CheckAnswer =
  | ({ id: string } & ServiceCheck)
  | { id: string; asked: false; error: BackendError };

interface IntegrationsState {
  /** Null until the first look. */
  views: IntegrationView[] | null;
  catalog: CatalogStatus | null;
  /** The service being asked now. */
  checking: string | null;
  /** A check the person started goes on. */
  busy: boolean;
  load(): Promise<void>;
  /** Asks these, one after another. `goOn` can end the round early. */
  check(
    ids: readonly string[],
    goOn?: (last: CheckAnswer) => boolean,
  ): Promise<CheckAnswer[]>;
  /** Follows Rust's changes; resolves to the release. */
  connect(): Promise<() => void>;
}

const INITIAL = {
  views: null,
  catalog: null,
  checking: null,
  busy: false,
};

/** The newest look wins: two can overlap. */
let looks = 0;

export const useIntegrationsStore = create<IntegrationsState>()((set, get) => ({
  ...INITIAL,
  async load() {
    const mine = ++looks;
    try {
      const b = await getBackend();
      const [views, catalog] = await Promise.all([
        b.integrationsStatus(),
        b.catalogStatus().catch(() => null),
      ]);
      if (mine === looks) set({ views, catalog });
    } catch {
      // What was known stays; the next change or look tries again.
    }
  },
  async check(ids, goOn = () => true) {
    if (get().busy) return [];
    set({ busy: true });
    const answers: CheckAnswer[] = [];
    try {
      const b = await getBackend();
      for (const id of ids) {
        set({ checking: id });
        let answer: CheckAnswer;
        try {
          answer = { id, ...(await b.checkService(id)) };
        } catch (e) {
          answer = { id, asked: false, error: toBackendError(e) };
        }
        answers.push(answer);
        await get().load();
        if (!goOn(answer)) break;
      }
    } finally {
      set({ checking: null, busy: false });
    }
    return answers;
  },
  async connect() {
    const b = await getBackend();
    const again = () => void get().load();
    const offs = await Promise.all([
      b.onIntegrationsChanged(again),
      // A service turned on or off changes no answer, but what is shown.
      b.onSettingsChanged(again),
    ]);
    again();
    return () => offs.forEach((off) => off());
  },
}));

/** Tests only. */
export function resetIntegrationsStore(): void {
  looks += 1;
  useIntegrationsStore.setState({ ...INITIAL });
}
