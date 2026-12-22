import type { JSX } from 'react';

import { folderName } from '@/components/start/home';
import { Button } from '@/components/ui/button';
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { useReturnFocus } from '@/components/ui/useReturnFocus';
import { useT } from '@/i18n/useT';

/**
 * A folder on a disk that already has a location (S22): not a second
 * location, but its games can be imported into the one there is. When
 * that one cannot be found, it may be this folder under another name.
 */
export function DiskTakenDialog({
  name,
  location,
  folder,
  onImport,
  onUpdatePath,
  onClose,
}: {
  /** The location's label. */
  name: string;
  /** Where it is. */
  location: string;
  /** The folder that was picked. */
  folder: string;
  /** Null: the location cannot be written now. */
  onImport: (() => void) | null;
  /** Null: the location is where it should be. */
  onUpdatePath: (() => void) | null;
  onClose(): void;
}): JSX.Element {
  const t = useT();
  const onCloseAutoFocus = useReturnFocus();
  const of = { name, folder: folderName(folder) };
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent
        onCloseAutoFocus={onCloseAutoFocus}
        aria-describedby={undefined}
      >
        <DialogHeader>
          <DialogTitle className="pr-8">{t('storage.taken.title')}</DialogTitle>
        </DialogHeader>
        <DialogBody className="grid gap-2 text-ui">
          <p className="m-0">{t('storage.taken.body', of)}</p>
          <p className="m-0 break-all font-mono text-caption text-cr-text-secondary">
            {location}
          </p>
          <p className="m-0 mt-2">
            {t(
              onImport
                ? 'storage.taken.import'
                : onUpdatePath
                  ? 'storage.taken.missing'
                  : 'storage.taken.readOnly',
              of,
            )}
          </p>
        </DialogBody>
        <DialogFooter>
          <Button onClick={onClose}>{t('storage.taken.cancel')}</Button>
          {(onImport ?? onUpdatePath) && (
            <Button
              variant="primary"
              onClick={() => (onImport ?? onUpdatePath)?.()}
            >
              {onImport ? t('storage.taken.go', of) : t('storage.taken.update')}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
