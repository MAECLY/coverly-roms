/**
 * «Almacenamiento» (storage spec §7): the library's disks as shelf boards,
 * and what each location, system and game takes. Everything that changes
 * files goes through a preview and can be undone.
 */
import { ArrowLeft, FolderPlus } from 'lucide-react';
import { useCallback, useEffect, useState, type JSX } from 'react';

import { useAddLocation } from '@/components/start/useAddLocation';
import { DiskNotice } from '@/components/storage/DiskNotice';
import { GamesSection } from '@/components/storage/GamesSection';
import { LocationList } from '@/components/storage/LocationList';
import { PausedJobs } from '@/components/storage/PausedJobs';
import { ReclaimBlock } from '@/components/storage/ReclaimBlock';
import {
  RemoveLocationDialog,
  type RemovedLocation,
} from '@/components/storage/RemoveLocationDialog';
import { RulesBlock } from '@/components/storage/RulesBlock';
import { VerifyDialog } from '@/components/storage/VerifyDialog';
import { Alert } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { EmptyState } from '@/components/ui/empty-state';
import { TooltipProvider } from '@/components/ui/tooltip';
import { useT } from '@/i18n/useT';
import { errorKey, type BackendError } from '@/ipc/errors';
import type {
  DiskNotice as Notice,
  LocationStorage,
  StorageView,
} from '@/ipc/types';
import { collectionsOf } from '@/lib/removeLocation';
import { useMyLibraryStore } from '@/stores/myLibraryStore';
import { useNavStore } from '@/stores/navStore';
import { showGame } from '@/stores/showGame';
import { useStorageJobStore } from '@/stores/storageJobStore';
import { useStorageStore } from '@/stores/storageStore';

import '@/components/storage/storage.css';

export function StorageScreen(): JSX.Element {
  const t = useT();
  const view = useStorageStore((s) => s.view);
  const status = useStorageStore((s) => s.status);
  const error = useStorageStore((s) => s.error);
  const homeError = useMyLibraryStore((s) => s.error);
  const store = useStorageStore.getState;

  // The systems' names, the locations' own errors, and fresh figures when
  // the window comes back (a drive may have been plugged in meanwhile).
  useEffect(() => {
    const reload = () => {
      void useMyLibraryStore.getState().load();
      void useStorageStore.getState().load();
    };
    reload();
    window.addEventListener('focus', reload);
    return () => window.removeEventListener('focus', reload);
  }, []);

  /** After a change made through the home: the figures again. */
  const changed = useCallback(() => {
    store().markChanged();
    void store().load();
  }, [store]);
  const locations = useAddLocation(changed);
  // In state, not a ref: the table measures it as soon as it is there.
  const [scroller, setScroller] = useState<HTMLElement | null>(null);
  // PageDown, End and Space go to the scroller of the focused element: the
  // screen replaces the one that opened it, so focus starts there.
  useEffect(() => scroller?.focus({ preventScroll: true }), [scroller]);

  function back() {
    void store().leave();
    useMyLibraryStore.getState().clearError();
    useNavStore.getState().closeStorage();
  }

  return (
    <TooltipProvider>
      <main className="settings-screen">
        <header className="settings-header">
          <Button onClick={back}>
            <ArrowLeft aria-hidden />
            {t('storage.back')}
          </Button>
          <h1>{t('storage.title')}</h1>
          {view && (
            <Button
              variant="outline"
              className="ml-auto"
              onClick={locations.add}
            >
              <FolderPlus aria-hidden />
              {t('storage.addLocation')}
            </Button>
          )}
        </header>
        <div className="storage-body" ref={setScroller} tabIndex={-1}>
          <div className="storage-page">
            <Refusal error={view ? (error ?? homeError) : null} />
            {status === 'none' && (
              <EmptyState
                titleAs="h2"
                title={t('storage.noLibrary.title')}
                description={t('storage.noLibrary.body')}
                actions={
                  <Button variant="primary" onClick={back}>
                    {t('storage.noLibrary.action')}
                  </Button>
                }
              />
            )}
            {status === 'error' && !view && (
              <div className="grid justify-items-start gap-3">
                <Refusal error={error} />
                <Button onClick={() => void store().load()}>
                  {t('storage.retry')}
                </Button>
              </div>
            )}
            {status === 'loading' && !view && (
              <div
                role="status"
                aria-label={t('storage.loading')}
                className="storage-skeleton"
              >
                <span />
                <span />
              </div>
            )}
            {view && (
              <Content
                view={view}
                scroller={scroller}
                onUpdatePath={locations.updatePath}
                onChanged={changed}
              />
            )}
          </div>
        </div>
        {locations.dialogs}
      </main>
    </TooltipProvider>
  );
}

/** A refused read or change, in words. */
function Refusal({ error }: { error: BackendError | null }) {
  const t = useT();
  if (!error) return null;
  return (
    <Alert variant="danger">
      {t(errorKey(error.code), { detail: error.detail ?? '' })}
    </Alert>
  );
}

function Content({
  view,
  scroller,
  onUpdatePath,
  onChanged,
}: {
  view: StorageView;
  scroller: HTMLElement | null;
  onUpdatePath: ReturnType<typeof useAddLocation>['updatePath'];
  onChanged(): void;
}): JSX.Element {
  const t = useT();
  const store = useStorageStore.getState;
  const [verifying, setVerifying] = useState<{
    id: string;
    name: string;
  } | null>(null);
  const [removing, setRemoving] = useState<RemovedLocation | null>(null);

  const askRemove = async (l: LocationStorage) =>
    setRemoving({
      id: l.root.id,
      name: l.label,
      games: l.games,
      offline: l.root.state !== 'online',
      collections: await collectionsOf(l.root.id),
    });

  function notice(n: Notice) {
    const [keep, ...others] = view.locations.filter((l) =>
      n.roots.includes(l.root.id),
    );
    const other = others[0];
    if (!keep || !other) return null;
    const games = view.games.filter((g) => g.root_id === other.root.id);
    const movable =
      games.length > 0 &&
      keep.root.state === 'online' &&
      keep.writable &&
      other.root.state === 'online' &&
      other.writable;
    return (
      <DiskNotice
        key={n.volume_id}
        keep={keep.label}
        other={other.label}
        onMove={
          movable
            ? () =>
                useStorageJobStore.getState().openMove(
                  games.map((g) => g.id),
                  keep.root.id,
                )
            : null
        }
        onRemove={games.length === 0 ? () => void askRemove(other) : null}
        onDismiss={() => void store().dismissNotice(n.volume_id)}
      />
    );
  }

  return (
    <>
      <PausedJobs />
      {view.notices.map(notice)}
      <section aria-labelledby="storage-locations" className="storage-section">
        <h2 id="storage-locations">{t('storage.locations')}</h2>
        <LocationList
          locations={view.locations}
          onVerify={(l) => setVerifying({ id: l.root.id, name: l.label })}
          onMakeMain={(l) => void store().setMain(l.root.id)}
          onUpdatePath={(l) =>
            onUpdatePath({
              id: l.root.id,
              label: l.label,
              path: l.root.path ?? l.root.last_path,
            })
          }
          onPick={(l, path) =>
            void useMyLibraryStore
              .getState()
              .pick(l.root.id, path)
              .then(onChanged)
          }
          onRemove={(l) => void askRemove(l)}
        />
      </section>
      <RulesBlock view={view} onMove={useStorageJobStore.getState().openMove} />
      {view.games.length > 0 && <ReclaimBlock view={view} />}
      {view.games.length > 0 ? (
        <GamesSection
          scroller={scroller}
          onMove={useStorageJobStore.getState().openMove}
          onShow={(g) => void showGame(g)}
        />
      ) : (
        <EmptyState
          titleAs="h2"
          size="sm"
          title={t('storage.empty.title')}
          description={t('storage.empty.body')}
        />
      )}
      {verifying && (
        <VerifyDialog
          {...verifying}
          onClose={() => setVerifying(null)}
          onRead={onChanged}
        />
      )}
      {removing && (
        <RemoveLocationDialog
          location={removing}
          onClose={() => setRemoving(null)}
          onConfirm={(id) => {
            setRemoving(null);
            void useMyLibraryStore
              .getState()
              .removeLocation(id)
              .then((ok) => ok && onChanged());
          }}
        />
      )}
    </>
  );
}
