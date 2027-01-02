import { useContext, useEffect, useState, type JSX } from 'react';

import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { CheckLine } from '@/components/devices/CheckLine';
import { useReturnFocus } from '@/components/ui/useReturnFocus';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import type { DeviceCard } from '@/ipc/types';
import { counted } from '@/lib/storage';
import { useDevicesStore } from '@/stores/devicesStore';

/** «Olvidar» (devices spec V44): Coverly's rows go, and its own file on the
 * card only if it is asked for. No game does. */
export function ForgetDeviceDialog({
  device,
  onClose,
  onForgotten,
}: {
  device: DeviceCard;
  onClose(): void;
  onForgotten(): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const onCloseAutoFocus = useReturnFocus();
  const [cardFile, setCardFile] = useState(false);
  /** How many games of it this computer keeps. */
  const [kept, setKept] = useState(0);
  useEffect(() => {
    let here = true;
    getBackend()
      .then((b) => b.keptFiles())
      .then((all) => {
        const mine = all.filter((k) => k.device === device.id);
        if (here) setKept(mine.reduce((n, k) => n + k.games.length, 0));
      })
      // It is only told.
      .catch(() => undefined);
    return () => {
      here = false;
    };
  }, [device.id]);
  const { state, want } = device.card_file;
  const there = state === 'ok' || state === 'damaged';
  return (
    <AlertDialog open onOpenChange={(open) => !open && onClose()}>
      <AlertDialogContent onCloseAutoFocus={onCloseAutoFocus}>
        <AlertDialogHeader>
          <AlertDialogTitle>
            {t('devices.forget.title', { name: device.nickname })}
          </AlertDialogTitle>
          <AlertDialogDescription>
            {t('devices.forget.body')}
          </AlertDialogDescription>
        </AlertDialogHeader>
        {there && (
          <CheckLine
            label={t('devices.forget.cardFile')}
            hint={t('devices.forget.cardFileHint')}
            checked={cardFile}
            onChange={setCardFile}
          />
        )}
        {state === null && want === 'on' && (
          <p className="device-note">{t('devices.forget.cardFileStays')}</p>
        )}
        {kept > 0 && (
          <p className="device-note">
            {counted(t, 'devices.forget.kept', kept, locale, {
              name: device.nickname,
            })}{' '}
            {t('devices.forget.keptWhere')}
          </p>
        )}
        <AlertDialogFooter>
          <AlertDialogCancel>{t('devices.form.cancel')}</AlertDialogCancel>
          <AlertDialogAction
            variant="destructive"
            onClick={() =>
              void useDevicesStore
                .getState()
                .forget(device.id, there && cardFile)
                .then((ok) => (ok ? onForgotten() : onClose()))
            }
          >
            {t('devices.forget.confirm')}
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
