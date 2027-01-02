import { ArchiveRestore } from 'lucide-react';
import { useContext, useId, useState, type JSX, type ReactNode } from 'react';

import { Button, type ButtonProps } from '@/components/ui/button';
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { toast } from '@/components/ui/toaster';
import { LocaleContext } from '@/i18n/core';
import { useT, type TFunction } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey, toBackendError, type BackendError } from '@/ipc/errors';
import type {
  ImportLocationView,
  LibraryImportPreviewView,
} from '@/ipc/libraryDTypes';
import { formatDate } from '@/lib/format';
import { useMyLibraryStore } from '@/stores/myLibraryStore';

/** The file extension Coverly exports (`EXPORT_EXT` in Rust). */
export const LIBRARY_COPY_EXT = 'coverly-library';
/** The undo of an import is only in its toast: it stays a while. */
const UNDO_MS = 20_000;

/** What the detail of `import-format` starts with when a path of the copy
 * cannot be on a Windows disk (`src-tauri/src/error.rs`). */
const WINDOWS_NAME = 'windows-name:';

/** A refusal in this feature's own words: the shared messages talk about
 * collections files and about opening the library. */
function importError(e: BackendError, t: TFunction): string {
  if (e.code === 'import-format') {
    return e.detail?.startsWith(WINDOWS_NAME)
      ? t('backup.windowsName', { name: e.detail.slice(WINDOWS_NAME.length) })
      : t('backup.badFile');
  }
  if (e.code === 'library-newer') return t('backup.newer');
  return t(errorKey(e.code), { detail: e.detail ?? '' });
}

/**
 * «Importar biblioteca…» (tanda D §8.6): the file, then a preview of what
 * is in it and where its locations are on this computer. Nothing changes
 * before «Importar»; the toast offers «Deshacer». A refusal shows under
 * the button, with `onNotEmpty` as the way out when the library already
 * has games.
 */
export function ImportLibraryButton({
  label,
  variant = 'outline',
  size,
  disabled = false,
  onNotEmpty,
}: {
  label?: string;
  variant?: ButtonProps['variant'];
  size?: ButtonProps['size'];
  disabled?: boolean;
  /** «Exportar primero». */
  onNotEmpty?: (() => void) | undefined;
}): JSX.Element {
  const t = useT();
  const [preview, setPreview] = useState<LibraryImportPreviewView | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<BackendError | null>(null);

  async function pick() {
    setError(null);
    setBusy(true);
    try {
      const backend = await getBackend();
      const path = await backend.pickFile([LIBRARY_COPY_EXT]);
      if (path) setPreview(await backend.inspectLibraryImport(path));
    } catch (e) {
      setError(toBackendError(e));
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <Button
        variant={variant}
        {...(size ? { size } : {})}
        disabled={disabled || busy}
        loading={busy}
        onClick={() => void pick()}
      >
        <ArchiveRestore aria-hidden />
        {label ?? t('backup.import')}
      </Button>
      {error && (
        <div
          role="alert"
          className="grid basis-full justify-items-start gap-1 text-ui text-cr-danger"
        >
          <p className="m-0 max-w-[64ch] [overflow-wrap:anywhere]">
            {importError(error, t)}
          </p>
          {error.code === 'library-not-empty' && onNotEmpty && (
            <Button
              variant="link"
              size="sm"
              onClick={() => {
                setError(null);
                onNotEmpty();
              }}
            >
              {t('backup.exportFirst')}
            </Button>
          )}
        </div>
      )}
      {preview && (
        <ImportLibraryDialog
          preview={preview}
          onClose={() => setPreview(null)}
        />
      )}
    </>
  );
}

function Count({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div>
      <dt>{label}</dt>
      <dd>{children}</dd>
    </div>
  );
}

function locationState(l: ImportLocationView, t: TFunction): string {
  return l.state === 'found'
    ? t('backup.loc.found', { path: l.path ?? '' })
    : t(`backup.loc.${l.state}`);
}

/** The preview, and «Importar». */
function ImportLibraryDialog({
  preview,
  onClose,
}: {
  preview: LibraryImportPreviewView;
  onClose(): void;
}) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const id = useId();
  const n = new Intl.NumberFormat(locale);
  const replaces = useMyLibraryStore((s) => Boolean(s.home?.library));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const { counts } = preview;

  async function apply() {
    setBusy(true);
    setError(null);
    const store = useMyLibraryStore.getState();
    try {
      const done = await store.applyImport(preview.token);
      onClose();
      toast.success(
        counts.games === 1
          ? t('backup.doneOne')
          : t('backup.done', { count: n.format(counts.games) }),
        {
          duration: UNDO_MS,
          ...(done.offline > 0
            ? {
                description:
                  done.offline === 1
                    ? t('backup.offlineCountOne')
                    : t('backup.offlineCount', {
                        count: n.format(done.offline),
                      }),
              }
            : {}),
          // Without a previous library there is nothing to put back.
          ...(done.aside
            ? {
                action: {
                  label: t('backup.undo'),
                  onClick: () => {
                    void store.undoImport().then(
                      () => toast(t('backup.undone')),
                      (e: unknown) =>
                        toast.error(importError(toBackendError(e), t)),
                    );
                  },
                },
              }
            : {}),
        },
      );
    } catch (e) {
      setError(importError(toBackendError(e), t));
      setBusy(false);
    }
  }

  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onClose()}>
      <DialogContent size="md" aria-describedby={`${id}-from`}>
        <DialogHeader>
          <DialogTitle>
            {t('backup.preview', { name: preview.library_name })}
          </DialogTitle>
        </DialogHeader>
        <DialogBody className="grid gap-4">
          <p id={`${id}-from`} className="m-0 text-ui text-cr-text-secondary">
            {t('backup.exportedOn', {
              date: formatDate(preview.created_at, locale),
              version: preview.app_version,
            })}
          </p>
          <dl className="backup-counts">
            <Count label={t('backup.counts.games')}>
              {n.format(counts.games)}
            </Count>
            <Count label={t('backup.counts.collections')}>
              {n.format(counts.collections)}
            </Count>
            <Count label={t('backup.counts.tags')}>
              {n.format(counts.tags)}
            </Count>
            <Count label={t('backup.counts.art')}>{n.format(counts.art)}</Count>
          </dl>
          {preview.art_bad > 0 && (
            <p className="m-0 text-ui">
              {preview.art_bad === 1
                ? t('backup.artBadOne')
                : t('backup.artBad', { count: n.format(preview.art_bad) })}
            </p>
          )}
          {preview.locations.length > 0 && (
            <section aria-labelledby={`${id}-loc`}>
              <h3 id={`${id}-loc`} className="m-0 text-ui font-semibold">
                {t('backup.locations')}
              </h3>
              <ul className="backup-locations">
                {preview.locations.map((l) => (
                  <li key={l.id}>
                    <span className="backup-locations__name" title={l.label}>
                      {l.label}
                    </span>
                    <span className="backup-locations__games">
                      {l.games === 1
                        ? t('check.nGamesOne')
                        : t('check.nGames', { count: n.format(l.games) })}
                    </span>
                    <span
                      className="backup-locations__state"
                      data-state={l.state}
                    >
                      {locationState(l, t)}
                    </span>
                  </li>
                ))}
              </ul>
            </section>
          )}
          {preview.devices ? (
            <div className="grid gap-0.5 text-ui">
              <p className="m-0 font-semibold">
                {t('backup.devices', { count: n.format(preview.devices) })}
              </p>
              <p className="m-0 text-cr-text-secondary">
                {t('backup.devicesAsk')}
              </p>
            </div>
          ) : (
            <p className="m-0 text-ui">{t('backup.devicesStay')}</p>
          )}
          {replaces && <p className="m-0 text-ui">{t('backup.aside')}</p>}
          {preview.devices_here > 0 && (
            <p className="m-0 text-ui">
              {preview.devices_here === 1
                ? t('backup.devicesAsideOne')
                : t('backup.devicesAside', {
                    count: n.format(preview.devices_here),
                  })}
            </p>
          )}
          {error && (
            <p role="alert" className="ra-block__error">
              {error}
            </p>
          )}
        </DialogBody>
        <DialogFooter>
          <Button variant="outline" disabled={busy} onClick={onClose}>
            {t('backup.cancel')}
          </Button>
          <Button variant="primary" loading={busy} onClick={() => void apply()}>
            {t('backup.confirm')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
