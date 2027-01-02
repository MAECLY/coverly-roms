import {
  useContext,
  useDeferredValue,
  useEffect,
  useId,
  useState,
  type JSX,
} from 'react';

import { SystemLabel } from '@/components/system/SystemLabel';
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
import { Input } from '@/components/ui/input';
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group';
import { useReturnFocus } from '@/components/ui/useReturnFocus';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey } from '@/ipc/errors';
import type { DeviceRow } from '@/ipc/types';
import { formatDecimalSize } from '@/lib/format';
import { useDevicesStore } from '@/stores/devicesStore';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

/** The most games offered: with more, the words find it. */
const SHOWN = 50;

/** «Son el mismo juego que…»: which one of the library, among those of its
 * system that the device does not have. */
export function PairDialog({
  deviceId,
  row,
  onClose,
}: {
  deviceId: string;
  /** Of a game that is only on the device. */
  row: DeviceRow;
  onClose(): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const id = useId();
  const onCloseAutoFocus = useReturnFocus();
  const names = useMyLibraryStore((s) => s.systemNames);
  const error = useDevicesStore((s) => s.rowsError);
  const [text, setText] = useState('');
  const [found, setFound] = useState<readonly DeviceRow[] | null>(null);
  const [chosen, setChosen] = useState('');
  const [saving, setSaving] = useState(false);
  const words = useDeferredValue(text);
  const system = row.system_id;

  useEffect(() => {
    let live = true;
    void getBackend()
      .then((b) =>
        b.deviceComparison(deviceId, {
          status: null,
          todo: null,
          chosen: false,
          there: false,
          system,
          text: words,
          by_size: false,
          offset: 0,
          limit: 500,
        }),
      )
      .then(
        (r) =>
          live &&
          setFound(
            r.rows.filter((x) => x.library && !x.device).slice(0, SHOWN),
          ),
        () => live && setFound([]),
      );
    return () => {
      live = false;
    };
  }, [deviceId, system, words]);

  const picked = found?.some((r) => r.library?.id === chosen) ? chosen : '';
  return (
    <Dialog open onOpenChange={(open) => !open && !saving && onClose()}>
      <DialogContent
        onCloseAutoFocus={onCloseAutoFocus}
        aria-describedby={undefined}
      >
        <DialogHeader>
          <DialogTitle className="pr-8">
            {t('devices.pair.title', { title: row.device?.title ?? '' })}
          </DialogTitle>
        </DialogHeader>
        <DialogBody className="grid gap-3 text-ui">
          <SystemLabel systemId={system} name={names[system] ?? system} />
          <Input
            type="search"
            aria-label={t('devices.pair.search')}
            placeholder={t('devices.pair.search')}
            value={text}
            onChange={(e) => setText(e.target.value)}
          />
          {found?.length === 0 && (
            <p role="status" className="m-0 text-cr-text-secondary">
              {t('devices.pair.none')}
            </p>
          )}
          {found && found.length > 0 && (
            <RadioGroup
              aria-label={t('devices.pair.games')}
              className="max-h-72 gap-0 overflow-auto"
              value={picked}
              onValueChange={setChosen}
            >
              {found.map(({ library: g }) => (
                <label
                  key={g!.id}
                  htmlFor={`${id}-${g!.id}`}
                  className="storage-target"
                >
                  <RadioGroupItem id={`${id}-${g!.id}`} value={g!.id} />
                  <span className="truncate" title={g!.rel_path}>
                    {g!.title}
                  </span>
                  <span className="storage-target__note">
                    {formatDecimalSize(g!.bytes, locale)}
                  </span>
                </label>
              ))}
            </RadioGroup>
          )}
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
            disabled={saving || picked === ''}
            onClick={() => {
              setSaving(true);
              void useDevicesStore
                .getState()
                .pair(row.device!.id, picked)
                .then((ok) => (ok ? onClose() : setSaving(false)));
            }}
          >
            {t('devices.pair.submit')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
