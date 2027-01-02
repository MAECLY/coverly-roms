/**
 * «Todos los dispositivos» (devices spec §9.3): the library and every device
 * in one table, as they were last read. It only shows: what is done to a
 * device is done on its own screen.
 */
import { ArrowLeft } from 'lucide-react';
import { useContext, useEffect, useState, type JSX } from 'react';

import { AllDevicesFilters } from '@/components/devices/AllDevicesFilters';
import { AllDevicesTable } from '@/components/devices/AllDevicesTable';
import { Alert } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { EmptyState } from '@/components/ui/empty-state';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { errorKey } from '@/ipc/errors';
import type { OverviewPage } from '@/ipc/types';
import { ALL_LINES, useAllDevicesStore } from '@/stores/allDevicesStore';
import { useDevicesStore } from '@/stores/devicesStore';
import { useLibraryStore } from '@/stores/libraryStore';
import { useMyLibraryStore } from '@/stores/myLibraryStore';
import { useNavStore } from '@/stores/navStore';

import '@/components/storage/storage.css';
import '@/components/devices/devices.css';

export function AllDevicesScreen(): JSX.Element {
  const t = useT();
  const page = useAllDevicesStore((s) => s.page);
  const error = useAllDevicesStore((s) => s.error);
  const query = useAllDevicesStore((s) => s.query);
  const view = useDevicesStore((s) => s.view);
  const reading = useDevicesStore((s) => Object.keys(s.reading).length);
  const inLibrary = useLibraryStore((s) => s.status === 'ready');
  // In state, not a ref: the table measures it as soon as it is there.
  const [scroller, setScroller] = useState<HTMLElement | null>(null);
  const back = () => useNavStore.getState().closeDevices();

  // It is asked again when a card comes or goes and when a read ends.
  useEffect(() => {
    void useAllDevicesStore.getState().refresh();
  }, [view, reading]);
  useEffect(() => {
    void useMyLibraryStore.getState().load();
    const again = () => void useAllDevicesStore.getState().refresh();
    window.addEventListener('focus', again);
    return () => {
      window.removeEventListener('focus', again);
      // A device that was opened from here comes back to the same row.
      const { screen, deviceFrom } = useNavStore.getState();
      if (!(screen === 'device' && deviceFrom === 'devices'))
        useAllDevicesStore.getState().reset();
    };
  }, []);

  const filtered =
    query.text !== '' || query.system !== null || query.only !== 'all';

  return (
    <main className="settings-screen">
      <header className="settings-header">
        <Button onClick={(e) => e.detail < 2 && back()}>
          <ArrowLeft aria-hidden />
          {t(inLibrary ? 'devices.backLibrary' : 'devices.back')}
        </Button>
        <h1>{t('devices.all.title')}</h1>
      </header>
      {error && (
        <Alert variant="danger" className="m-4">
          {t(errorKey(error.code), { detail: error.detail ?? '' })}
        </Alert>
      )}
      {page && page.devices.length > 0 && (
        <div className="all-tools">
          <AllDevicesFilters page={page} />
          <NotKnown page={page} />
        </div>
      )}
      <div className="storage-body all-body" ref={setScroller}>
        {!page ? (
          !error && (
            <div
              role="status"
              aria-label={t('devices.loading')}
              className="storage-skeleton p-6"
            >
              <span />
              <span />
              <span />
            </div>
          )
        ) : page.devices.length === 0 ? (
          <EmptyState
            title={t('devices.empty')}
            actions={
              <Button variant="primary" onClick={back}>
                {t('devices.back')}
              </Button>
            }
          />
        ) : page.total === 0 ? (
          <Nothing page={page} filtered={filtered} />
        ) : (
          <AllDevicesTable page={page} scroller={scroller} />
        )}
      </div>
    </main>
  );
}

/** What «En ningún dispositivo» cannot know. */
function NotKnown({ page }: { page: OverviewPage }): JSX.Element | null {
  const t = useT();
  const locale = useContext(LocaleContext);
  const only = useAllDevicesStore((s) => s.query.only);
  const n = new Intl.NumberFormat(locale);
  if (only !== 'nowhere' || page.devices.every((d) => d.last_read_at === null))
    return null;
  const says = page.devices.flatMap(({ id, nickname, last_read_at, maybe }) => {
    const text =
      last_read_at === null
        ? t('devices.all.unread', { name: nickname })
        : maybe > 0
          ? t(maybe === 1 ? 'devices.all.maybeOne' : 'devices.all.maybe', {
              n: n.format(maybe),
              name: nickname,
            })
          : null;
    return text === null ? [] : [<span key={id}>{text}</span>];
  });
  return says.length === 0 ? null : <p className="all-tools__says">{says}</p>;
}

/** Why there is nothing to show; what was not read is not told as empty. */
function Nothing({
  page,
  filtered,
}: {
  page: OverviewPage;
  filtered: boolean;
}): JSX.Element {
  const t = useT();
  const { only } = useAllDevicesStore((s) => s.query);
  const { setQuery } = useAllDevicesStore.getState();
  const unread = page.devices.find(
    (d) =>
      typeof only === 'object' && d.id === only.in && d.last_read_at === null,
  );
  const noneRead =
    only === 'nowhere' && page.devices.every((d) => d.last_read_at === null);
  return (
    <EmptyState
      title={
        unread
          ? t('devices.all.unread', { name: unread.nickname })
          : noneRead
            ? t('devices.all.noneRead')
            : t('devices.noneMatch')
      }
      actions={
        <>
          {unread && (
            <Button
              variant="primary"
              onClick={() => useNavStore.getState().openDevice(unread.id)}
            >
              {t('devices.openNamed', { name: unread.nickname })}
            </Button>
          )}
          {filtered && (
            <Button onClick={() => void setQuery(ALL_LINES)}>
              {t('devices.clearFilters')}
            </Button>
          )}
        </>
      }
    />
  );
}
