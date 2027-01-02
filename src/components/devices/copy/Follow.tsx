import { useContext, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { DeviceCard } from '@/ipc/types';
import { counted } from '@/lib/storage';
import {
  followCount,
  useDeviceAnswers,
  type ToFollow,
} from '@/stores/deviceAnswers';
import { useDeviceCopyStore } from '@/stores/deviceCopyStore';
import { NO_FILTER, useDevicesStore } from '@/stores/devicesStore';

/** What was answered and has a confirmation of its own: changing, removing
 * and saying which game one is. */
export function Follow({
  device: { id, nickname: name, state },
  of,
  wait = false,
}: {
  device: DeviceCard;
  of: ToFollow | undefined;
  /** What is in the list goes first. */
  wait?: boolean;
}): JSX.Element | null {
  const t = useT();
  const locale = useContext(LocaleContext);
  const busy = useDeviceCopyStore((s) => s.busy);
  if (!of || followCount(of) === 0) return null;
  const open = (what: keyof ToFollow) => {
    const copies = useDeviceCopyStore.getState();
    useDeviceAnswers.getState().followed(id, what);
    if (what === 'change') void copies.change(id, of.change);
    else if (what === 'remove') void copies.remove(id, { games: of.remove });
    else {
      copies.close();
      void useDevicesStore
        .getState()
        .setQuery({ ...NO_FILTER, status: 'unsure' });
    }
  };
  return (
    <section aria-label={t('devices.both.after')} className="both-part">
      <h3>{t('devices.both.after')}</h3>
      <p className="device-note">
        {t(`devices.both.${wait ? 'afterWait' : 'afterSays'}`)}
      </p>
      <div className="device-question__answers">
        {(['change', 'remove', 'pair'] as const).map(
          (what) =>
            of[what].length > 0 && (
              <Button
                key={what}
                disabled={busy || wait || state !== 'connected'}
                onClick={() => open(what)}
              >
                {counted(
                  t,
                  `devices.both.follow.${what}`,
                  of[what].length,
                  locale,
                  { name },
                )}
              </Button>
            ),
        )}
      </div>
    </section>
  );
}
