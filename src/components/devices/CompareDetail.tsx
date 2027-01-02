import { useContext, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import type {
  DeviceCard,
  DeviceDecision,
  DeviceRow,
  DeviceRowSide,
} from '@/ipc/types';
import { bringNotes, bringOf, collectionName } from '@/lib/deviceChoice';
import { cutWhere, isAnother } from '@/lib/deviceStatus';
import { formatOf } from '@/lib/devices';
import { formatDate, formatDecimalSize } from '@/lib/format';
import { useDeviceCopyStore } from '@/stores/deviceCopyStore';
import { onlyGame, useDevicesStore } from '@/stores/devicesStore';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

/** The opened row: what each side has, how it is known, and what can be
 * done about it. */
export function CompareDetail({
  row,
  device,
  onSplit,
  onPair,
  onDone,
  canWrite = false,
  choosing = false,
}: {
  row: DeviceRow;
  device: DeviceCard;
  /** The card is there, and nothing else is going on with it. */
  canWrite?: boolean;
  /** The ones to remove are being chosen: nothing else is done here. */
  choosing?: boolean;
  onSplit(): void;
  onPair(): void;
  /** Something was said of it, and its buttons may go. */
  onDone(): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const name = device.nickname;
  const size = (n: number) => formatDecimalSize(n, locale);
  const { library: lib, device: own } = row;
  const followed = useDevicesStore((s) => s.rows?.followed) ?? [];

  const system = useMyLibraryStore(
    (s) => s.systemNames[row.system_id] ?? row.system_id,
  );

  const taking = useDevicesStore((s) => s.taking);
  /** The buttons go when it is done: the keys stay in the table. */
  const decide = (decision: DeviceDecision) => {
    onDone();
    void useDevicesStore.getState().decide(decision, onlyGame(lib!.id));
  };
  const take = (on: boolean) => {
    onDone();
    void useDevicesStore.getState().take(on, onlyGame(lib!.id));
  };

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
  else if (row.status === 'changed')
    notes.push(
      t(`devices.detail.${row.changed_both ? 'changedBoth' : 'changed'}`, {
        name,
      }),
    );
  else if (row.was_in_library) notes.push(t('devices.detail.wasInLibrary'));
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

  /** What is there is another one, and nothing of this one. */
  const otherThere =
    row.will === 'decide' && !own && !lib?.incomplete && row.instead !== null;
  if (row.will === 'decide') {
    const known = isAnother(row);
    const why =
      !own && lib?.incomplete
        ? 'broken'
        : otherThere
          ? 'otherThere'
          : known
            ? 'decide'
            : 'incomplete';
    notes.push(
      t(`devices.choice.detail.${why}`, { name, title: row.instead ?? '' }),
    );
    if (row.both !== null && row.both !== 'yes' && row.both !== why)
      notes.push(t(`devices.choice.detail.both.${row.both}`));
    if (row.both !== null && own && !known)
      notes.push(t('devices.choice.detail.noChange'));
  }
  if (row.will === 'held')
    notes.push(
      t('devices.choice.detail.held', {
        name,
        date: formatDate(row.held_since!, locale),
      }),
    );
  if (row.will === 'copy' && row.status === 'unchecked')
    notes.push(t('devices.choice.detail.maybe', { name }));
  if (row.alone) notes.push(t('devices.choice.detail.alone'));
  if (row.instead !== null && !otherThere)
    notes.push(
      t(
        `devices.choice.detail.${row.held_since === null ? 'instead' : 'heldOther'}`,
        { name, title: row.instead },
      ),
    );
  if (row.for_ra !== null)
    notes.push(t('devices.choice.detail.forRa', { title: row.for_ra }));
  const by = followed.find((c) => c.id === row.collection);
  if (by)
    notes.push(
      t('devices.choice.detail.collection', { name: collectionName(t, by) }),
    );
  if (row.goes === 'refused') notes.push(t('devices.choice.detail.refused'));
  if (row.goes === 'system-no')
    notes.push(t('devices.choice.detail.systemNo', { system }));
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
  /** It can come: it is not there, or it is another one. */
  const bringable =
    own !== null &&
    (row.status === 'only-device' ||
      row.status === 'other-version' ||
      row.status === 'changed' ||
      (row.status === 'incomplete' && own.incomplete));
  /** It is another version of the one of the library, and can be that one. */
  const replaceable =
    own !== null &&
    lib !== null &&
    !lib.incomplete &&
    !row.library_offline &&
    isAnother(row);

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
      {!choosing && lib && (row.both !== null || row.will === 'held') && (
        <div className="flex flex-wrap items-center gap-2">
          {row.will === 'held' ? (
            <>
              <Button size="sm" disabled={taking} onClick={() => take(true)}>
                {t('devices.choice.again')}
              </Button>
              <Button size="sm" disabled={taking} onClick={() => take(false)}>
                {t('devices.choice.stopHeld')}
              </Button>
            </>
          ) : (
            <>
              <Button
                size="sm"
                disabled={taking}
                onClick={() => decide('keep-theirs')}
              >
                {t('devices.choice.keepTheirs')}
              </Button>
              {row.both === 'yes' && (
                <Button
                  size="sm"
                  disabled={taking}
                  onClick={() => decide('both')}
                >
                  {t('devices.choice.both')}
                </Button>
              )}
            </>
          )}
        </div>
      )}
      {!choosing && own && (
        <div className="flex flex-wrap items-center gap-2">
          {bringable && (
            <Button
              size="sm"
              disabled={!canWrite}
              onClick={() =>
                void useDeviceCopyStore.getState().bring(device.id, {
                  games: [own.id],
                  // Its name is the one of the library's.
                  ...(row.status === 'changed' && { other_name: [own.id] }),
                })
              }
            >
              {t(`devices.bring.${lib ? 'also' : 'one'}`)}
            </Button>
          )}
          {replaceable && (
            <Button
              size="sm"
              disabled={!canWrite}
              onClick={() =>
                void useDeviceCopyStore.getState().change(device.id, [own.id])
              }
            >
              {t('devices.out.replace')}
            </Button>
          )}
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
                  {t(
                    bringable && !lib
                      ? 'devices.bring.connect'
                      : 'devices.detail.checkConnect',
                    { name },
                  )}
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
          <Button
            size="sm"
            variant="ghost"
            disabled={!canWrite}
            onClick={() =>
              void useDeviceCopyStore
                .getState()
                .remove(device.id, { games: [own.id] })
            }
          >
            {t('devices.out.from', { name })}
          </Button>
        </div>
      )}
    </div>
  );
}
