import { useContext, useEffect, useRef, useState, type JSX } from 'react';

import { Alert } from '@/components/ui/alert';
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
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { errorKey } from '@/ipc/errors';
import type { CardFileAction, DeviceCard } from '@/ipc/types';
import { formatDecimalSize, formatRelative } from '@/lib/format';
import { useDevicesStore } from '@/stores/devicesStore';

/** The three go through the same door: the card must be a sure one. */
type Writes = Exclude<CardFileAction, 'off'>;

/** What the buttons do. One that writes on a card known by an answer asks
 * first which card it is (devices spec V46). */
function useActions(device: DeviceCard) {
  const [waiting, setWaiting] = useState<Writes | null>(null);
  const store = useDevicesStore.getState;
  const send = (action: CardFileAction) =>
    void store().cardFile(device.id, action);
  return {
    waiting,
    send,
    write: (action: Writes) =>
      device.answered ? setWaiting(action) : send(action),
    async confirm() {
      const action = waiting!;
      setWaiting(null);
      if (await store().answer(device.id, 'confirm')) send(action);
    },
    cancel: () => setWaiting(null),
  };
}

function ConfirmCard({
  device: d,
  onYes,
  onNo,
}: {
  device: DeviceCard;
  onYes(): void;
  onNo(): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const { examples } = d.card_file;
  const ref = useRef<HTMLDivElement>(null);
  // It takes the place of the button that was pressed.
  useEffect(() => ref.current?.focus(), []);
  return (
    <div
      ref={ref}
      role="group"
      tabIndex={-1}
      aria-label={t('devices.cardFile.confirm', { name: d.nickname })}
      className="device-question outline-none"
    >
      <p className="font-semibold">
        {t('devices.cardFile.confirm', { name: d.nickname })}
      </p>
      {d.total !== null && examples.length > 0 && (
        <p>
          {t('devices.cardFile.confirmFacts', {
            size: formatDecimalSize(d.total, locale),
            games: new Intl.ListFormat(locale).format(examples),
          })}
        </p>
      )}
      <div className="device-question__answers">
        <Button size="sm" onClick={onYes}>
          {t('devices.cardFile.confirmYes')}
        </Button>
        <Button size="sm" onClick={onNo}>
          {t('devices.cardFile.no')}
        </Button>
      </div>
    </div>
  );
}

/** What the card's own file needs of the user, in the device's screen:
 * whether to keep one, that it is gone, or why it was not updated. */
export function CardFileNotice({
  device: d,
  reading,
}: {
  device: DeviceCard;
  reading: boolean;
}): JSX.Element | null {
  const t = useT();
  const { waiting, send, write, confirm, cancel } = useActions(d);
  const { want, state, problem } = d.card_file;
  if (state === null || d.question) return null;
  if (waiting)
    return (
      <ConfirmCard device={d} onYes={() => void confirm()} onNo={cancel} />
    );
  // One that is wanted and not there: its first read was cut short.
  const unwritten = want === 'on' && state === 'absent' && !reading && !problem;
  const offered =
    (want === 'ask' || unwritten) &&
    d.last_read_at !== null &&
    state !== 'newer' &&
    state !== 'foreign';
  const gone = want === 'on' && state === 'gone';
  if (offered || gone)
    return (
      <div role="status" className="device-ask">
        <p>{t(gone ? 'devices.cardFile.gone' : 'devices.cardFile.offer')}</p>
        <Button size="sm" disabled={reading} onClick={() => write('create')}>
          {t(gone ? 'devices.cardFile.createAgain' : 'devices.cardFile.create')}
        </Button>
        <Button size="sm" variant="ghost" onClick={() => send('off')}>
          {t(gone ? 'devices.cardFile.off' : 'devices.cardFile.no')}
        </Button>
      </div>
    );
  if (want === 'on' && problem !== null)
    return (
      <Alert variant="warning">
        {t(`devices.cardFile.problem.${problem}`)}
      </Alert>
    );
  return null;
}

/** «Ficha de la tarjeta»: what it is, how it is, and the way to delete it. */
export function CardFilePanel({
  device: d,
  reading,
  onClose,
}: {
  device: DeviceCard;
  reading: boolean;
  onClose(): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const onCloseAutoFocus = useReturnFocus();
  const error = useDevicesStore((s) => s.error);
  const { waiting, send, write, confirm, cancel } = useActions(d);
  const { want, state, problem, written_at, bytes } = d.card_file;
  const there = state === 'ok' || state === 'damaged';
  const none = state === 'absent' || state === 'gone';
  const updated =
    written_at !== null && bytes
      ? t('devices.cardFile.updated', {
          when: formatRelative(written_at * 1000, locale),
          size: formatDecimalSize(bytes, locale),
        })
      : null;

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (open) return;
        useDevicesStore.getState().clearError();
        onClose();
      }}
    >
      <DialogContent
        onCloseAutoFocus={onCloseAutoFocus}
        aria-describedby={undefined}
      >
        <DialogHeader>
          <DialogTitle className="pr-8">
            {t('devices.cardFile.title')}
          </DialogTitle>
        </DialogHeader>
        <DialogBody className="device-form pb-1">
          <p role="status" className="m-0">
            {state === null
              ? t('devices.cardFile.offline', { name: d.nickname })
              : state === 'ok'
                ? updated
                : t(`devices.cardFile.${state}`)}
            {there && want === 'off' && ` ${t('devices.cardFile.stays')}`}
          </p>
          {want === 'on' && problem !== null && (
            <Alert variant="warning">
              {t(`devices.cardFile.problem.${problem}`)}
            </Alert>
          )}
          {state !== 'newer' && state !== 'foreign' && (
            <p className="device-note">{t('devices.cardFile.about')}</p>
          )}
          {waiting ? (
            <ConfirmCard
              device={d}
              onYes={() => void confirm()}
              onNo={cancel}
            />
          ) : (
            (there || none) && (
              <div className="flex flex-wrap items-center gap-2">
                <Button
                  disabled={reading}
                  onClick={() =>
                    write(there && want === 'on' ? 'update' : 'create')
                  }
                >
                  {t(
                    there && want === 'on'
                      ? 'devices.cardFile.update'
                      : state === 'gone'
                        ? 'devices.cardFile.createAgain'
                        : 'devices.cardFile.create',
                  )}
                </Button>
                {there && (
                  <Button
                    variant="outline"
                    disabled={reading}
                    onClick={() => write('delete')}
                  >
                    {t('devices.cardFile.delete')}
                  </Button>
                )}
              </div>
            )
          )}
          {error && (
            <Alert variant="danger">
              {t(errorKey(error.code), { detail: error.detail ?? '' })}
            </Alert>
          )}
        </DialogBody>
        <DialogFooter>
          {want === 'on' && (
            <Button
              variant="ghost"
              className="mr-auto"
              onClick={() => send('off')}
            >
              {t('devices.cardFile.offHere')}
            </Button>
          )}
          <Button onClick={onClose}>{t('devices.cardFile.close')}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
