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
 * then the others that could not be reached. */
export function connectionTargets(services: readonly Service[]): string[] {
  const all = checkableNow(services);
  const lost = all.filter(
    (id) => services.find((s) => s.id === id)?.kind === 'offline',
  );
  const first = all.includes(LIBRETRO) ? [LIBRETRO] : all.slice(0, 1);
  return [...new Set([...first, ...lost])];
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
      else said.add(outcomeOf(was, now, tx));
      good &&= now.kind === 'ok';
    }
  }
  const lost = before.some((s) => s.kind === 'offline');
  const back = lost && !after.some((s) => s.kind === 'offline');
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
        const answers = await useIntegrationsStore
          .getState()
          // Still no connection: there is no point in asking the rest.
          .check(targets, (last) => {
            const s = readServices().find((x) => x.id === last.id);
            return !(connection && s?.kind === 'offline');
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
