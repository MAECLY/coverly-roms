/**
 * A device (devices spec §11.3): its games beside the library's, one line
 * each, and what the user wants on it. It reads, compares and chooses; on
 * the card it writes only Coverly's own file, if it is kept there.
 */
import { ArrowLeft, Ellipsis } from 'lucide-react';
import { useContext, useEffect, useRef, useState, type JSX } from 'react';

import {
  CardFileNotice,
  CardFilePanel,
} from '@/components/devices/CardFilePanel';
import {
  ChoicePanel,
  ChoicePanelFoot,
} from '@/components/devices/choice/ChoicePanel';
import { ChoiceFoot } from '@/components/devices/ChoiceFoot';
import {
  CopyRefusal,
  JobWaits,
  NotKept,
} from '@/components/devices/copy/CopyEnd';
import { CopyLine } from '@/components/devices/copy/CopyHost';
import { CopyPanel, CopyPanelFoot } from '@/components/devices/copy/CopyPanel';
import { CompareFilters } from '@/components/devices/CompareFilters';
import { CompareTable } from '@/components/devices/CompareTable';
import { DeviceIcon } from '@/components/devices/DeviceIcon';
import {
  DeviceSettingsDialog,
  type DeviceSection,
} from '@/components/devices/DeviceSettingsDialog';
import { DeviceState } from '@/components/devices/DeviceState';
import { ForgetDeviceDialog } from '@/components/devices/ForgetDeviceDialog';
import { PairDialog } from '@/components/devices/PairDialog';
import { QuestionTag } from '@/components/devices/Question';
import { RemoveFoot } from '@/components/devices/RemoveFoot';
import { ReadLine } from '@/components/devices/ReadLine';
import { SpaceBar } from '@/components/devices/SpaceBar';
import { WhatGoes, WhatGoesFoot } from '@/components/devices/WhatGoes';
import { UnreadFiles } from '@/components/devices/UnreadFiles';
import { Alert } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { EmptyState } from '@/components/ui/empty-state';
import { TooltipProvider } from '@/components/ui/tooltip';
import { focusList } from '@/components/ui/useReturnFocus';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { errorKey, toBackendError, type BackendError } from '@/ipc/errors';
import type { DeviceCard, DeviceRow } from '@/ipc/types';
import {
  gamesText,
  isAsLast,
  missingGames,
  profileName,
  unreadFolders,
  someNames,
} from '@/lib/devices';
import { tallyText, withEach } from '@/lib/deviceChoice';
import { formatDate, formatRelative } from '@/lib/format';
import { counted } from '@/lib/storage';
import { answerQuestion } from '@/stores/answerQuestion';
import {
  NO_FILTER,
  useDevicesStore,
  type DevicePick,
  type ReadProgress,
} from '@/stores/devicesStore';
import { useLibraryStore } from '@/stores/libraryStore';
import { useMyLibraryStore } from '@/stores/myLibraryStore';
import { useDeviceChoiceStore } from '@/stores/deviceChoiceStore';
import { useDeviceCopyStore } from '@/stores/deviceCopyStore';
import { useNavStore } from '@/stores/navStore';

import '@/components/storage/storage.css';
import '@/components/devices/devices.css';

const SECTIONS: readonly DeviceSection[] = [
  'name',
  'uses',
  'folders',
  'systems',
];

const DOING = {
  copy: 'copying',
  remove: 'removing',
  change: 'changing',
} as const;

const startOf = (id: string): ReadProgress => ({
  id,
  step: 'listing',
  system: null,
  done: 0,
  total: 0,
});

export function DeviceScreen(): JSX.Element {
  const t = useT();
  const id = useNavStore((s) => s.deviceId);
  const status = useDevicesStore((s) => s.status);
  const listError = useDevicesStore((s) => s.error);
  const device = useDevicesStore((s) =>
    s.view?.devices.find((d) => d.id === id),
  );
  const rows = useDevicesStore((s) => (s.rows?.id === id ? s.rows : null));
  const panel = useDeviceChoiceStore((s) => (s.id === id ? s.panel : null));
  // Closing it goes back to where it was opened from.
  const inLibrary = useLibraryStore((s) => s.status === 'ready');
  const progress = useDevicesStore((s) => (id ? s.reading[id] : undefined));
  // Until the first event of a read that was already going.
  const reading =
    progress ?? (device?.state === 'reading' ? startOf(device.id) : undefined);
  const [dialog, setDialog] = useState<
    DeviceSection | 'forget' | 'card-file' | null
  >(null);
  // In state, not a ref: the table measures it as soon as it is there.
  const [scroller, setScroller] = useState<HTMLElement | null>(null);
  /** The device whose «Qué se lleva» is open. */
  const [saysOf, setSaysOf] = useState<string | null>(null);
  const copyOpen = useDeviceCopyStore((s) => s.id !== null && s.id === id);
  const running = useDeviceCopyStore(
    (s) => s.view !== null && s.view.state !== 'ended',
  );
  const copying = useDeviceCopyStore((s) => s.view?.id === id) && running;
  // What is undone is written on the card again.
  const doing = useDeviceCopyStore((s) => {
    const back = s.view?.kind === 'undo';
    if (s.view?.task === 'bring') return back ? 'bringBack' : 'bringing';
    return DOING[back ? 'copy' : (s.view?.task ?? 'copy')];
  });
  const copyView = useDeviceCopyStore((s) => s.view !== null);
  const asking = useDeviceCopyStore((s) => s.busy);
  const copyPanel = copyOpen && device !== undefined && !panel;
  const says =
    saysOf !== null && saysOf === id && device && !panel && !copyPanel;
  /** The games to remove are being chosen. */
  const picking = useDevicesStore((s) => s.query.there) && !says;
  const canWrite =
    device?.state === 'connected' && !reading && !running && !device.job;
  const fromAll = useNavStore((s) => s.deviceFrom === 'devices');
  const back = () => useNavStore.getState().closeDevice();
  const startPick = (pick: DevicePick) => {
    setSaysOf(null);
    useDeviceChoiceStore.getState().close();
    useDeviceCopyStore.getState().close();
    void useDevicesStore.getState().startPick(pick);
  };
  const rowsError = useDevicesStore((s) => s.rowsError);
  const choosing = panel !== null || copyPanel;
  const chose = useRef(false);
  // The table is back, and the button that closed the panel is gone.
  useEffect(() => {
    if (chose.current && !choosing) focusList();
    chose.current = choosing;
  }, [choosing]);

  useEffect(() => {
    if (id === null) return;
    const store = useDevicesStore.getState;
    const reload = () => {
      void useMyLibraryStore.getState().load();
      void store().load();
      void store().open(id, useNavStore.getState().deviceText);
    };
    const again = () => {
      void store().load();
      void store().refresh();
    };
    reload();
    window.addEventListener('focus', again);
    return () => {
      window.removeEventListener('focus', again);
      store().close();
      // Not when it is only drawn again, with a panel that was opened first.
      const nav = useNavStore.getState();
      if (nav.screen !== 'device' || nav.deviceId !== id) {
        useDeviceChoiceStore.getState().close();
        if (useDeviceCopyStore.getState().id === id)
          useDeviceCopyStore.getState().close();
      }
      store().clearError();
    };
  }, [id]);

  return (
    <TooltipProvider>
      <main className="settings-screen">
        <header className="settings-header">
          {says ? (
            <Button onClick={() => setSaysOf(null)}>
              <ArrowLeft aria-hidden />
              {t('devices.goes.backTo', { name: device.nickname })}
            </Button>
          ) : (
            // Not the second click of the one that closed «Qué se lleva».
            <Button onClick={(e) => e.detail < 2 && back()}>
              <ArrowLeft aria-hidden />
              {t(
                fromAll
                  ? 'devices.all.title'
                  : inLibrary
                    ? 'devices.backLibrary'
                    : 'devices.back',
              )}
            </Button>
          )}
          {device && (
            <>
              <h1 className="flex min-w-0 items-center gap-2.5">
                <DeviceIcon icon={device.icon} size={20} />
                <span className="truncate">{device.nickname}</span>
              </h1>
              <span className="text-ui text-cr-text-secondary">
                {profileName(t, device.profile_id)}
              </span>
              <span className="flex items-center text-ui">
                <DeviceState
                  state={device.state}
                  doing={copying ? doing : null}
                />
              </span>
              <span className="ml-auto flex items-center gap-2">
                {!says && !panel && !copyPanel && !picking && (
                  <Button onClick={() => setSaysOf(device.id)}>
                    {t('devices.goes.title')}
                  </Button>
                )}
                {device.state !== 'offline' && !copyPanel && !picking && (
                  <Button
                    // The main one is the one of the foot, when there is one.
                    variant={
                      rows && rows.space.games > 0 ? 'outline' : 'primary'
                    }
                    disabled={
                      device.state !== 'connected' ||
                      reading !== undefined ||
                      copying
                    }
                    onClick={() =>
                      void useDevicesStore.getState().read(device.id)
                    }
                  >
                    {t('devices.compareNow')}
                  </Button>
                )}
                <DropdownMenu>
                  <DropdownMenuTrigger asChild>
                    <Button
                      variant="ghost"
                      size="icon"
                      aria-label={t('devices.menu', { name: device.nickname })}
                    >
                      <Ellipsis aria-hidden />
                    </Button>
                  </DropdownMenuTrigger>
                  <DropdownMenuContent
                    align="end"
                    onCloseAutoFocus={(e) => {
                      // Choosing what to remove starts at its title.
                      const title = document.getElementById('device-pick');
                      if (!title) return;
                      e.preventDefault();
                      title.focus({ preventScroll: true });
                    }}
                  >
                    <DropdownMenuItem
                      disabled={
                        device.state !== 'connected' ||
                        reading !== undefined ||
                        copying
                      }
                      onSelect={() =>
                        void useDevicesStore.getState().read(device.id, true)
                      }
                    >
                      {t('devices.menuItem.readAll')}
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      disabled={
                        device.state !== 'connected' ||
                        reading !== undefined ||
                        running ||
                        asking ||
                        device.job !== null
                      }
                      onSelect={() =>
                        void useDeviceCopyStore.getState().open(device.id, true)
                      }
                    >
                      {t('devices.menuItem.covers')}
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      disabled={!canWrite || asking || picking || !rows}
                      onSelect={() => {
                        setSaysOf(null);
                        useDeviceChoiceStore.getState().close();
                        void useDeviceCopyStore.getState().openBoth(device.id);
                      }}
                    >
                      {t('devices.menuItem.both')}
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      disabled={
                        !canWrite || asking || picking || device.games === 0
                      }
                      onSelect={() => startPick('bring')}
                    >
                      {t('devices.menuItem.bring')}
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      disabled={
                        !canWrite || asking || picking || device.games === 0
                      }
                      onSelect={() => startPick('remove')}
                    >
                      {t('devices.menuItem.remove')}
                    </DropdownMenuItem>
                    <DropdownMenuItem onSelect={() => setDialog('card-file')}>
                      {t('devices.menuItem.cardFile')}
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      disabled={device.path === null || copying || asking}
                      onSelect={() =>
                        void useDeviceCopyStore.getState().eject(device.id)
                      }
                    >
                      {t('devices.menuItem.eject')}
                    </DropdownMenuItem>
                    <DropdownMenuSeparator />
                    {SECTIONS.map((s) => (
                      <DropdownMenuItem key={s} onSelect={() => setDialog(s)}>
                        {t(`devices.menuItem.${s}`)}
                      </DropdownMenuItem>
                    ))}
                    <DropdownMenuSeparator />
                    <DropdownMenuItem
                      variant="destructive"
                      onSelect={() => setDialog('forget')}
                    >
                      {t('devices.menuItem.forget')}
                    </DropdownMenuItem>
                  </DropdownMenuContent>
                </DropdownMenu>
              </span>
            </>
          )}
        </header>
        <div className="storage-body" ref={setScroller}>
          <div className="device-page">
            {device && !copyPanel && <Ejecting device={device} />}
            {listError && dialog === null && <Refusal error={listError} />}
            {panel && rowsError && <Refusal error={rowsError} />}
            {device && panel ? (
              <ChoicePanel panel={panel} device={device} scroller={scroller} />
            ) : copyPanel ? (
              <CopyPanel device={device} scroller={scroller} />
            ) : says ? (
              <WhatGoes device={device} rows={rows} />
            ) : device ? (
              <Content
                device={device}
                reading={reading !== undefined}
                scroller={scroller}
                canWrite={canWrite}
                onSystems={() => setDialog('systems')}
              />
            ) : status === 'ready' ? (
              <EmptyState
                title={t('devices.gone')}
                actions={
                  <Button variant="primary" onClick={back}>
                    {t(fromAll ? 'devices.all.title' : 'devices.back')}
                  </Button>
                }
              />
            ) : (
              status !== 'error' && <Skeleton />
            )}
          </div>
        </div>
        {device && panel && (
          <ChoicePanelFoot panel={panel} device={device} rows={rows} />
        )}
        {copyPanel && (
          <CopyPanelFoot
            device={device}
            onChange={() => setSaysOf(device.id)}
          />
        )}
        {device && picking && !panel && !copyPanel && (
          <RemoveFoot device={device} rows={rows} canWrite={canWrite} />
        )}
        {device &&
          rows &&
          !picking &&
          !panel &&
          !copyPanel &&
          (says ? (
            <WhatGoesFoot device={device} rows={rows} />
          ) : (
            <ChoiceFoot device={device} rows={rows} canCopy={canWrite} />
          ))}
        {reading && <ReadLine progress={reading} />}
        {copyView && !copyPanel && <CopyLine className="device-foot" />}
        {device && dialog === 'forget' && (
          <ForgetDeviceDialog
            device={device}
            onClose={() => setDialog(null)}
            onForgotten={back}
          />
        )}
        {device && dialog === 'card-file' && (
          <CardFilePanel
            device={device}
            reading={reading !== undefined}
            onClose={() => setDialog(null)}
          />
        )}
        {device &&
          dialog !== null &&
          dialog !== 'forget' &&
          dialog !== 'card-file' && (
            <DeviceSettingsDialog
              device={device}
              section={dialog}
              onClose={() => {
                setDialog(null);
                void useDevicesStore.getState().refresh();
              }}
            />
          )}
      </main>
    </TooltipProvider>
  );
}

/** How «Expulsar tarjeta» goes, when the panel of the copy is not there. */
function Ejecting({ device }: { device: DeviceCard }): JSX.Element | null {
  const t = useT();
  const ejecting = useDeviceCopyStore((s) => s.ejecting === device.id);
  const ejected = useDeviceCopyStore((s) => s.ejected === device.id);
  const error = useDeviceCopyStore((s) =>
    s.ejectFailed === device.id ? s.error : null,
  );
  if (error) return <CopyRefusal error={error} />;
  if (!ejecting && !ejected) return null;
  return (
    <Alert variant={ejected ? 'success' : 'info'} role="status">
      {t(`devices.copy.${ejected ? 'ejected' : 'ejecting'}`)}
    </Alert>
  );
}

function Refusal({ error }: { error: BackendError }): JSX.Element {
  const t = useT();
  return (
    <Alert variant="danger">
      {t(errorKey(error.code), { detail: error.detail ?? '' })}
    </Alert>
  );
}

function Skeleton(): JSX.Element {
  const t = useT();
  return (
    <div
      role="status"
      aria-label={t('devices.loading')}
      className="storage-skeleton"
    >
      <span />
      <span />
      <span />
    </div>
  );
}

function Content({
  device: d,
  reading,
  scroller,
  canWrite,
  onSystems,
}: {
  device: DeviceCard;
  reading: boolean;
  canWrite: boolean;
  scroller: HTMLElement | null;
  onSystems(): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const rows = useDevicesStore((s) => (s.rows?.id === d.id ? s.rows : null));
  const rowsError = useDevicesStore((s) => s.rowsError);
  const query = useDevicesStore((s) => s.query);
  const taking = useDevicesStore((s) => s.taking);
  const failed = useDevicesStore((s) => s.failed[d.id]);
  const asking = useDeviceChoiceStore((s) => s.asking);
  const nothing = useDeviceChoiceStore((s) => s.nothing);
  const { askTodo } = useDeviceChoiceStore.getState();
  const [pairing, setPairing] = useState<DeviceRow | null>(null);
  const store = useDevicesStore.getState;
  const name = d.nickname;
  const date =
    d.last_read_at === null ? null : formatDate(d.last_read_at, locale);

  const counts = Object.entries(rows?.counts ?? {});
  const filtered =
    query.status !== null ||
    query.todo !== null ||
    query.system !== null ||
    query.text !== '';
  // Only what is there is shown, to choose what to remove.
  const picking = query.there;
  const all = !filtered && !picking && rows !== null && rows.total > 0;
  const upToDate =
    all &&
    !d.problem &&
    rows.to_update + rows.lacking === 0 &&
    counts.every(([s, n]) => s === 'same' || n === 0);
  const onlyThere = rows?.counts['only-device'] ?? 0;
  const canBring = !picking && onlyThere > 0;
  const noLibrary = all && counts.every(([s, n]) => s === 'only-device' || !n);

  return (
    <>
      {picking && <PickTitle name={name} />}
      <p className="device-facts">
        <span>
          {date === null
            ? t('devices.neverRead')
            : d.path === null
              ? t('devices.wasOn', { date })
              : isAsLast(d)
                ? `${t('devices.asLast', { date })}.`
                : t('devices.compared', {
                    when: formatRelative(d.last_read_at! * 1000, locale),
                  })}
        </span>
        {date !== null && d.games > 0 && (
          <span>{gamesText(t, d.games, locale)}</span>
        )}
        {date !== null && d.games === 0 && !reading && rows?.total !== 0 && (
          <span>{t('devices.deviceEmpty', { name })}</span>
        )}
        {noLibrary && !canBring && <span>{t('devices.libraryEmpty')}</span>}
      </p>
      <Notices device={d} failed={failed} onSystems={onSystems} />
      <CardFileNotice device={d} reading={reading} />
      {upToDate && (
        <Alert variant="success">{t('devices.upToDate', { name })}</Alert>
      )}
      {rowsError && <Refusal error={rowsError} />}
      {!rows && !rowsError && <Skeleton />}
      {noLibrary && canBring && (
        <ToBring
          device={d}
          n={onlyThere}
          says={t('devices.bring.emptyLibrary', { name })}
          disabled={!canWrite}
          main
        />
      )}
      {rows && (rows.total > 0 || filtered) && (
        <>
          {!picking && (
            <SpaceBar
              space={rows.space}
              device={d}
              chosen={rows.chosen}
              followed={rows.followed}
              busy={taking}
            />
          )}
          <CompareFilters name={name} rows={rows} />
        </>
      )}
      {rows && !picking && (rows.lacking > 0 || query.todo === 'lacking') && (
        <p className="device-lacking">
          {counted(t, 'devices.choice.lacking', rows.lacking, locale)}
          <Button
            variant="link"
            size="sm"
            onClick={() =>
              void store().setQuery({
                status: null,
                todo: query.todo === 'lacking' ? null : 'lacking',
              })
            }
          >
            {t(`devices.choice.${query.todo === 'lacking' ? 'seeAll' : 'see'}`)}
          </Button>
          {rows.lacking > 0 && (
            <Button
              variant="link"
              size="sm"
              disabled={asking}
              onClick={() => void askTodo(d.id, 'lacking')}
            >
              {t('devices.choice.chooseLacking')}
            </Button>
          )}
        </p>
      )}
      {rows &&
        canBring &&
        !noLibrary &&
        query.status === 'only-device' &&
        rows.total > 0 && (
          <ToBring
            device={d}
            n={rows.total}
            says={counted(t, 'devices.bring.only', rows.total, locale)}
            disabled={!canWrite}
          />
        )}
      {rows &&
        rows.total > 0 &&
        (query.todo === 'to-copy' || query.todo === 'to-update') && (
          <p className="device-lacking">
            {query.todo === 'to-update'
              ? counted(t, 'devices.choice.news', rows.total, locale, {
                  what: tallyText(t, rows.brings, locale),
                })
              : withEach(t, rows, rows.brings, locale)}
            <Button
              variant="link"
              size="sm"
              disabled={asking}
              onClick={() =>
                void askTodo(d.id, query.todo as 'to-copy' | 'to-update')
              }
            >
              {t('devices.choice.change')}
            </Button>
            {nothing === query.todo && (
              <span role="status">{t('devices.panel.nothing')}</span>
            )}
          </p>
        )}
      {rows && rows.total > 0 && (
        <CompareTable
          rows={rows}
          device={d}
          scroller={scroller}
          onPair={setPairing}
          canWrite={canWrite}
        />
      )}
      {rows?.total === 0 && filtered && (
        <EmptyState
          size="sm"
          title={t('devices.noneMatch')}
          actions={
            <Button
              onClick={() =>
                void store().setQuery({
                  ...NO_FILTER,
                  by_size: query.by_size,
                  there: query.there,
                })
              }
            >
              {t('devices.clearFilters')}
            </Button>
          }
        />
      )}
      {rows?.total === 0 && !filtered && !reading && (
        <EmptyState
          size="sm"
          title={t(
            date === null ? 'devices.nothingYet' : 'devices.deviceEmpty',
            {
              name,
            },
          )}
        />
      )}
      {pairing && (
        <PairDialog
          deviceId={d.id}
          row={pairing}
          onClose={() => setPairing(null)}
        />
      )}
    </>
  );
}

/** All that only the device has, or what the filter leaves of it. */
function ToBring({
  device,
  n,
  says,
  disabled,
  main = false,
}: {
  device: DeviceCard;
  n: number;
  says: string;
  disabled: boolean;
  /** There is nothing else to do with this device. */
  main?: boolean;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const busy = useDeviceCopyStore((s) => s.busy);
  const bring = () => {
    const { query } = useDevicesStore.getState();
    const filter = {
      ...query,
      status: 'only-device' as const,
      there: true,
      offset: 0,
      limit: 0,
    };
    void useDeviceCopyStore.getState().bring(device.id, { filter });
  };
  return (
    <p className="device-lacking">
      {says}
      <Button
        size="sm"
        variant={main ? 'primary' : 'link'}
        disabled={disabled || busy}
        onClick={bring}
      >
        {counted(t, 'devices.bring.some', n, locale)}
      </Button>
    </p>
  );
}

/** What is being done with the table, while the ones to remove are chosen. */
function PickTitle({ name }: { name: string }): JSX.Element {
  const t = useT();
  const title = useRef<HTMLHeadingElement>(null);
  const pick = useDevicesStore((s) => s.pick);
  useEffect(() => title.current?.focus({ preventScroll: true }), []);
  return (
    <h2 ref={title} id="device-pick" tabIndex={-1} className="device-pick">
      {t(`devices.${pick === 'bring' ? 'bring' : 'out'}.pick.says`, { name })}
    </h2>
  );
}

/** What has to be known or answered before the table is believed. */
function Notices({
  device: d,
  failed,
  onSystems,
}: {
  device: DeviceCard;
  failed: BackendError | undefined;
  onSystems(): void;
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  const [listed, setListed] = useState(false);
  // The one of an eject has its own place.
  const copyError = useDeviceCopyStore((s) =>
    s.ejectFailed === null ? s.error : null,
  );
  const store = useDevicesStore.getState;
  const folders = unreadFolders(d.problem);
  const links = unreadFolders(d.problem, 'links');
  const missing = missingGames(d.problem);
  const n = (v: number) => new Intl.NumberFormat(locale).format(v);
  const other =
    folders.length === 0 && !missing
      ? d.problem
        ? toBackendError(d.problem)
        : failed
      : undefined;
  const answer = (a: Parameters<ReturnType<typeof store>['answer']>[1]) =>
    void store().answer(d.id, a);
  return (
    <>
      {d.question && (
        <QuestionTag
          question={d.question}
          onAnswer={(to) => void answerQuestion(d.question!, to)}
        />
      )}
      {d.answered && !d.question && (
        <div className="device-question">
          <p>{t('devices.question.answered', { name: d.nickname })}</p>
          <div className="device-question__answers">
            <Button size="sm" onClick={() => answer('it-was-not')}>
              {t('devices.question.itWasNot')}
            </Button>
            <Button size="sm" onClick={() => answer('confirm')}>
              {t('devices.question.confirm')}
            </Button>
          </div>
        </div>
      )}
      {d.job && <JobWaits device={d} />}
      {copyError && <CopyRefusal error={copyError} />}
      {d.not_kept.length > 0 && <NotKept games={d.not_kept} />}
      {missing && (
        <div role="status" className="device-question">
          <p>
            {t('devices.manyMissing', {
              missing: n(missing.missing),
              before: n(missing.before),
            })}
          </p>
          <div className="device-question__answers">
            <Button size="sm" onClick={() => answer('accept-missing')}>
              {t('devices.acceptMissing')}
            </Button>
            <Button size="sm" onClick={() => void store().read(d.id)}>
              {t('devices.lookAgain')}
            </Button>
          </div>
        </div>
      )}
      {folders.length > 0 && (
        <Alert variant="warning">
          <p className="m-0">
            {t('devices.incomplete', {
              folders: counted(
                t,
                'devices.form.folders',
                folders.length,
                locale,
              ),
            })}
          </p>
          {links.length > 0 && (
            <p className="m-0">
              {counted(t, 'devices.linked', links.length, locale, {
                folder: links[0]!,
              })}
            </p>
          )}
          {listed && (
            <ul className="m-0 list-none p-0 font-mono text-caption">
              {folders.map((f) => (
                <li key={f}>{f}</li>
              ))}
            </ul>
          )}
          <div className="mt-1.5 flex flex-wrap gap-2">
            <Button
              size="sm"
              variant="outline"
              aria-expanded={listed}
              onClick={() => setListed((v) => !v)}
            >
              {t(listed ? 'devices.hideFolders' : 'devices.seeFolders')}
            </Button>
            {d.state === 'connected' && (
              <Button
                size="sm"
                variant="outline"
                onClick={() => void store().read(d.id)}
              >
                {t('devices.retry')}
              </Button>
            )}
          </div>
        </Alert>
      )}
      {other && other.code !== 'cancelled' && <Refusal error={other} />}
      {d.skipped_links.length > 0 && (
        <p className="m-0 break-words text-ui text-muted-foreground">
          {counted(t, 'devices.skipped', d.skipped_links.length, locale, {
            names: someNames(t, d.skipped_links, locale),
          })}
        </p>
      )}
      <UnreadFiles of="card" files={d.unread_files} />
      <UnreadFiles of="library" files={d.unread_library} />
      {d.unknown_folders.length > 0 && (
        <p className="m-0 flex flex-wrap items-center gap-x-2 text-ui">
          {counted(
            t,
            'devices.unknown.title',
            d.unknown_folders.length,
            locale,
          )}
          <Button variant="link" size="sm" onClick={onSystems}>
            {t('devices.unknown.tell')}
          </Button>
        </p>
      )}
    </>
  );
}
