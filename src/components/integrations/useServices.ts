import { useContext, useMemo } from 'react';

import { LocaleContext } from '@/i18n/core';
import { useT, type TFunction } from '@/i18n/useT';
import {
  servicesFrom,
  type Service,
  type Texts,
  type UpdatesFacts,
} from '@/lib/services';
import { useIntegrationsStore } from '@/stores/integrationsStore';
import { useUpdateStore } from '@/stores/updateStore';

type UpdateState = ReturnType<typeof useUpdateStore.getState>;

function updatesFacts(
  s: Pick<UpdateState, 'status' | 'offer' | 'trigger' | 'checkedAt'>,
): UpdatesFacts {
  const { checkedAt } = s;
  const launch = s.trigger === 'startup';
  switch (s.status) {
    case 'idle':
      return { kind: 'unchecked', checkedAt };
    case 'checking':
      return { kind: 'checking', checkedAt };
    case 'up-to-date':
      return { kind: 'current', launch, checkedAt };
    case 'error':
      // With an offer it is the download that failed, not the look.
      return { kind: s.offer ? 'available' : 'failed', checkedAt };
    default:
      return { kind: 'available', checkedAt };
  }
}

export const nowSeconds = () => Math.floor(Date.now() / 1000);

/** The services as the stores have them at this moment. */
export function readServices(now = nowSeconds()): Service[] {
  const { views, catalog } = useIntegrationsStore.getState();
  const updates = updatesFacts(useUpdateStore.getState());
  return servicesFrom({ views: views ?? [], catalog, updates, now });
}

/** The same, following the stores; `now` moves the ages. */
export function useServices(now: number): Service[] {
  const views = useIntegrationsStore((s) => s.views);
  const catalog = useIntegrationsStore((s) => s.catalog);
  const status = useUpdateStore((s) => s.status);
  const offer = useUpdateStore((s) => s.offer);
  const trigger = useUpdateStore((s) => s.trigger);
  const checkedAt = useUpdateStore((s) => s.checkedAt);
  return useMemo(
    () =>
      servicesFrom({
        views: views ?? [],
        catalog,
        updates: updatesFacts({ status, offer, trigger, checkedAt }),
        now,
      }),
    [views, catalog, status, offer, trigger, checkedAt, now],
  );
}

export function useTexts(now: number): Texts {
  const t: TFunction = useT();
  const locale = useContext(LocaleContext);
  return useMemo(() => ({ t, locale, now }), [t, locale, now]);
}
