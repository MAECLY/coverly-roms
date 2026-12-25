import { useEffect, useState, type JSX } from 'react';

import { CollectionGlyph } from '@/components/library/collections/CollectionGlyph';
import { Alert } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { useReturnFocus } from '@/components/ui/useReturnFocus';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import type { CollectionView } from '@/ipc/collectionTypes';
import { errorKey, toBackendError, type BackendError } from '@/ipc/errors';
import { collectionName } from '@/lib/deviceChoice';
import { useDeviceAnswersStore } from '@/stores/deviceAnswersStore';

/** Which collections a device follows (devices spec V21): their games go by
 * themselves. The hidden ones are not offered. */
export function FollowDialog({
  name,
  followed,
  onClose,
}: {
  name: string;
  followed: readonly string[];
  onClose(): void;
}): JSX.Element {
  const t = useT();
  const say = (key: string, vars = {}) => t(`devices.goes.follow.${key}`, vars);
  const onCloseAutoFocus = useReturnFocus();
  const [all, setAll] = useState<CollectionView[] | null>(null);
  const [on, setOn] = useState<ReadonlySet<string>>(() => new Set(followed));
  const [error, setError] = useState<BackendError | null>(null);
  const saving = useDeviceAnswersStore((s) => s.saving);

  useEffect(() => {
    let live = true;
    getBackend()
      .then((b) => b.libraryCollections())
      .then(
        (v) =>
          live &&
          setAll(v.collections.filter((c) => c.system_key !== 'hidden')),
        (e: unknown) => live && setError(toBackendError(e)),
      );
    return () => {
      live = false;
    };
  }, []);

  const toggle = (id: string) =>
    setOn((was) => {
      const next = new Set(was);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  async function save() {
    // In their own order, and without the ones that are gone.
    const ids = (all ?? []).map((c) => c.id).filter((id) => on.has(id));
    if (await useDeviceAnswersStore.getState().follow(ids)) onClose();
    else setError(useDeviceAnswersStore.getState().error);
  }

  return (
    <Dialog open onOpenChange={(open) => !open && !saving && onClose()}>
      <DialogContent size="md" onCloseAutoFocus={onCloseAutoFocus}>
        <DialogHeader>
          <DialogTitle className="pr-8">{say('title', { name })}</DialogTitle>
          <DialogDescription>{say('hint', { name })}</DialogDescription>
        </DialogHeader>
        <DialogBody>
          {all?.length === 0 && <p className="device-note">{say('nothing')}</p>}
          <ul className="goes__collections">
            {all?.map((c) => {
              const label = collectionName(t, {
                name: c.name,
                system_key: c.system_key ?? null,
              });
              return (
                <li key={c.id}>
                  <label>
                    <Checkbox
                      aria-label={label}
                      checked={on.has(c.id)}
                      onCheckedChange={() => toggle(c.id)}
                    />
                    <CollectionGlyph collection={c} />
                    <span className="truncate">{label}</span>
                  </label>
                </li>
              );
            })}
          </ul>
          {error && (
            <Alert variant="danger">
              {t(errorKey(error.code), { detail: error.detail ?? '' })}
            </Alert>
          )}
        </DialogBody>
        <DialogFooter>
          <Button disabled={saving} onClick={onClose}>
            {t('devices.form.cancel')}
          </Button>
          <Button
            variant="primary"
            loading={saving}
            disabled={saving || all === null}
            onClick={() => void save()}
          >
            {t('devices.settings.save')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
