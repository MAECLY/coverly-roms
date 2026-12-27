import { useCallback } from 'react';

import { toast } from '@/components/ui/toaster';
import { errorKey } from '@/ipc/errors';
import {
  checkableNow,
  CONNECTION,
  LIBRETRO,
  nameWithin,
  outcomeOf,
  whenOf,
  type Service,
  type Texts,
} from '@/lib/services';
import {
  useIntegrationsStore,
  type CheckAnswer,
} from '@/stores/integrationsStore';

import { nowSeconds, readServices } from './useServices';

const K = 'integrations.status.toast';

/** Whom to ask about the connection: libretro first, which needs no key,
 * then the others that could not be reached. With only one of those,
 * another service too: one alone cannot tell its own outage from a lost
 * connection. */
export function connectionTargets(services: readonly Service[]): string[] {
  const all = checkableNow(services);
  const lost = all.filter(
    (id) => services.find((s) => s.id === id)?.kind === 'offline',
  );
  const first = all.includes(LIBRETRO) ? [LIBRETRO] : all.slice(0, 1);
  const asked = [...new Set([...first, ...lost])];
  if (asked.length > 1) return asked;
  return [...asked, ...all.filter((id) => !asked.includes(id)).slice(0, 1)];
}

/** «Responden: imágenes de libretro y SteamGridDB.», then each other. */
function sentences(
  before: readonly Service[],
  after: readonly Service[],
  answers: readonly CheckAnswer[],
  tx: Texts,
): { text: string; good: boolean } {
  const { t } = tx;
  const well: string[] = [];
  const said = new Set<string>();
  let good = true;
  const asked = answers.filter((a) => a.asked);
  const wasLost = before.some((s) => s.kind === 'offline');
  for (const a of answers) {
    const was = before.find((s) => s.id === a.id);
    const now = after.find((s) => s.id === a.id);
    if ('error' in a) {
      good = false;
      said.add(t(errorKey(a.error.code), { detail: a.error.detail ?? '' }));
    } else if (!a.asked) {
      // Resting is worth a word only when nobody was asked.
      if (asked.length > 0) continue;
      good = false;
      const wait = a.wait ?? 0;
      said.add(
        now?.kind !== 'limited' && now?.kind !== 'limited-daily'
          ? t(`${K}.rest`, { n: wait })
          : t(`${K}.wait`, {
              name: nameWithin(a.id, tx),
              when: whenOf(tx.now + wait, tx),
            }),
      );
      // One sentence is enough.
      break;
    } else if (now) {
      const quiet = now.kind === 'ok' && was?.kind !== 'down';
      if (quiet) well.push(nameWithin(a.id, tx));
      // One sentence for the connection, whoever was asked about it.
      else if (now.kind === 'offline')
        said.add(t(`${K}.${wasLost ? 'stillOffline' : 'offline'}`));
      else said.add(outcomeOf(was, now, tx));
      good &&= now.kind === 'ok';
    }
  }
  // It was not the connection if all that was lost is down by itself.
  const back =
    before.some(
      (s) =>
        s.kind === 'offline' &&
        after.find((x) => x.id === s.id)?.kind !== 'down',
    ) && !after.some((s) => s.kind === 'offline');
  const list = new Intl.ListFormat(tx.locale, { type: 'conjunction' });
  const only = asked.length === 1 ? asked[0] : undefined;
  const one = only && after.find((s) => s.id === only.id);
  const wellText =
    well.length === 0
      ? []
      : well.length === 1 && one
        ? [outcomeOf(undefined, one, tx)]
        : [t(`${K}.okAll`, { names: list.format(well) })];
  return {
    text: [...(back ? [t(`${K}.online`)] : wellText), ...said].join(' '),
    good,
  };
}

/** Asks services because the person said so, and says what was found. */
export function useServiceCheck(texts: Texts): (ids: string[]) => void {
  return useCallback(
    (ids) => {
      void (async () => {
        const before = readServices();
        const connection = ids.includes(CONNECTION);
        const targets = connection ? connectionTargets(before) : ids;
        const kindOf = (id: string, all: readonly Service[]) =>
          all.find((s) => s.id === id)?.kind;
        let lost = 0;
        const answers = await useIntegrationsStore
          .getState()
          .check(targets, (last) => {
            if (!connection) return true;
            // Two out of reach: there is no point in asking the rest.
            if (kindOf(last.id, readServices()) === 'offline')
              return ++lost < 2;
            // It works: only those that were lost are left to ask.
            const next = targets[targets.indexOf(last.id) + 1];
            return next !== undefined && kindOf(next, before) === 'offline';
          });
        if (answers.length === 0) return;
        const now = nowSeconds();
        const { text, good } = sentences(before, readServices(now), answers, {
          ...texts,
          now,
        });
        if (!text) return;
        if (good) toast.success(text);
        else toast(text);
      })();
    },
    [texts],
  );
}
