import { CircleCheck } from 'lucide-react';
import { useContext, useEffect, useState, type JSX } from 'react';

import { Button } from '@/components/ui/button';
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { Progress } from '@/components/ui/progress';
import { Spinner } from '@/components/ui/spinner';
import { LocaleContext } from '@/i18n/core';
import { useReturnFocus } from '@/components/ui/useReturnFocus';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey, toBackendError } from '@/ipc/errors';
import type { LocationProblems, ProblemFile } from '@/ipc/types';
import { formatDecimalSize } from '@/lib/format';
import { counted } from '@/lib/storage';
import { useCheckStore } from '@/stores/checkStore';

/** Files listed before «y N más». */
const SHOWN = 200;

/**
 * «Verificar» (S27): the location is read again, then what is missing and
 * what changed. The content check is the library's, for this location.
 */
export function VerifyDialog({
  id,
  name,
  onClose,
  onRead,
}: {
  id: string;
  name: string;
  onClose(): void;
  /** The location was read: its figures may have changed. */
  onRead(): void;
}): JSX.Element {
  const t = useT();
  const onCloseAutoFocus = useReturnFocus();
  const [found, setFound] = useState<LocationProblems | null>(null);
  const [error, setError] = useState<string | null>(null);
  const running = useCheckStore((s) => s.running);

  useEffect(() => {
    let live = true;
    void (async () => {
      try {
        const p = await (await getBackend()).locationProblems(id);
        if (!live) return;
        setFound(p);
        onRead();
      } catch (e) {
        const err = toBackendError(e);
        if (live) setError(t(errorKey(err.code), { detail: err.detail ?? '' }));
      }
    })();
    return () => {
      live = false;
    };
    // Read once, when it opens.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);

  async function checkContent() {
    setError(null);
    try {
      await useCheckStore
        .getState()
        .start(
          { kind: 'location', id },
          { integrity: true, ra: false, downloadDats: true },
        );
    } catch (e) {
      const err = toBackendError(e);
      setError(t(errorKey(err.code), { detail: err.detail ?? '' }));
    }
  }

  const clean =
    found && found.missing.length === 0 && found.changed.length === 0;
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent
        onCloseAutoFocus={onCloseAutoFocus}
        size="lg"
        aria-describedby={undefined}
      >
        <DialogHeader>
          <DialogTitle>{t('storage.verifyDialog.title', { name })}</DialogTitle>
        </DialogHeader>
        <DialogBody className="grid gap-5">
          {!found && !error && (
            <p role="status" className="m-0 flex items-center gap-2.5 text-ui">
              <Spinner size="sm" decorative />
              {t('storage.verifyDialog.reading', { name })}
            </p>
          )}
          {clean && (
            <div role="status" className="flex items-start gap-2.5">
              <CircleCheck
                aria-hidden
                className="mt-0.5 size-4 shrink-0 text-cr-success"
              />
              <div className="grid gap-0.5 text-ui">
                <strong>{t('storage.verifyDialog.ok')}</strong>
                <span className="text-cr-text-secondary">
                  {t('storage.verifyDialog.okBody')}
                </span>
              </div>
            </div>
          )}
          {found && (
            <>
              <Files kind="missing" files={found.missing} />
              <Files kind="changed" files={found.changed} />
            </>
          )}
          {error && (
            <p role="alert" className="m-0 text-ui text-cr-danger">
              {error}
            </p>
          )}
          {found && <Content running={running} />}
        </DialogBody>
        <DialogFooter>
          {found && !running && (
            <Button variant="outline" onClick={() => void checkContent()}>
              {t('storage.verifyDialog.content')}
            </Button>
          )}
          {running && (
            <Button
              variant="outline"
              disabled={running.cancelling}
              onClick={() => void useCheckStore.getState().cancel()}
            >
              {t('storage.verifyDialog.stop')}
            </Button>
          )}
          <Button variant="primary" onClick={onClose}>
            {t('storage.verifyDialog.close')}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function Content({
  running,
}: {
  running: ReturnType<typeof useCheckStore.getState>['running'];
}): JSX.Element {
  const t = useT();
  const locale = useContext(LocaleContext);
  if (!running)
    return (
      <p className="m-0 max-w-[65ch] text-ui text-cr-text-secondary">
        {t('storage.verifyDialog.contentHint')}
      </p>
    );
  const n = new Intl.NumberFormat(locale);
  const text =
    running.total > 0
      ? t('storage.verifyDialog.contentRunning', {
          done: n.format(running.done),
          total: n.format(running.total),
        })
      : t('storage.verifyDialog.contentStarting');
  return (
    <div className="grid gap-1.5 text-ui tabular-nums">
      <span>{text}</span>
      <Progress
        size="sm"
        aria-label={t('storage.verifyDialog.content')}
        value={
          running.total > 0
            ? Math.round((running.done / running.total) * 100)
            : null
        }
      />
    </div>
  );
}

function Files({
  kind,
  files,
}: {
  kind: 'missing' | 'changed';
  files: readonly ProblemFile[];
}): JSX.Element | null {
  const t = useT();
  const locale = useContext(LocaleContext);
  if (files.length === 0) return null;
  const title = counted(
    t,
    `storage.verifyDialog.${kind}`,
    files.length,
    locale,
  );
  return (
    <section aria-label={title} className="grid gap-1.5">
      <h3 className="m-0 text-ui font-semibold">{title}</h3>
      <p className="m-0 text-ui text-cr-text-secondary">
        {t(`storage.verifyDialog.${kind}Hint`)}
      </p>
      <ul className="storage-files">
        {files.slice(0, SHOWN).map((f) => (
          <li key={f.rel_path}>
            <span className="truncate" title={f.title}>
              {f.title}
            </span>
            <span
              className="truncate font-mono text-caption text-cr-text-secondary"
              title={f.rel_path}
            >
              {f.rel_path}
            </span>
            <span className="whitespace-nowrap tabular-nums text-cr-text-secondary">
              {formatDecimalSize(f.size, locale)}
            </span>
          </li>
        ))}
      </ul>
      {files.length > SHOWN && (
        <p className="m-0 text-ui text-cr-text-secondary">
          {t('storage.verifyDialog.more', {
            n: new Intl.NumberFormat(locale).format(files.length - SHOWN),
          })}
        </p>
      )}
    </section>
  );
}
