import { useContext, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { DeviceCard } from '@/ipc/types';
import { isRowTicked, tickCount } from '@/lib/deviceChoice';
import { formatDecimalSize } from '@/lib/format';
import { counted } from '@/lib/storage';
import { useDeviceCopyStore } from '@/stores/deviceCopyStore';
import {
  gamesThere,
  useDevicesStore,
  type OpenRows,
} from '@/stores/devicesStore';

/** The games that are being chosen to remove, or to bring. Nothing goes from
 * here: what would go is seen first, in its panel. */
export function RemoveFoot({
  device,
  rows,
  canWrite,
}: {
  device: DeviceCard;
  rows: OpenRows | null;
  canWrite: boolean;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const ticks = useDevicesStore((s) => s.ticks);
  const busy = useDeviceCopyStore((s) => s.busy);
  const pick = useDevicesStore((s) => s.pick);
  const n = tickCount(ticks);
  const known = (rows?.rows ?? []).filter((r) => isRowTicked(ticks, r, true));
  // Of the pages that were not read yet, nothing is known.
  const size =
    n > 0 && known.length === n
      ? formatDecimalSize(
          known.reduce((sum, r) => sum + r.device!.bytes, 0),
          locale,
        )
      : null;
  return (
    <div
      role="group"
      aria-label={t('devices.choice.foot')}
      className="device-foot device-choice"
    >
      <div className="device-choice__line">
        <span role="status" className="tabular-nums">
          {n === 0
            ? t('devices.out.pick.none')
            : counted(
                t,
                `devices.choice.${ticks.all && ticks.ids.size === 0 ? 'all' : 'picked'}`,
                n,
                locale,
              )}
          {size !== null && `, ${size}`}
        </span>
        <span className="ml-auto flex flex-wrap justify-end gap-2">
          <Button
            size="sm"
            onClick={() =>
              void useDevicesStore.getState().setQuery({ there: false })
            }
          >
            {t('devices.copy.cancel')}
          </Button>
          <Button
            size="sm"
            variant="primary"
            disabled={n === 0 || !canWrite || busy}
            onClick={() =>
              void useDeviceCopyStore
                .getState()
                [pick](device.id, gamesThere(useDevicesStore.getState()))
            }
          >
            {t(`devices.${pick === 'bring' ? 'bring' : 'out'}.pick.next`)}
          </Button>
        </span>
      </div>
    </div>
  );
}
