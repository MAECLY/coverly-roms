import { useContext, useId, useState, type JSX } from 'react';

import { Alert } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group';
import { LocaleContext } from '@/i18n/core';
import { useReturnFocus } from '@/components/ui/useReturnFocus';
import { useT } from '@/i18n/useT';
import { errorKey } from '@/ipc/errors';
import type { ReclaimItem, StorageView } from '@/ipc/types';
import { formatDecimalSize } from '@/lib/format';
import { counted, nameList } from '@/lib/storage';
import { useQuarantineName } from '@/stores/settingsStore';
import { useStorageJobStore } from '@/stores/storageJobStore';

const lastName = (path: string) => path.split('/').pop() ?? path;

/** Reviews old updates or demos before they are set aside (S28, S29).
 * Says when the space comes back: neither place frees it by itself. */
export function ReclaimDialog({
  kind,
  items,
  view,
  onClose,
}: {
  kind: ReclaimItem['kind'];
  items: readonly ReclaimItem[];
  view: StorageView;
  onClose(): void;
}): JSX.Element {
  const t = useT();
  const onCloseAutoFocus = useReturnFocus();
  const locale = useContext(LocaleContext);
  const id = useId();
  const folder = useQuarantineName();
  const error = useStorageJobStore((s) => s.error);
  const [picked, setPicked] = useState<ReadonlySet<string>>(new Set());
  const [sending, setSending] = useState(false);

  const demo = kind === 'demo';
  const size = (n: number) => formatDecimalSize(n, locale);
  const label = new Map(view.locations.map((l) => [l.root.id, l.label]));
  const several = view.locations.length > 1;
  const noTrash = [...new Set(items.map((i) => i.root_id))].filter((r) =>
    view.without_trash?.includes(r),
  );
  const [to, setTo] = useState<'trash' | 'folder'>(
    noTrash.length > 0 ? 'folder' : 'trash',
  );
  const trash = to === 'trash';
  // A licence never leaves its game: a demo with one inside stays.
  const free = items.filter((i) => i.licences.length === 0);
  const chosen = free.filter((i) => picked.has(i.id));
  const toggle = (ids: readonly string[], on: boolean) => {
    const next = new Set(picked);
    for (const i of ids) {
      if (on) next.add(i);
      else next.delete(i);
    }
    setPicked(next);
  };

  async function apply() {
    setSending(true);
    const ok = await useStorageJobStore.getState().reclaim(
      chosen.map((i) => i.id),
      trash,
    );
    setSending(false);
    if (ok) onClose();
  }

  const places = [
    {
      value: 'trash',
      text: t('storage.free.trash'),
      note:
        noTrash.length > 0
          ? t('storage.free.noTrash', {
              names: nameList(
                noTrash.map((r) => label.get(r) ?? r),
                locale,
              ),
            })
          : t('storage.free.trashNote'),
      disabled: noTrash.length > 0,
    },
    {
      value: 'folder',
      text: t('storage.free.keep', { folder }),
      note: t('storage.free.keepNote'),
      disabled: false,
    },
  ];

  return (
    <Dialog open onOpenChange={(open) => !open && !sending && onClose()}>
      <DialogContent
        onCloseAutoFocus={onCloseAutoFocus}
        size="lg"
        aria-describedby={`${id}-body`}
        hideClose={sending}
      >
        <DialogHeader>
          <DialogTitle className="pr-8">
            {t(demo ? 'storage.free.demos' : 'storage.free.updates')}
          </DialogTitle>
        </DialogHeader>
        <DialogBody className="grid gap-4 text-ui">
          <p id={`${id}-body`} className="m-0">
            {t(demo ? 'storage.free.demosBody' : 'storage.free.updatesBody')}
          </p>
          <div className="grid">
            <label className="reclaim-row reclaim-row--all">
              <Checkbox
                checked={
                  free.length > 0 && chosen.length === free.length
                    ? true
                    : chosen.length > 0
                      ? 'indeterminate'
                      : false
                }
                disabled={sending || free.length === 0}
                onCheckedChange={(on) =>
                  toggle(
                    free.map((i) => i.id),
                    on === true,
                  )
                }
              />
              <span>{t('storage.free.all')}</span>
            </label>
            <ul className="reclaim-list">
              {items.map((i) => (
                <li key={i.id} className="reclaim-row">
                  <Checkbox
                    id={`${id}-${i.id}`}
                    checked={picked.has(i.id)}
                    disabled={sending || i.licences.length > 0}
                    onCheckedChange={(on) => toggle([i.id], on === true)}
                  />
                  <label htmlFor={`${id}-${i.id}`} className="min-w-0">
                    <span className="block break-words">
                      {i.files.length > 0 && !demo
                        ? lastName(i.files[0]!)
                        : i.title}
                    </span>
                    <span className="block break-words text-caption text-cr-text-secondary">
                      {t('storage.free.keeps', { name: lastName(i.kept) })}
                    </span>
                    {i.licences.length > 0 && (
                      <span className="block break-words text-caption text-cr-text-secondary">
                        {t('storage.free.licence', {
                          name: lastName(i.licences[0]!),
                        })}
                      </span>
                    )}
                    {i.bytes === 0 && (
                      <span className="block text-caption text-cr-text-secondary">
                        {t('storage.free.linked')}
                      </span>
                    )}
                  </label>
                  {several && (
                    <span className="truncate text-cr-text-secondary">
                      {label.get(i.root_id)}
                    </span>
                  )}
                  <span className="reclaim-row__size">{size(i.bytes)}</span>
                </li>
              ))}
            </ul>
          </div>
          <div className="grid gap-2">
            <span id={`${id}-where`} className="font-semibold">
              {t('storage.free.where')}
            </span>
            <RadioGroup
              aria-labelledby={`${id}-where`}
              value={to}
              disabled={sending}
              onValueChange={(v) => setTo(v as 'trash' | 'folder')}
              className="grid gap-2"
            >
              {places.map((p) => (
                <div key={p.value} className="flex items-start gap-2.5">
                  <RadioGroupItem
                    id={`${id}-${p.value}`}
                    value={p.value}
                    disabled={p.disabled}
                    aria-describedby={`${id}-${p.value}-note`}
                    className="mt-0.5"
                  />
                  <div>
                    <label
                      htmlFor={`${id}-${p.value}`}
                      className={p.disabled ? 'text-cr-text-disabled' : ''}
                    >
                      {p.text}
                    </label>
                    <p
                      id={`${id}-${p.value}-note`}
                      className="m-0 text-caption text-cr-text-secondary"
                    >
                      {p.note}
                    </p>
                  </div>
                </div>
              ))}
            </RadioGroup>
            {trash && items.some((i) => i.folder) && (
              <p className="m-0">{t('storage.free.folders', { folder })}</p>
            )}
          </div>
          {error && (
            <Alert variant="danger">
              {t(errorKey(error.code), { detail: error.detail ?? '' })}
            </Alert>
          )}
        </DialogBody>
        <DialogFooter>
          <p className="m-0 mr-auto text-ui tabular-nums text-cr-text-secondary">
            {chosen.length === 0
              ? t('storage.free.pickedNone')
              : counted(t, 'storage.free.picked', chosen.length, locale, {
                  size: size(chosen.reduce((n, i) => n + i.bytes, 0)),
                })}
            <span className="block text-caption">
              {t('storage.free.undoNote')}
            </span>
          </p>
          <Button disabled={sending} onClick={onClose}>
            {t('storage.free.cancel')}
          </Button>
          <Button
            variant="primary"
            disabled={sending || chosen.length === 0}
            onClick={() => void apply()}
          >
            {t(trash ? 'storage.free.applyTrash' : 'storage.free.applyKeep')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
