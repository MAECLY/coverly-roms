import { useContext, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type { DeviceCard, DeviceRow, DeviceRowSide } from '@/ipc/types';
import { bringNotes, bringOf, collectionName } from '@/lib/deviceChoice';
import { cutWhere } from '@/lib/deviceStatus';
import { formatOf } from '@/lib/devices';
import { formatDate, formatDecimalSize } from '@/lib/format';
import { useDevicesStore } from '@/stores/devicesStore';

/** The opened row: what each side has, how it is known, and what can be
 * done about it. */
export function CompareDetail({
  row,
  device,
  onSplit,
  onPair,
}: {
  row: DeviceRow;
  device: DeviceCard;
  onSplit(): void;
  onPair(): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const name = device.nickname;
  const size = (n: number) => formatDecimalSize(n, locale);
  const { library: lib, device: own } = row;
  const followed = useDevicesStore((s) => s.rows?.followed) ?? [];

  const notes: string[] = [];
  if (row.status === 'incomplete') {
    const where = t(cutWhere(row), { name });
    const [cut, other] = lib?.incomplete ? [lib, own] : [own, lib];
    notes.push(
      cut && other && !other.incomplete && cut.bytes < other.bytes
        ? t('devices.detail.cut', {
            where,
            has: size(cut.bytes),
            other: size(other.bytes),
          })
        : t('devices.detail.cutAlone', { where }),
    );
  } else if (row.status === 'same' && row.from_card)
    notes.push(t('devices.detail.fromCard'));
  else if (row.status === 'same') {
    if (row.proof === 'full' && !row.whole)
      notes.push(t('devices.detail.identical'));
    if (row.proof === 'prefix') notes.push(t('devices.detail.start'));
    if (row.proof === 'declared') notes.push(t('devices.detail.declared'));
    if (row.proof === 'title') notes.push(t('devices.detail.title'));
  } else if (row.status === 'unsure') notes.push(t('devices.detail.unsure'));
  else if (row.status === 'unchecked') {
    const { unread_library, unread_device } = row;
    if (!own && unread_device !== null)
      notes.push(
        t('devices.detail.mayBeDevice', { name, file: unread_device }),
      );
    else if (!lib && unread_library !== null)
      notes.push(t('devices.detail.mayBeLibrary', { file: unread_library }));
    else if (unread_library !== null || unread_device !== null)
      notes.push(
        t('devices.detail.unread', {
          files: new Intl.ListFormat(locale).format(
            [unread_library, unread_device].filter((f) => f !== null),
          ),
        }),
      );
    else notes.push(t('devices.detail.unchecked'));
  }
  if (row.by_user)
    notes.push(t(`devices.detail.${lib ? 'byUser' : 'splitByUser'}`));
  if (row.odd_sheet) notes.push(t('devices.detail.oddSheet'));
  if (row.library_offline) notes.push(t('devices.detail.libraryOffline'));
  if (row.also_on.length > 0)
    notes.push(
      t('devices.detail.alsoOn', {
        names: new Intl.ListFormat(locale).format(row.also_on),
      }),
    );
  if (own && row.read_at !== null)
    notes.push(
      t('devices.detail.readOn', { date: formatDate(row.read_at, locale) }),
    );

  if (row.will === 'decide') {
    const known =
      row.status === 'other-version' || row.status === 'other-format';
    const why = !own ? 'broken' : known ? 'decide' : 'incomplete';
    notes.push(t(`devices.choice.detail.${why}`, { name }));
  }
  if (row.will === 'copy' && row.status === 'unchecked')
    notes.push(t('devices.choice.detail.maybe', { name }));
  if (row.alone) notes.push(t('devices.choice.detail.alone'));
  if (row.instead !== null)
    notes.push(
      t('devices.choice.detail.instead', { name, title: row.instead }),
    );
  const by = followed.find((c) => c.id === row.collection);
  if (by)
    notes.push(
      t('devices.choice.detail.collection', { name: collectionName(t, by) }),
    );
  if (row.goes === 'refused') notes.push(t('devices.choice.detail.refused'));
  if (row.missing.length > 0)
    notes.push(
      t('devices.choice.detail.missing', {
        name,
        files: new Intl.ListFormat(locale).format(
          row.missing.map((m) =>
            t('devices.choice.detail.file', {
              file: m.rel.split('/').at(-1)!,
              size: size(m.bytes),
            }),
          ),
        ),
      }),
    );

  notes.push(
    ...bringNotes(t, { stays: bringOf([row]).stays, all_updates: 0 }, locale),
  );
  if (row.all_updates) notes.push(t('devices.choice.detail.allUpdates'));

  /** Reading it whole says more than what is known. */
  const checkable =
    own !== null &&
    (row.proof !== 'full' || row.from_card) &&
    !row.library_offline;
  const connected = device.state === 'connected';

  const line = (label: string, side: DeviceRowSide | null) => (
    <>
      <dt>{label}</dt>
      {side ? (
        <dd>
          <span className="device-detail__path" title={side.rel_path}>
            {side.rel_path}
          </span>
          <span className="text-cr-text-secondary">
            {formatOf(t, side, locale)}, {size(side.bytes)}
          </span>
        </dd>
      ) : (
        <dd className="text-cr-text-secondary">{t('devices.table.absent')}</dd>
      )}
    </>
  );
  return (
    <div className="device-detail">
      <dl>
        {line(t('devices.table.library'), lib)}
        {line(t('devices.table.device', { name }), own)}
      </dl>
      {notes.length > 0 && <p>{notes.join(' ')}</p>}
      {own && (
        <div className="flex flex-wrap items-center gap-2">
          {checkable &&
            (connected ? (
              <Button
                size="sm"
                onClick={() =>
                  void useDevicesStore.getState().check(device.id, own.id)
                }
              >
                {t('devices.detail.check')}
              </Button>
            ) : (
              device.state === 'offline' && (
                <span className="text-cr-text-secondary">
                  {t('devices.detail.checkConnect', { name })}
                </span>
              )
            ))}
          {lib ? (
            <Button size="sm" variant="ghost" onClick={onSplit}>
              {t('devices.detail.split')}
            </Button>
          ) : (
            <Button size="sm" variant="ghost" onClick={onPair}>
              {t('devices.detail.pair')}
            </Button>
          )}
        </div>
      )}
    </div>
  );
}
