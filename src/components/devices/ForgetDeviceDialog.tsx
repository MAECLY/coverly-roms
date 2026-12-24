import type { JSX } from 'react';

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
import { useReturnFocus } from '@/components/ui/useReturnFocus';
import { useT } from '@/i18n/useT';
import type { DeviceCard } from '@/ipc/types';
import { useDevicesStore } from '@/stores/devicesStore';

/** «Olvidar» (devices spec V44): Coverly's rows go, no file does. */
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
  const onCloseAutoFocus = useReturnFocus();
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
        <AlertDialogFooter>
          <AlertDialogCancel>{t('devices.form.cancel')}</AlertDialogCancel>
          <AlertDialogAction
            variant="destructive"
            onClick={() =>
              void useDevicesStore
                .getState()
                .forget(device.id)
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
