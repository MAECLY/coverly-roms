import { useContext, type JSX } from 'react';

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
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { counted } from '@/lib/storage';

export interface RemovedLocation {
  id: string;
  name: string;
  games: number;
  offline: boolean;
}

/**
 * «Quitar ubicación» (S26): the files stay; what the library knows of its
 * games does not, so it says what and how many before it goes.
 */
export function RemoveLocationDialog({
  location,
  onConfirm,
  onClose,
}: {
  location: RemovedLocation | null;
  onConfirm(id: string): void;
  onClose(): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  return (
    <AlertDialog
      open={location !== null}
      onOpenChange={(open) => !open && onClose()}
    >
      <AlertDialogContent>
        {location && (
          <>
            <AlertDialogHeader>
              <AlertDialogTitle>
                {t('storage.removeDialog.title', { name: location.name })}
              </AlertDialogTitle>
              <AlertDialogDescription>
                {t('storage.removeDialog.files')}
              </AlertDialogDescription>
            </AlertDialogHeader>
            {location.games > 0 && (
              <p className="m-0 text-ui">
                {t('storage.removeDialog.forget', {
                  games: counted(t, 'storage.nGames', location.games, locale),
                })}
              </p>
            )}
            {location.offline && (
              <p className="m-0 text-ui">{t('storage.removeDialog.offline')}</p>
            )}
            <AlertDialogFooter>
              <AlertDialogCancel>
                {t('storage.removeDialog.cancel')}
              </AlertDialogCancel>
              <AlertDialogAction
                variant="destructive"
                onClick={() => onConfirm(location.id)}
              >
                {t('storage.removeDialog.confirm')}
              </AlertDialogAction>
            </AlertDialogFooter>
          </>
        )}
      </AlertDialogContent>
    </AlertDialog>
  );
}
