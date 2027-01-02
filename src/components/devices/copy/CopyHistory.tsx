import { useContext, useEffect, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { DeviceHistory, JobHistoryItem } from '@/ipc/types';
import { useDeviceCopyStore, type JobGoes } from '@/stores/deviceCopyStore';
import { useDevicesStore } from '@/stores/devicesStore';
import { useNavStore } from '@/stores/navStore';

import { copiedText } from './copyText';

/** Of a copy to a device, or of what came from it: it goes on, back, or is
 * done with. Which card it is, is asked on the screen of the device. */
export function CopyHistory({
  job: h,
  disabled,
  onLeave,
  onClosed,
}: {
  job: JobHistoryItem & { device: DeviceHistory };
  disabled: boolean;
  /** The screen of the device takes the place of this one. */
  onLeave(): void;
  onClosed(): void;
}): JSX.Element | null {
  const t = useT();
  const locale = useContext(LocaleContext);
  const { id, nickname: name, of, undoing, not_kept: bad } = h.device;
  const there = useDevicesStore(
    (s) => s.view?.devices.find((d) => d.id === id)?.state === 'connected',
  );
  const known = useDevicesStore((s) => s.view !== null);
  // The library may be open without having seen the devices.
  useEffect(() => {
    if (!known) void useDevicesStore.getState().load();
  }, [known]);
  const busy = useDeviceCopyStore((s) => s.busy);
  const running = useDeviceCopyStore(
    (s) => s.view !== null && s.view.state !== 'ended',
  );
  const { task } = h.device;
  const brought = task === 'bring';
  // One of a device that was forgotten is undone by the history itself.
  if (h.undone || (brought && id === null)) return null;
  const label = (key: string) =>
    `${t(`devices.copy.${key}`)}: ${copiedText(t, h.device, locale)}`;
  const go = (goes: JobGoes) => {
    onLeave();
    useNavStore.getState().openDevice(id!);
    void useDeviceCopyStore.getState().go(id!, goes, h.job, { task });
  };
  const undo = undoing ? 'undoRest' : 'undo';
  const off = disabled || busy || running;
  const can = there && !off;
  // What came leaves the library also without the device.
  const canBack = brought ? !off : can;
  return (
    <span className="col-span-full flex flex-wrap items-center gap-x-3 gap-y-1">
      <span className="flex flex-wrap gap-1">
        {of > 0 && !h.complete && !undoing && (
          <Button
            size="sm"
            disabled={!can}
            aria-label={label('resume')}
            onClick={() => go('on')}
          >
            {t('devices.copy.resume')}
          </Button>
        )}
        <Button
          size="sm"
          disabled={!canBack}
          aria-label={label(undo)}
          onClick={() => go('back')}
        >
          {t(`devices.copy.${undo}`)}
        </Button>
        {!h.complete && (
          <Button
            size="sm"
            disabled={off}
            aria-label={label('close')}
            onClick={() =>
              void useDeviceCopyStore.getState().finishJob(h.job).then(onClosed)
            }
          >
            {t('devices.copy.close')}
          </Button>
        )}
      </span>
      {bad && (
        <span className="text-caption text-cr-danger">
          {t('devices.copy.notKept')}
        </span>
      )}
      {known && !there && !running && !(brought && h.complete) && (
        <span className="text-caption text-cr-text-secondary">
          {t(
            `jobs.${id === null ? 'copiedForgotten' : brought ? 'broughtAway' : 'copiedAway'}`,
            { name },
          )}
        </span>
      )}
    </span>
  );
}
