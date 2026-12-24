import { CircleCheck, Undo2 } from 'lucide-react';
import { useContext, type JSX } from 'react';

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
import { useReturnFocus } from '@/components/ui/useReturnFocus';
import { useT } from '@/i18n/useT';
import { errorKey } from '@/ipc/errors';
import type { OrganizeItemOutcome } from '@/ipc/types';
import { counted } from '@/lib/storage';
import { useQuarantineName } from '@/stores/settingsStore';
import { useStorageJobStore } from '@/stores/storageJobStore';

const PAUSES = ['volume-gone', 'disk-full', 'write-denied'];

const placed = (o: OrganizeItemOutcome) =>
  o.status === 'moved' ||
  o.status === 'copied' ||
  o.status === 'copied-not-removed' ||
  o.status === 'quarantined' ||
  o.status === 'trashed';

/** A storage job while it runs, paused, and what it did. */
export function StorageJobDialog(): JSX.Element | null {
  const t = useT();
  const onCloseAutoFocus = useReturnFocus();
  const locale = useContext(LocaleContext);
  const s = useStorageJobStore();
  const folder = useQuarantineName();
  if (!s.job) return null;
  const { job, status, report } = s;
  const n = new Intl.NumberFormat(locale);
  const running = status === 'running';
  const busy = running || status === 'undoing';
  const done = report?.items.filter(placed) ?? [];
  const left = report?.items.filter((o) => !placed(o)) ?? [];
  const inUse = done.flatMap((o) => o.in_use ?? []);
  const notRemoved = done.filter(
    (o) => o.status === 'copied-not-removed' && !o.in_use?.length,
  );
  const reclaim = job.kind === 'reclaim';
  /** Suggestions that were no longer as the last scan saw them. */
  const changed =
    status === 'done' && report && job.asked
      ? job.asked - report.items.length
      : 0;

  const title =
    status === 'undone'
      ? t(reclaim ? 'storage.reclaim.undone' : 'storage.move.undone')
      : status === 'undoing'
        ? t('storage.move.undoing')
        : running
          ? reclaim
            ? t('storage.move.runningReclaim')
            : t('storage.move.running', { to: job.to })
          : status === 'paused'
            ? t('storage.move.onHold')
            : reclaim
              ? done.length === 0
                ? t('storage.reclaim.none')
                : counted(t, 'storage.reclaim.done', done.length, locale)
              : done.length === 0
                ? t('storage.move.movedNone')
                : counted(t, 'storage.move.moved', done.length, locale, {
                    to: job.to,
                  });
  const why = report?.pause_reason ?? '';

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (open) return;
        // A paused one stays in sight, with its «Reanudar».
        if (running || status === 'paused') s.setHidden(true);
        else s.close();
      }}
    >
      <DialogContent
        onCloseAutoFocus={onCloseAutoFocus}
        aria-describedby={undefined}
        hideClose={busy}
      >
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            {status === 'done' && left.length === 0 && (
              <CircleCheck
                aria-hidden
                className="size-5 shrink-0 text-cr-success"
              />
            )}
            {title}
          </DialogTitle>
        </DialogHeader>
        <DialogBody className="grid gap-4 text-ui">
          {busy && (
            <div className="grid gap-2">
              <Progress
                aria-label={title}
                value={
                  running && s.counts && s.counts.total > 0
                    ? Math.round((s.counts.done / s.counts.total) * 100)
                    : null
                }
              />
              <p className="m-0 tabular-nums text-cr-text-secondary">
                {s.stopping
                  ? t('storage.move.stopping')
                  : s.counts && running
                    ? t('storage.move.count', {
                        done: n.format(s.counts.done),
                        total: n.format(s.counts.total),
                      })
                    : t('storage.move.starting')}
              </p>
            </div>
          )}
          {status === 'paused' && report && (
            <p className="m-0">
              {t(reclaim ? 'storage.reclaim.partly' : 'storage.move.partly', {
                done: n.format(done.length),
                total: n.format(done.length + report.resumable_items.length),
                to: job.to,
              })}
            </p>
          )}
          {status === 'paused' && (
            <Alert variant="warning" role="alert">
              <p className="m-0">
                {t(
                  `storage.move.paused.${PAUSES.includes(why) ? why : 'other'}`,
                )}
              </p>
              <p className="m-0 text-cr-text-secondary">
                {t(
                  reclaim
                    ? 'storage.reclaim.pausedNote'
                    : 'storage.move.pausedNote',
                )}
              </p>
            </Alert>
          )}
          {status === 'cancelled' && (
            <p className="m-0">{t('storage.move.stopped')}</p>
          )}
          {status === 'undone' ? (
            <p className="m-0">
              {s.left > 0
                ? counted(t, 'storage.move.undoneLeft', s.left, locale)
                : t(
                    reclaim
                      ? 'storage.reclaim.undoneBody'
                      : 'storage.move.undoneBody',
                  )}
            </p>
          ) : (
            <>
              {reclaim && status === 'done' && done.length > 0 && (
                <p className="m-0">
                  {t(
                    done.some((o) => o.status === 'trashed')
                      ? done.some((o) => o.status === 'quarantined')
                        ? 'storage.reclaim.whenBoth'
                        : 'storage.reclaim.whenTrash'
                      : 'storage.reclaim.whenKept',
                    { folder },
                  )}
                </p>
              )}
              {changed > 0 && (
                <p className="m-0">
                  {counted(t, 'storage.reclaim.changed', changed, locale)}
                </p>
              )}
              {notRemoved.length > 0 && (
                <p className="m-0">
                  {counted(
                    t,
                    'storage.move.notRemoved',
                    notRemoved.length,
                    locale,
                  )}
                </p>
              )}
              {inUse.length > 0 && (
                <ul className="m-0 grid list-none gap-1 p-0">
                  {inUse.map((path) => (
                    <li key={path}>
                      <span className="font-mono">
                        {path.split(/[\\/]/).pop()}
                      </span>
                      {` · ${t('organize.inUse')}`}
                    </li>
                  ))}
                </ul>
              )}
              {!!report?.originals_renamed?.length && (
                <ul className="m-0 grid list-none gap-1 p-0">
                  {report.originals_renamed.map((path) => (
                    <li key={path}>
                      <span className="font-mono">
                        {path.split(/[\\/]/).pop()}
                      </span>
                      {` · ${t('organize.originalRenamed')}`}
                    </li>
                  ))}
                </ul>
              )}
              {!busy && status !== 'paused' && left.length > 0 && (
                <section
                  aria-label={counted(
                    t,
                    'storage.move.notMoved',
                    left.length,
                    locale,
                  )}
                  className="grid gap-1"
                >
                  <h3 className="m-0 text-ui font-semibold">
                    {counted(t, 'storage.move.notMoved', left.length, locale)}
                  </h3>
                  <ul className="storage-refused">
                    {left.map((o) => (
                      <li key={o.item}>
                        <span className="truncate">
                          {job.names.get(o.item) ??
                            o.targets[0]?.split(/[\\/]/).pop() ??
                            n.format(o.item + 1)}
                        </span>
                        <span className="text-cr-text-secondary">
                          {o.status === 'failed'
                            ? t('storage.move.failed', {
                                reason: t(`jobs.error.${o.kind}`),
                              })
                            : t(
                                o.status === 'skipped' &&
                                  o.reason === 'cancelled'
                                  ? 'storage.move.notStarted'
                                  : o.status === 'skipped' &&
                                      o.reason === 'moved-on'
                                    ? 'storage.move.movedOn'
                                    : 'storage.move.skipped',
                              )}
                        </span>
                      </li>
                    ))}
                  </ul>
                </section>
              )}
            </>
          )}
          {s.error && (
            <Alert variant="danger">
              {t(errorKey(s.error.code), { detail: s.error.detail ?? '' })}
            </Alert>
          )}
        </DialogBody>
        <DialogFooter>
          {running && (
            <>
              <Button
                variant="ghost"
                aria-disabled={s.stopping || undefined}
                className="aria-disabled:text-cr-text-disabled"
                onClick={() => !s.stopping && void s.stop()}
              >
                {t('storage.move.stop')}
              </Button>
              <Button onClick={() => s.setHidden(true)}>
                {t('storage.move.background')}
              </Button>
            </>
          )}
          {!busy && (
            <>
              {s.id &&
                status !== 'undone' &&
                (done.length > 0 || status !== 'done') && (
                  <Button variant="outline" onClick={() => void s.undo()}>
                    <Undo2 aria-hidden />
                    {t('storage.move.undo')}
                  </Button>
                )}
              {status === 'paused' ? (
                <Button variant="primary" onClick={() => void s.resume()}>
                  {t('storage.move.resume')}
                </Button>
              ) : (
                <Button variant="primary" onClick={s.close}>
                  {t('storage.move.close')}
                </Button>
              )}
            </>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
