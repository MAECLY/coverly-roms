import {
  FolderPlus,
  Import,
  LibraryBig,
  Map as MapIcon,
  RotateCcw,
  TriangleAlert,
} from 'lucide-react';
import { useContext, useMemo, useState, type ReactNode } from 'react';

import { Alert } from '@/components/ui/alert';
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog';
import { ImportLibraryButton } from '@/components/library/backup/ImportLibraryDialog';
import { Tip } from '@/components/library/Tip';
import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey, type BackendError } from '@/ipc/errors';
import type { LibraryRoot } from '@/ipc/types';
import { formatDate, formatRelative, formatSize } from '@/lib/format';
import { onboardingSkipped, setOnboardingSkipped } from '@/lib/onboarding';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

import { LibraryShelf } from './LibraryShelf';
import { CreateLibraryForm } from './CreateLibraryForm';
import { importBlocked, importRoot, shortPath } from './home';
import { Onboarding } from './Onboarding';
import { RootList } from './RootList';
import { UpdatePathDialog } from './UpdatePathDialog';

export interface LibraryBlockProps {
  /** Opens the library, filtered to one system when given (`null` is
   * the folded «+N» spine: no filter). */
  onOpen(systemId?: string | null): void;
  /** Imports a folder the user picks into `root`. */
  onImport(root: LibraryRoot): void;
  /** A folder is opening: actions wait. */
  opening: boolean;
  /** Unix ms; tests pin it. */
  now?: number;
}

/** The raised surface the block sits on, whatever it shows. */
function Surface({ children, label }: { children: ReactNode; label: string }) {
  return (
    <section aria-labelledby="library-heading" className="flex flex-col gap-3">
      <h2
        id="library-heading"
        className="m-0 text-dense font-semibold text-cr-text"
      >
        {label}
      </h2>
      <div className="flex flex-col gap-5 rounded-lg border border-cr-border bg-cr-surface p-6 shadow-raised start-library-card">
        {children}
      </div>
    </section>
  );
}

/**
 * «Mi biblioteca» on Inicio (library spec §8.1–8.3): the library with its
 * figures, its shelf of systems and its folders; the invitation to create
 * one; or why its database cannot be read, with the copy to restore.
 */
export function LibraryBlock({
  onOpen,
  onImport,
  opening,
  now,
}: LibraryBlockProps) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const n = useMemo(() => new Intl.NumberFormat(locale), [locale]);
  const home = useMyLibraryStore((s) => s.home);
  const status = useMyLibraryStore((s) => s.status);
  const error = useMyLibraryStore((s) => s.error);
  const names = useMyLibraryStore((s) => s.systemNames);
  const store = useMyLibraryStore.getState;
  const heading = t('start.library.heading');
  /** The create form, open with these folders; null: the invitation. */
  const [form, setForm] = useState<string[] | null>(null);
  /** «Ahora no» was chosen once (A.2 D50, Q14): the short invitation. */
  const [skipped, setSkipped] = useState(onboardingSkipped);
  /** The guide stays up after it created the library (until *Listo* is
   * left), or was opened again as a tour. */
  const [guide, setGuide] = useState<'kept' | 'tour' | null>(null);
  /** «Actualizar ruta» of this location with this folder (A.2 D48). */
  // Removing a location drops its games from collections (tanda 3.3
  // Q-K4): when it would, say how many first. When the count cannot be
  // read, ask anyway (`count: null`): never remove without asking when
  // collections might lose games.
  const [removing, setRemoving] = useState<{
    root: LibraryRoot;
    count: number | null;
  } | null>(null);
  async function askRemove(root: LibraryRoot) {
    let count: number | null;
    try {
      count = await (await getBackend()).locationCollectionCount(root.id);
    } catch {
      count = null;
    }
    // Always asked: even with no collections, the tags, player state and
    // sheet edits of its games go with it (tanda C).
    setRemoving({ root, count });
  }
  const [updating, setUpdating] = useState<{
    root: LibraryRoot;
    path: string;
  } | null>(null);

  /** Asks for a folder with the native picker, then runs `then`. */
  async function withFolder(then: (path: string) => Promise<unknown>) {
    let path: string | null;
    try {
      path = await (await getBackend()).pickFolder();
    } catch {
      return;
    }
    if (path) await then(path);
  }

  /** «Añadir ubicación…»; a folder that is an offline location's (A.2
   * D49) opens its path update with that folder instead of a copy. */
  function addLocation() {
    void withFolder(async (path) => {
      if (await store().addLocation(path)) return;
      const refused = store().error;
      if (refused?.code !== 'location-matches') return;
      const root = store().home?.roots.find(
        (r) => r.state !== 'online' && (r.label ?? r.path) === refused.detail,
      );
      if (!root) return;
      store().clearError();
      setUpdating({ root, path });
    });
  }

  /** «Ver la guía de primer uso». */
  function reopenGuide() {
    store().clearError();
    setOnboardingSkipped(false);
    setSkipped(false);
    setForm(null);
    if (home?.library) setGuide('tour');
  }

  const guideLink = (
    <Button variant="link" size="sm" disabled={opening} onClick={reopenGuide}>
      <MapIcon aria-hidden />
      {t('onboard.reopen')}
    </Button>
  );

  const importLink = (
    <ImportLibraryButton
      variant="link"
      size="sm"
      label={t('backup.importStart')}
      disabled={opening}
    />
  );

  if (status === 'idle' || status === 'loading')
    return (
      <Surface label={heading}>
        <div aria-hidden className="h-24" />
      </Surface>
    );

  if (status === 'error' || !home)
    return (
      <Surface label={heading}>
        <Unreadable error={error} />
      </Surface>
    );

  const library = home.library;
  if (guide !== null || (!library && !skipped && !form))
    return (
      <Surface label={heading}>
        <Onboarding
          tour={guide === 'tour'}
          suggestion={home.suggestion}
          onStart={() => setGuide((g) => g ?? 'kept')}
          onDismiss={() => {
            store().clearError();
            if (guide === null) {
              setOnboardingSkipped(true);
              setSkipped(true);
            }
            setGuide(null);
          }}
          onOpen={() => {
            setGuide(null);
            onOpen();
          }}
          onAddLocation={() => {
            setGuide(null);
            addLocation();
          }}
        />
        {/* Another way to start: a copy from another computer. */}
        {!library && guide === null && <div>{importLink}</div>}
      </Surface>
    );

  if (!library && form)
    return (
      <Surface label={heading}>
        <CreateLibraryForm
          initialRoots={form}
          onCancel={() => {
            store().clearError();
            setForm(null);
          }}
        />
      </Surface>
    );

  if (!library)
    return (
      <Surface label={heading}>
        <div className="flex max-w-[64ch] flex-col gap-2">
          <h3 className="m-0 font-display text-title font-semibold text-cr-text">
            {t('start.create.title')}
          </h3>
          <p className="m-0 text-dense text-cr-text-secondary">
            {t('start.create.body')}
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
          <Button
            variant="primary"
            disabled={opening}
            onClick={() => setForm([])}
          >
            <LibraryBig aria-hidden />
            {t('start.create.action')}
          </Button>
          {home.suggestion && (
            <span className="flex min-w-0 flex-wrap items-center gap-x-2 text-ui text-cr-text-secondary">
              <span className="truncate">
                {t('start.create.suggest', {
                  path: shortPath(home.suggestion),
                })}
              </span>
              <Button
                variant="link"
                size="sm"
                disabled={opening}
                onClick={() => setForm([home.suggestion!])}
              >
                {t('start.create.useSuggested')}
              </Button>
            </span>
          )}
        </div>
        <ChangeError error={error} />
        <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
          {guideLink}
          {importLink}
        </div>
      </Surface>
    );

  const games = home.roots.reduce((g, r) => g + r.games, 0);
  const bytes = home.roots.reduce((b, r) => b + r.bytes, 0);
  const scans = home.roots
    .map((r) => r.last_scan_at)
    .filter((s): s is number => s !== null && s > 0);
  const lastScan = scans.length > 0 ? Math.max(...scans) : null;
  const target = importRoot(home);
  const blocked = importBlocked(home);
  const blockedReason = t(`start.library.${blocked.key}`, blocked.values);
  const canOpen = home.roots.some((r) => r.state !== 'missing');

  return (
    <Surface label={heading}>
      <div className="flex flex-col gap-1.5">
        <h3 className="m-0 truncate font-display text-title font-semibold text-cr-text">
          {library.name}
        </h3>
        <p className="m-0 flex flex-wrap gap-x-6 gap-y-1 text-ui text-cr-text-secondary">
          <Figure>{t('start.library.games', { n: n.format(games) })}</Figure>
          <Figure>
            {t('start.library.systems', { n: n.format(home.systems.length) })}
          </Figure>
          <Figure>{formatSize(bytes, locale)}</Figure>
          <Figure>
            {lastScan === null
              ? t('start.library.neverScanned')
              : t('start.library.scanned', {
                  when: formatRelative(lastScan * 1000, locale, now),
                })}
          </Figure>
        </p>
      </div>
      {home.systems.length > 0 && (
        <LibraryShelf
          systems={home.systems}
          names={names}
          onOpen={(id) => onOpen(id)}
        />
      )}
      <div className="flex flex-col gap-1">
        <h4 className="m-0 text-ui font-semibold text-cr-text">
          {t('start.library.roots')}
        </h4>
        <RootList
          roots={home.roots}
          busy={opening}
          onUpdatePath={(root) =>
            void withFolder(async (path) => setUpdating({ root, path }))
          }
          onPick={(root, path) => void store().pick(root.id, path)}
          onRemove={(root) => void askRemove(root)}
        />
      </div>
      <ChangeError error={error} />
      <div className="flex flex-wrap items-center gap-2 border-t border-cr-border pt-4">
        <Button
          variant="primary"
          disabled={opening || !canOpen}
          onClick={() => onOpen()}
        >
          {t('start.library.open')}
        </Button>
        {target ? (
          <Button
            variant="outline"
            disabled={opening}
            onClick={() => onImport(target)}
          >
            <Import aria-hidden />
            {t('start.library.import')}
          </Button>
        ) : (
          // Focusable and with its reason, like the library toolbar (D20).
          <Tip content={blockedReason}>
            <Button
              variant="outline"
              aria-disabled
              className="aria-disabled:text-cr-text-disabled"
            >
              <Import aria-hidden />
              {t('start.library.import')}
            </Button>
          </Tip>
        )}
        <Button
          variant="ghost"
          className="ml-auto"
          disabled={opening}
          onClick={addLocation}
        >
          <FolderPlus aria-hidden />
          {t('start.library.addRoot')}
        </Button>
      </div>
      <div className="-mt-2">{guideLink}</div>
      <AlertDialog
        open={removing !== null}
        onOpenChange={(open) => {
          if (!open) setRemoving(null);
        }}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>
              {t('start.library.removeTitle', {
                name:
                  removing?.root.label ?? shortPath(removing?.root.path ?? ''),
              })}
            </AlertDialogTitle>
            <AlertDialogDescription>
              {removing &&
                removing.count !== 0 &&
                `${
                  removing.count === null
                    ? t('collections.removeLocationUnknown')
                    : removing.count === 1
                      ? t('collections.removeLocationOne')
                      : t('collections.removeLocation', {
                          count: removing.count,
                        })
                } `}
              {t('start.library.removeBody')}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>{t('collections.cancel')}</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              onClick={() => {
                const id = removing?.root.id;
                setRemoving(null);
                if (id) void store().removeRoot(id);
              }}
            >
              {t('start.library.removeConfirm')}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
      {updating && (
        <UpdatePathDialog
          open
          location={{
            id: updating.root.id,
            label: updating.root.label ?? updating.root.path,
            path: updating.root.path,
          }}
          initialPath={updating.path}
          onOpenChange={(open) => {
            if (!open) setUpdating(null);
          }}
        />
      )}
    </Surface>
  );
}

/** One labelled figure of the library: the label is in the text. */
function Figure({ children }: { children: ReactNode }) {
  return <span className="tabular-nums">{children}</span>;
}

/** A refused change (add, locate, create…), in the block's own words. */
function ChangeError({ error }: { error: BackendError | null }) {
  const t = useT();
  if (!error) return null;
  const text =
    error.code === 'root-invalid' && error.detail
      ? t(`start.create.rootInvalid.${error.detail}`)
      : t(errorKey(error.code), { detail: error.detail ?? '' });
  return (
    <Alert variant="danger">
      <p className="m-0">{text}</p>
    </Alert>
  );
}

/** The database cannot be read: say so, and offer its last copy. */
function Unreadable({ error }: { error: BackendError | null }) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const backup = error?.code === 'library-corrupt' ? error.backup : undefined;
  const text =
    error?.code === 'library-corrupt'
      ? backup
        ? t('errors.library-corrupt', {
            date: formatDate(backup.created_at, locale),
          })
        : t('start.library.corruptNoBackup')
      : t(errorKey(error?.code ?? 'io'), {
          detail: error?.detail ?? '',
        });
  return (
    <div role="alert" className="flex items-start gap-3">
      <TriangleAlert
        aria-hidden
        className="mt-0.5 size-4 shrink-0 text-cr-warning"
      />
      <div className="flex flex-col items-start gap-3">
        <p className="m-0 max-w-[70ch] text-dense text-cr-text">{text}</p>
        {backup && (
          <Button
            variant="primary"
            onClick={() =>
              void useMyLibraryStore.getState().restore(backup.name)
            }
          >
            <RotateCcw aria-hidden />
            {t('start.library.restore')}
          </Button>
        )}
      </div>
    </div>
  );
}
