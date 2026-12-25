import { useContext, useEffect, useId, useRef, useState } from 'react';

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
import { Progress } from '@/components/ui/progress';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey, toBackendError, type BackendError } from '@/ipc/errors';
import type {
  CoversProgress,
  LibraryView,
  MisplacedCovers,
  MovedCovers,
} from '@/ipc/types';
import { closeCoversNote } from '@/lib/coversNote';
import {
  MISPLACED_NOTE,
  noteKey,
  type MisplacedLocation,
} from '@/lib/misplaced';
import { counted } from '@/lib/storage';
import { useLibraryStore } from '@/stores/libraryStore';

/**
 * The frontend of this folder does not see some of its pictures: they are
 * in a folder with another name. Closed for good per folder; the toolbar
 * keeps the action.
 */
export function MisplacedCoversNote({
  location,
  onOpen,
  onClose,
}: {
  location: MisplacedLocation;
  onOpen(): void;
  onClose(): void;
}) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const { pictures, profile } = location.misplaced;
  return (
    <Alert
      variant="info"
      className="rounded-none border-b border-b-cr-border"
      action={
        <Button
          variant="link"
          size="sm"
          className="h-auto shrink-0 p-0 text-cr-text"
          onClick={onOpen}
        >
          {t('library.misplaced.see')}
        </Button>
      }
      onDismiss={() => {
        closeCoversNote(noteKey(location), MISPLACED_NOTE);
        onClose();
      }}
    >
      <p className="m-0 max-w-[75ch]">
        {counted(t, 'library.misplaced.note', pictures, locale, {
          frontend: profile,
        })}
      </p>
    </Alert>
  );
}

type Step =
  | { kind: 'offer' }
  | { kind: 'moving'; at: CoversProgress | null; stopping: boolean }
  | { kind: 'done'; result: MovedCovers; undoing: boolean }
  | { kind: 'undone'; kept: number };

/** What would move, the move with its progress, and its undo. */
export function MisplacedCoversDialog({
  view,
  location,
  onClose,
}: {
  view: LibraryView;
  location: MisplacedLocation;
  onClose(): void;
}) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const n = new Intl.NumberFormat(locale);
  const id = useId();
  const content = useRef<HTMLDivElement>(null);
  // The offer as it was opened: once moved, the location has none.
  const [offer] = useState<MisplacedCovers>(location.misplaced);
  const [step, setStep] = useState<Step>({ kind: 'offer' });
  const [error, setError] = useState<Pick<
    BackendError,
    'code' | 'detail'
  > | null>(null);
  const applyPlaces = useLibraryStore((s) => s.applyArtPlaces);
  const busy = step.kind === 'moving' || (step.kind === 'done' && step.undoing);
  const at = { frontend: offer.profile };

  // The button that had the focus is gone: the window keeps it.
  useEffect(() => {
    if (step.kind !== 'offer') content.current?.focus();
  }, [step.kind]);

  async function move() {
    setError(null);
    setStep({ kind: 'moving', at: null, stopping: false });
    let off: (() => void) | undefined;
    try {
      const backend = await getBackend();
      off = await backend.onCoversProgress((p) =>
        setStep((s) => (s.kind === 'moving' ? { ...s, at: p } : s)),
      );
      const result = await backend.moveMisplacedCovers(
        view.generation,
        location.index,
      );
      applyPlaces(view.generation, result.places);
      if (result.stopped)
        setError({
          code: result.stopped.code,
          detail: result.stopped.detail ?? undefined,
        });
      setStep({ kind: 'done', result, undoing: false });
    } catch (e) {
      setError(toBackendError(e));
      setStep({ kind: 'offer' });
    } finally {
      off?.();
    }
  }

  async function stop() {
    setStep((s) => (s.kind === 'moving' ? { ...s, stopping: true } : s));
    await (await getBackend()).cancelMisplacedCovers();
  }

  async function undo(result: MovedCovers) {
    if (!result.job) return;
    setError(null);
    setStep({ kind: 'done', result, undoing: true });
    try {
      const backend = await getBackend();
      const undone = await backend.organizeUndo(result.job, false);
      const kept = undone.report.reduce(
        (sum, r) => sum + r.skipped_modified.length + r.skipped_occupied.length,
        0,
      );
      setStep({ kind: 'undone', kept });
      applyPlaces(
        view.generation,
        await backend.refreshArtPlaces(view.generation),
      );
    } catch (e) {
      setError(toBackendError(e));
      setStep((s) => (s.kind === 'done' ? { ...s, undoing: false } : s));
    }
  }

  return (
    <Dialog open onOpenChange={(open) => !open && !busy && onClose()}>
      <DialogContent
        size="md"
        ref={content}
        hideClose={busy}
        aria-describedby={`${id}-what`}
      >
        <DialogHeader>
          <DialogTitle>{t('library.misplaced.title', at)}</DialogTitle>
        </DialogHeader>
        <DialogBody className="grid content-start gap-4">
          {step.kind === 'offer' && (
            <>
              <dl className="m-0 grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1.5">
                <dt className="text-cr-text-secondary">
                  {t('library.misplaced.from')}
                </dt>
                <dd className="m-0 break-words font-mono text-caption leading-5">
                  {offer.from}
                </dd>
                <dt className="text-cr-text-secondary">
                  {t('library.misplaced.to')}
                </dt>
                <dd className="m-0 break-words font-mono text-caption leading-5">
                  {offer.to}
                </dd>
              </dl>
              {offer.more_folders > 0 && (
                <p className="m-0 tabular-nums">
                  {counted(
                    t,
                    'library.misplaced.more',
                    offer.more_folders,
                    locale,
                  )}
                </p>
              )}
              <p id={`${id}-what`} className="m-0 max-w-[65ch] tabular-nums">
                {t('library.misplaced.what', {
                  pictures: counted(
                    t,
                    'library.misplaced.pictures',
                    offer.pictures,
                    locale,
                  ),
                  games: counted(
                    t,
                    'library.misplaced.games',
                    offer.games,
                    locale,
                  ),
                })}
              </p>
              {offer.fitted && (
                <p className="m-0 max-w-[65ch]">
                  {t('library.misplaced.fitted', at)}
                </p>
              )}
              {offer.left > 0 && (
                <p className="m-0 max-w-[65ch] tabular-nums">
                  {counted(t, 'library.misplaced.left', offer.left, locale)}
                </p>
              )}
              <p className="m-0 max-w-[65ch] text-cr-text-secondary">
                {t('library.misplaced.untested')}
              </p>
            </>
          )}
          {step.kind === 'moving' && (
            <div id={`${id}-what`} className="grid gap-2">
              <Progress
                value={step.at?.done ?? null}
                max={step.at?.total || 1}
                aria-label={t('library.misplaced.title', at)}
              />
              <p className="m-0 tabular-nums">
                {step.at
                  ? t('library.misplaced.progress', {
                      done: n.format(step.at.done),
                      total: n.format(step.at.total),
                    })
                  : t('library.misplaced.preparing')}
              </p>
            </div>
          )}
          {step.kind === 'done' && (
            <div id={`${id}-what`} role="status" className="grid gap-2">
              <p className="m-0 font-medium tabular-nums">
                {counted(
                  t,
                  'library.misplaced.moved',
                  step.result.moved,
                  locale,
                )}
              </p>
              {step.result.left > 0 && (
                <p className="m-0 max-w-[65ch] tabular-nums">
                  {counted(
                    t,
                    'library.misplaced.stayed',
                    step.result.left,
                    locale,
                  )}
                </p>
              )}
              {step.result.moved > 0 && (
                <p className="m-0 max-w-[65ch] text-cr-text-secondary">
                  {t('library.misplaced.untested')}
                </p>
              )}
            </div>
          )}
          {step.kind === 'done' && step.undoing && (
            <Progress
              value={null}
              aria-label={t('library.misplaced.undoing')}
            />
          )}
          {step.kind === 'undone' && (
            <div id={`${id}-what`} role="status" className="grid gap-2">
              <p className="m-0">{t('library.misplaced.undone')}</p>
              {step.kept > 0 && (
                <p className="m-0 tabular-nums">
                  {counted(t, 'library.misplaced.kept', step.kept, locale)}
                </p>
              )}
            </div>
          )}
          {error && (
            <Alert variant="danger">
              {t(errorKey(error.code), { detail: error.detail ?? '' })}
            </Alert>
          )}
        </DialogBody>
        <DialogFooter>
          {step.kind === 'offer' && (
            <>
              <Button variant="outline" onClick={onClose}>
                {t('library.misplaced.notNow')}
              </Button>
              <Button variant="primary" onClick={() => void move()}>
                {counted(t, 'library.misplaced.move', offer.pictures, locale)}
              </Button>
            </>
          )}
          {step.kind === 'moving' && (
            <Button
              variant="outline"
              disabled={step.stopping}
              onClick={() => void stop()}
            >
              {t('library.misplaced.stop')}
            </Button>
          )}
          {step.kind === 'done' && (
            <>
              {step.result.job !== null && (
                <Button
                  variant="outline"
                  disabled={step.undoing}
                  onClick={() => void undo(step.result)}
                >
                  {t('library.misplaced.undo')}
                </Button>
              )}
              <Button
                variant="primary"
                disabled={step.undoing}
                onClick={onClose}
              >
                {t('library.misplaced.close')}
              </Button>
            </>
          )}
          {step.kind === 'undone' && (
            <Button variant="primary" onClick={onClose}>
              {t('library.misplaced.close')}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
