import { useCallback, useContext, useEffect, useMemo } from 'react';

import { toast } from '@/components/ui/toaster';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey, toBackendError } from '@/ipc/errors';
import type { DeviceCard } from '@/ipc/types';
import { takenText } from '@/lib/deviceChoice';
import type { Game } from '@/lib/games';
import { counted } from '@/lib/storage';
import { useDeviceChoiceStore } from '@/stores/deviceChoiceStore';
import { useDevicesStore } from '@/stores/devicesStore';
import { useNavStore } from '@/stores/navStore';

export interface TakeTo {
  devices: readonly Pick<DeviceCard, 'id' | 'nickname'>[];
  take(device: string, games: readonly Game[]): void;
}

const NONE: readonly DeviceCard[] = [];

/**
 * «Llevar a…» (devices spec V48): with an update or a DLC to say something
 * of, the panel on the screen of the device; otherwise they are chosen at
 * once, and it is said. It only writes in the database, so no disk has to
 * be connected.
 */
export function useTakeTo(library: boolean): TakeTo {
  const t = useT();
  const locale = useContext(LocaleContext);
  const devices = useDevicesStore((s) => s.view?.devices ?? NONE);
  useEffect(() => {
    if (library) void useDevicesStore.getState().load();
  }, [library]);

  const take = useCallback(
    (id: string, chosen: readonly Game[]) => {
      // The revision that the library shows, not every one of them.
      const games = chosen.flatMap((g) => g.entry.game_id ?? []);
      if (games.length === 0) return;
      const open = () => useNavStore.getState().openDevice(id);
      const fail = (e: unknown) => {
        const { code, detail } = toBackendError(e);
        toast.error(t(errorKey(code), { detail: detail ?? '' }));
      };
      void (async () => {
        const got = await useDeviceChoiceStore
          .getState()
          .ask(id, { games }, 'take');
        if (got === 'open') return open();
        if (got === 'stale') return;
        if (got !== 'nothing') return fail(got);
        const name =
          useDevicesStore.getState().view?.devices.find((d) => d.id === id)
            ?.nickname ?? '';
        // The ones of a system that is off there cannot go.
        const { asked } = useDeviceChoiceStore.getState();
        const said: string[] = [];
        try {
          if (asked.games.length > 0) {
            const done = await (
              await getBackend()
            ).pickDeviceGames(id, { games: asked.games, take: true });
            said.push(takenText(t, { ...done, take: true }, name, locale));
          }
          if (asked.off > 0)
            said.push(
              counted(t, 'devices.choice.off', asked.off, locale, { name }),
            );
          toast(said.join(' '), {
            action: { label: t('devices.sheet.see', { name }), onClick: open },
          });
        } catch (e) {
          fail(e);
        }
      })();
    },
    [t, locale],
  );
  return useMemo(() => ({ devices, take }), [devices, take]);
}
