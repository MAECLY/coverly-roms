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
import { useReturnFocus } from '@/components/ui/useReturnFocus';
import { useT } from '@/i18n/useT';
import { counted } from '@/lib/storage';

export interface RemovedLocation {
  id: string;
  name: string;
  games: number;
  offline: boolean;
  /** Collections with games of it; null when it could not be read. */
  collections: number | null;
}

/**
 * «Quitar ubicación» (S26), the same from Inicio and from
 * «Almacenamiento»: the files stay; what the library knows of its games
 * does not, so it says what and how many before it goes.
 */
export function RemoveLocationDialog({
  location,
  onConfirm,
  onClose,
}: {
  location: RemovedLocation;
  onConfirm(id: string): void;
  onClose(): void;
}): JSX.Element {
  const t = useT();
  const onCloseAutoFocus = useReturnFocus();
  const locale = useContext(LocaleContext);
  const { collections } = location;
  return (
    <AlertDialog open onOpenChange={(open) => !open && onClose()}>
      <AlertDialogContent onCloseAutoFocus={onCloseAutoFocus}>
        <AlertDialogHeader>
          <AlertDialogTitle>
            {t('storage.removeDialog.title', { name: location.name })}
          </AlertDialogTitle>
          <AlertDialogDescription>
            {t('storage.removeDialog.files')}
          </AlertDialogDescription>
        </AlertDialogHeader>
        <div className="grid gap-2 text-ui">
          {/* Known or not how many: a game that is missing has its notes. */}
          <p className="m-0">
            {location.games > 0
              ? t('storage.removeDialog.forget', {
                  games: counted(t, 'storage.nGames', location.games, locale),
                })
              : t('storage.removeDialog.forgetAll')}
          </p>
          {collections !== 0 && (
            <p className="m-0">
              {collections === null
                ? t('collections.removeLocationUnknown')
                : collections === 1
                  ? t('collections.removeLocationOne')
                  : t('collections.removeLocation', { count: collections })}
            </p>
          )}
          <p className="m-0">{t('storage.removeDialog.final')}</p>
        </div>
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
      </AlertDialogContent>
    </AlertDialog>
  );
}
