import { Download, Undo2 } from 'lucide-react';
import {
  Fragment,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react';

import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert';
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  AlertDialogTrigger,
} from '@/components/ui/alert-dialog';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import {
  Dialog,
  DialogBody,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { WorkReadout } from '@/components/progress/WorkReadout';
import { Tip } from '@/components/library/Tip';
import { LocaleContext } from '@/i18n/core';
import { useRichT } from '@/i18n/rich';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import { errorKey, toBackendError, type BackendError } from '@/ipc/errors';
import type {
  BroughtBack,
  ExportFormat,
  JobHistoryItem,
  JobItemView,
  LibraryView,
  AskedId,
  StructureUndo,
} from '@/ipc/types';
import { BroughtOut } from '@/components/devices/copy/BringEnd';
import { CopyHistory } from '@/components/devices/copy/CopyHistory';
import { copiedText } from '@/components/devices/copy/copyText';
import { foldHistory, type HistoryRow } from '@/lib/jobHistory';
import { couldNotSearch, partlyFinished, written } from '@/lib/fillOutcome';
import { undoCounts } from '@/components/organize/undoCounts';
import { useRate } from '@/hooks/useRate';
import { etaKey, etaSeconds } from '@/lib/rate';
import { isRunning, useJobStore } from '@/stores/jobStore';
import { useLibraryStore } from '@/stores/libraryStore';
import { useDedupeStore } from '@/stores/dedupeStore';
import { useNavStore, WHOLE_LIBRARY } from '@/stores/navStore';
import { useViewStore } from '@/stores/viewStore';
import { counted } from '@/lib/storage';
import { cn } from '@/lib/utils';
import { useStorageJobStore } from '@/stores/storageJobStore';
import { useOrganizeStore } from '@/stores/organizeStore';

import { FillOutcome, OutcomeActions } from './FillOutcome';
import { FillScene } from './FillScene';
import { spokenSource } from './fillSources';
import { JobResult, ResultActions } from './JobResult';
import { CataloguesDown, SourcesDown } from './SourcesDown';

/** Covers done before a rate or a time left shows (spec §6.4, D12). */
const RATE_MIN_DONE = 5;
/** How long the run must last first: covers come in bursts, not a stream. */
const RATE_MIN_SPAN_MS = 20_000;

export function JobsPanel({
  view,
  onClose,
}: {
  view: LibraryView;
  onClose(): void;
}) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const n = useMemo(() => new Intl.NumberFormat(locale), [locale]);
  const dates = useMemo(
    () =>
      new Intl.DateTimeFormat(locale, {
        dateStyle: 'medium',
        timeStyle: 'short',
      }),
    [locale],
  );
  const job = useJobStore((s) => s.job);
  const progress = useJobStore((s) => s.progress);
  const stage = useJobStore((s) => s.stage);
  const history = useJobStore((s) => s.history);
  const lastUndo = useJobStore((s) => s.lastUndo);
  const error = useJobStore((s) => s.error);
  const pending = useJobStore((s) => s.pending);
  const resume = useJobStore((s) => s.resume);
  const skipLocation = useJobStore((s) => s.skipLocation);
  const cancel = useJobStore((s) => s.cancel);
  const undoLast = useJobStore((s) => s.undoLast);
  const loadHistory = useJobStore((s) => s.loadHistory);
  const exportReport = useJobStore((s) => s.exportReport);
  const [confirming, setConfirming] = useState(false);
  const keepRef = useRef<HTMLButtonElement>(null);
  const undoRef = useRef<HTMLButtonElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const undoTitleRef = useRef<HTMLHeadingElement>(null);
  const wasConfirming = useRef(false);
  const [failed, setFailed] = useState<{
    job: number;
    items: JobItemView[];
  } | null>(null);
  const [saved, setSaved] = useState<string | null>(null);
  /** The organise job whose undo awaits confirmation, in its history row. */
  const [organizeConfirm, setOrganizeConfirm] = useState<string | null>(null);
  const [organizeBusy, setOrganizeBusy] = useState(false);
  const [organizeUndo, setOrganizeUndo] = useState<{
    job: string;
    done: { restored: number; modified: number } | null;
    /** Copies a dedupe undo could not bring back from the Trash. */
    lost: string[];
    /** What had come from a device, and left with it. */
    brought?: BroughtBack[] | undefined;
    error: BackendError | null;
  } | null>(null);
  /** «Deshacer las carpetas creadas» of a structure row, by job. */
  const [structureUndone, setStructureUndone] = useState<
    Record<string, StructureUndo>
  >({});
  const folded = useMemo(() => foldHistory(history), [history]);
  /** A drive-left pause of a library location (A.2 D57): «Reanudar»
   * waits until the refreshed view shows that location connected. */
  const away = job?.paused?.kind === 'volume' ? job.paused.location : undefined;
  const awayOnline =
    away !== undefined &&
    view.locations.some((l) => l.id === away.id && l.state === 'online');
  /** An organise undo moved ROMs: the open library rescans on close. */
  const moved = useRef(false);
  const running = isRunning(job);
  const jobId = job?.id ?? null;
  const state = job?.state ?? null;
  // What is being written now is the current job above: its journal is not
  // closed yet, which in the history would read as a job that stopped.
  const newest = folded[0];
  const open =
    running &&
    state !== 'gathering' &&
    newest?.kind === 'fill' &&
    !newest.complete &&
    !newest.undone;
  const rows = open ? folded.slice(1) : folded;
  const tr = useRichT();
  const p = progress && job && progress.job === job.id ? progress : null;
  const rate = useRate(running ? jobId : null, p?.done ?? null, {
    minSpanMs: RATE_MIN_SPAN_MS,
  });
  /** What it did so far says nothing about how it ends. */
  const result = running ? null : (job?.result ?? null);
  /** Nobody online could answer, and nothing was written. */
  const unsearched = job !== null && couldNotSearch(job);
  const amount =
    p && p.asking === undefined && p.total > 0
      ? {
          phase: t(`jobs.phase.${p.phase}`),
          done: n.format(Math.min(p.done + 1, p.total)),
          total: n.format(p.total),
        }
      : null;
  // The panel only shows this block while running, so a paused job has
  // neither rate nor time left (its hook goes idle too).
  const timed =
    running && p !== null && p.done >= RATE_MIN_DONE && rate !== null;
  const left = timed && p ? etaSeconds(p.total - p.done, rate) : null;
  const eta = left === null ? null : etaKey(left);
  /** Its picture. Once it ends, only that of what it wrote. */
  const phase =
    state === 'gathering'
      ? 'gather'
      : state === 'paused'
        ? job?.paused?.phase
        : 'apply';
  const scene =
    stage?.job === jobId && stage?.phase === phase && !unsearched
      ? stage
      : null;
  const readout = running && (
    <WorkReadout
      bar={{
        max: p?.total || 1,
        value: Math.min(p?.done ?? 0, p?.total || 1),
        slots: 12,
      }}
      label={t('jobs.progressLabel')}
      {...(amount
        ? {
            amount: tr('jobs.progress', amount, ['done', 'total']),
            amountText: t('jobs.progress', amount),
          }
        : {})}
      {...(timed && p
        ? {
            rate: (
              <span>
                {tr('progress.perMinute', {
                  n: n.format(Math.round(rate * 60)),
                })}
              </span>
            ),
            eta: eta ? <span>{t(eta.key, eta.vars)}</span> : null,
          }
        : {})}
    />
  );
  const finished =
    state === 'done' ||
    state === 'paused' ||
    state === 'cancelled' ||
    state === 'failed';

  useEffect(() => {
    void loadHistory();
  }, [loadHistory, state]);

  useEffect(() => {
    if (jobId === null || !finished) return;
    let alive = true;
    void getBackend()
      .then((b) => b.fillJobItems(jobId, 'failed'))
      .then(
        (items) => alive && setFailed({ job: jobId, items }),
        () => alive && setFailed({ job: jobId, items: [] }),
      );
    return () => {
      alive = false;
    };
  }, [jobId, finished]);

  // The focused button unmounts when the confirmation toggles: hand focus over
  // so keyboard and screen reader users stay inside the dialog.
  useEffect(() => {
    if (confirming) keepRef.current?.focus();
    else if (wasConfirming.current) {
      const back = undoRef.current;
      if (back && !back.disabled) back.focus();
      else undoTitleRef.current?.focus();
    }
    wasConfirming.current = confirming;
  }, [confirming]);

  const errors = finished && failed?.job === jobId ? failed.items : [];
  // Rust refuses while paused and only undoes jobs on pictures of the
  // open library (an organise job is undone from its history row below, which
  // checks later jobs first).
  const ours = (h: JobHistoryItem) =>
    h.root === view.root ||
    (h.location !== undefined &&
      view.locations.some((l) => l.id === h.location?.id));
  /** The job «Undo last job» takes back: the newest one on pictures. */
  const last = history.find(
    (h) => !h.undone && ours(h) && (h.kind === 'fill' || h.kind === 'covers'),
  );
  const canUndo = !running && job?.state !== 'paused' && last !== undefined;

  // Journal headers come from disk and may be empty or garbage.
  function when(createdAt: string) {
    const d = new Date(createdAt);
    return Number.isNaN(d.getTime()) ? t('jobs.unknownDate') : dates.format(d);
  }

  async function exportJob(format: ExportFormat) {
    const name = await exportReport(format);
    if (name) setSaved(name);
  }

  /** An interrupted organise job resumes on the organise screen; a
   * duplicates one on the duplicates screen of its library. */
  function resumeOrganize(h: JobHistoryItem) {
    if (h.kind === 'dedupe') {
      const at = view.library ? WHOLE_LIBRARY : h.root;
      void useDedupeStore.getState().resumeJob(h.job, at);
      useNavStore.getState().openDuplicates(at);
      return;
    }
    if (h.moved || h.reclaimed !== undefined) {
      onClose();
      void useStorageJobStore.getState().resume(h);
      return;
    }
    void useOrganizeStore.getState().resumeJob(h.job, h.root);
    useNavStore.getState().openOrganize(h.root);
  }

  async function undo() {
    setConfirming(false);
    await undoLast(view.generation);
  }

  /** Organise spec §4.3: an organise job is also undone later from the
   * history; newer jobs that wrote under it are listed first. */
  async function undoOrganize(job: string, includeLater: boolean) {
    setOrganizeConfirm(null);
    setOrganizeBusy(true);
    try {
      const b = await getBackend();
      const result = await b.organizeUndo(job, includeLater);
      const undone = history.find((h) => h.job === job);
      const all = [...(undone ? [undone] : []), ...result.later_jobs];
      // Only pictures went back: the games are where they were.
      if (
        undone?.kind === 'covers' &&
        all.every((h) => h.kind === 'covers' || h.kind === 'fill')
      )
        useLibraryStore
          .getState()
          .applyArtPlaces(
            view.generation,
            await b.refreshArtPlaces(view.generation),
          );
      else moved.current = true;
      // Its copies are back: the toolbar's count no longer holds.
      for (const h of all)
        if (h.kind === 'dedupe') useDedupeStore.getState().forgetCount(h.root);
      setOrganizeUndo({
        job,
        done: undoCounts(result),
        // Organise archives the Trash lost keep their extracted files
        // (the organise screen says so); dedupe copies are just gone.
        lost:
          history.find((h) => h.job === job)?.kind === 'dedupe'
            ? result.report.flatMap((r) => r.archive_lost)
            : [],
        brought: result.brought,
        error: null,
      });
      await loadHistory();
    } catch (e) {
      setOrganizeUndo({ job, done: null, lost: [], error: toBackendError(e) });
    } finally {
      setOrganizeBusy(false);
    }
  }

  /** A history row's kind; an Extras job names its game (extras D10). */
  function kindLabel(h: JobHistoryItem) {
    if (h.device) return copiedText(t, h.device, locale);
    if (h.moved)
      return counted(t, 'jobs.moved', h.moved.games, locale, {
        from: h.moved.from,
        to: h.moved.to,
      });
    if (h.reclaimed !== undefined)
      return counted(t, 'jobs.reclaimed', h.reclaimed, locale);
    return h.kind === 'extras' && h.game
      ? t('jobs.extrasOf', { game: h.game })
      : t(`jobs.kind.${h.kind}`);
  }

  /** Removes the empty system folders a «Empiezo de cero» made (D51). */
  async function undoStructure(h: HistoryRow) {
    setOrganizeBusy(true);
    try {
      const undone = await (await getBackend()).undoLibraryStructure(h.job);
      setStructureUndone((m) => ({ ...m, [h.job]: undone }));
      await loadHistory();
    } catch (e) {
      setOrganizeUndo({
        job: h.job,
        done: null,
        lost: [],
        error: toBackendError(e),
      });
    } finally {
      setOrganizeBusy(false);
    }
  }

  /** The undo of a history row that is not a fill, as a label or a title. */
  function undoText(h: JobHistoryItem, part: 'label' | 'title') {
    const date = when(h.created_at);
    if (h.kind === 'extras')
      return h.game
        ? t(`jobs.extrasUndo.${part}Of`, { game: h.game, date })
        : t(`jobs.extrasUndo.${part}`, { date });
    if (h.kind === 'covers') return t(`jobs.coversUndo.${part}`, { date });
    if (h.kind === 'bring') return t(`jobs.broughtUndo.${part}`, { date });
    if (part === 'label')
      return t(
        h.kind === 'dedupe'
          ? 'jobs.dedupeUndo.label'
          : 'jobs.organizeUndo.label',
        { date },
      );
    return h.kind === 'dedupe'
      ? t('dedupe.undo.title', { count: n.format(h.entries) })
      : t('jobs.organizeUndo.title', { date });
  }

  function laterJobs(detail: string | undefined) {
    return (detail ?? '')
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean)
      .map((id) => {
        const h = history.find((x: JobHistoryItem) => x.job === id);
        return h
          ? t('organize.undo.laterJob', {
              kind: kindLabel(h),
              date: when(h.created_at),
            })
          : id;
      })
      .join(', ');
  }

  /** The same fill again, followed where it was asked for. */
  async function searchAgain() {
    if (await useJobStore.getState().repeat())
      useViewStore.getState().setOverlay('wizard');
  }

  /** Asks first; the dry run is shown again before anything is written. */
  async function searchPending(sources: readonly AskedId[]) {
    if (await useJobStore.getState().repeatPending(sources))
      useViewStore.getState().setOverlay('wizard');
  }

  function close() {
    if (moved.current) {
      moved.current = false;
      void useLibraryStore.getState().open(view.root, view.profile.id);
    }
    onClose();
  }

  return (
    <Dialog open onOpenChange={(open) => !open && close()}>
      <DialogContent
        size="lg"
        hideClose
        // It is centred: with a job, its height is not that of its content,
        // or everything in it would move as the job goes.
        className={cn(job && 'h-[calc(100dvh-48px)] max-h-[640px]')}
        aria-describedby={undefined}
        ref={contentRef}
        // Focus the dialog itself, as before: the first button may be Cancel.
        onOpenAutoFocus={(ev) => {
          ev.preventDefault();
          contentRef.current?.focus();
        }}
      >
        <DialogHeader>
          <DialogTitle>{t('jobs.title')}</DialogTitle>
        </DialogHeader>
        <DialogBody className="grid content-start gap-5 [scrollbar-gutter:stable]">
          {job ? (
            <section aria-labelledby="jobs-current" className="grid gap-2.5">
              {/* Above everything that comes and goes while it runs, so
                  that a click on Cancel never misses it. */}
              <div className="flex min-h-7 items-center justify-between gap-4">
                <h3 id="jobs-current" className={sectionTitle}>
                  {t('jobs.current')}
                </h3>
                {(running || state === 'paused') && (
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={pending}
                    onClick={() => void cancel()}
                  >
                    {t('jobs.cancel')}
                  </Button>
                )}
              </div>
              {unsearched ? (
                <FillOutcome
                  job={job}
                  outcome="none"
                  generation={view.generation}
                  title={t('jobs.couldNotSearch')}
                  where="jobs"
                />
              ) : (
                <p
                  role="status"
                  className={cn(
                    'm-0',
                    job.state === 'done' && 'font-semibold text-cr-text',
                  )}
                >
                  {job.state === 'done' && job.result
                    ? counted(
                        t,
                        partlyFinished(job)
                          ? 'jobs.partlyFinished'
                          : 'jobs.finished',
                        written(job),
                        locale,
                      )
                    : t(`jobs.state.${job.state}`)}
                </p>
              )}
              {job.locations.length >= 2 && (
                // Each location's part, in run order (A.2 §24.5).
                <p className="m-0 text-ui font-semibold text-cr-text">
                  {t('jobs.locationsTitle', {
                    kind: t('jobs.kind.fill'),
                    n: n.format(job.locations.length),
                  })}
                </p>
              )}
              {job.locations.length >= 2 && (
                <dl
                  aria-label={t('views.locations')}
                  className="m-0 grid grid-cols-[minmax(0,max-content)_1fr] gap-x-6 gap-y-1 text-ui"
                >
                  {job.locations.map((l, i) => (
                    <Fragment key={l.id ?? i}>
                      <dt className="truncate font-semibold text-cr-text">
                        {l.label}
                      </dt>
                      <dd
                        className={
                          l.state === 'paused'
                            ? 'm-0 text-cr-warning'
                            : 'm-0 text-cr-text-secondary'
                        }
                      >
                        {t(`jobs.partState.${l.state}`)}
                      </dd>
                    </Fragment>
                  ))}
                </dl>
              )}
              {scene && (
                <FillScene
                  stage={scene}
                  stopped={!running}
                  over={!running && state !== 'paused'}
                >
                  {readout}
                </FillScene>
              )}
              {running && (
                <div className="grid gap-2">
                  {!scene && readout}
                  {p?.asking !== undefined && (
                    <p className="m-0 text-ui text-cr-text-secondary">
                      {t('fill.asking', { source: spokenSource(t, p.asking) })}
                    </p>
                  )}
                </div>
              )}
              {job.state === 'paused' && job.paused && (
                <Alert
                  variant="warning"
                  role="alert"
                  action={
                    <>
                      {away && (
                        <Button
                          variant="outline"
                          size="sm"
                          disabled={pending}
                          onClick={() => void skipLocation()}
                        >
                          {t('jobs.skipLocation', { volume: away.label })}
                        </Button>
                      )}
                      {away && !awayOnline ? (
                        // Focusable, with its reason (D57); never resumed
                        // on its own when the drive comes back.
                        <Tip
                          content={t('jobs.resumeNeeds', {
                            volume: away.label,
                          })}
                        >
                          <Button
                            variant="primary"
                            size="sm"
                            aria-disabled
                            className="aria-disabled:opacity-60"
                          >
                            {t('jobs.resume')}
                          </Button>
                        </Tip>
                      ) : (
                        <Button
                          variant="primary"
                          size="sm"
                          disabled={pending}
                          onClick={() => void resume()}
                        >
                          {t('jobs.resume')}
                        </Button>
                      )}
                    </>
                  }
                >
                  {away ? (
                    <AlertTitle>
                      {t('jobs.pause.location', { volume: away.label })}
                    </AlertTitle>
                  ) : (
                    <>
                      <AlertTitle>
                        {t(`jobs.pause.${job.paused.kind}`)}
                      </AlertTitle>
                      <AlertDescription
                        className="truncate"
                        title={job.paused.detail}
                      >
                        {job.paused.detail}
                      </AlertDescription>
                    </>
                  )}
                </Alert>
              )}
              {job.error && (
                <Alert variant="danger">
                  {t('jobs.failed', { detail: job.error })}
                </Alert>
              )}
              {/* The counts of a result say it by themselves, and a pause is
                  said alone: the search goes on after it. */}
              {job.state !== 'paused' &&
                !unsearched &&
                (result ? (
                  <CataloguesDown plan={job.plan} />
                ) : (
                  <SourcesDown plan={job.plan} />
                ))}
              {result && !unsearched && (
                <JobResult
                  job={job}
                  generation={view.generation}
                  firstError={
                    errors.find((i) => i.outcome?.error !== 'no-art')?.outcome
                      ?.error ?? null
                  }
                />
              )}
              {errors.length > 0 && (
                <ul
                  className="job-errors"
                  aria-label={t('jobs.errors', { n: n.format(errors.length) })}
                >
                  {errors.map((i) => (
                    <li key={i.index}>
                      <span className="truncate" title={i.name}>
                        {i.name}
                      </span>
                      <span className="hint" title={i.outcome?.message ?? ''}>
                        {t(`art.media.${i.media}`)} ·{' '}
                        {i.outcome?.error
                          ? t(`jobs.error.${i.outcome.error}`)
                          : t('jobs.unknownError')}
                      </span>
                    </li>
                  ))}
                </ul>
              )}
              {result && (
                <div className="flex flex-wrap gap-2">
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={() => void exportJob('csv')}
                  >
                    <Download aria-hidden />
                    {t('jobs.exportCsv')}
                  </Button>
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={() => void exportJob('json')}
                  >
                    <Download aria-hidden />
                    {t('jobs.exportJson')}
                  </Button>
                </div>
              )}
              {saved && (
                <p className="hint">{t('reports.saved', { name: saved })}</p>
              )}
            </section>
          ) : (
            <p className="m-0">{t('jobs.none')}</p>
          )}
          <section aria-labelledby="jobs-undo" className="grid gap-2.5">
            <h3
              id="jobs-undo"
              className={sectionTitle}
              ref={undoTitleRef}
              tabIndex={-1}
            >
              {t('jobs.undoTitle')}
            </h3>
            {confirming ? (
              <Alert
                variant="warning"
                role="group"
                aria-labelledby="jobs-undo-confirm"
                action={
                  <>
                    <Button
                      ref={keepRef}
                      variant="ghost"
                      size="sm"
                      onClick={() => setConfirming(false)}
                    >
                      {t('jobs.undoNo')}
                    </Button>
                    <Button
                      variant="destructive"
                      size="sm"
                      disabled={pending}
                      onClick={() => void undo()}
                    >
                      {t('jobs.undoYes')}
                    </Button>
                  </>
                }
              >
                <p id="jobs-undo-confirm" className="m-0">
                  {t(
                    last?.kind === 'covers'
                      ? 'jobs.undoMoveConfirm'
                      : 'jobs.undoConfirm',
                  )}
                </p>
              </Alert>
            ) : (
              <div>
                <Button
                  ref={undoRef}
                  variant="outline"
                  disabled={!canUndo || pending}
                  onClick={() => setConfirming(true)}
                >
                  <Undo2 aria-hidden />
                  {t('jobs.undo')}
                </Button>
              </div>
            )}
            {lastUndo && (
              <p role="status" className="m-0">
                {t('jobs.undone', {
                  removed: n.format(lastUndo.removed),
                  restored: n.format(lastUndo.restored),
                  kept: n.format(lastUndo.kept),
                })}
              </p>
            )}
          </section>
          <section aria-labelledby="jobs-history" className="grid gap-2.5">
            <h3 id="jobs-history" className={sectionTitle}>
              {t('jobs.history')}
            </h3>
            {rows.length === 0 ? (
              <p className="hint">{t('jobs.noHistory')}</p>
            ) : (
              <ul className="history-list" aria-labelledby="jobs-history">
                {rows.map((h) => (
                  <li key={h.group ?? h.job} className="items-center">
                    <span className="flex min-w-0 flex-col">
                      <span>{kindLabel(h)}</span>
                      {h.locations >= 2 ? (
                        <span className="text-caption text-cr-text-secondary">
                          {t('jobs.historyLocations', {
                            n: n.format(h.locations),
                          })}
                        </span>
                      ) : h.location && view.locations.length >= 2 ? (
                        <span className="truncate text-caption text-cr-text-secondary">
                          {h.location.label}
                        </span>
                      ) : null}
                    </span>
                    <span>{when(h.created_at)}</span>
                    <span className="tabular-nums">
                      {/* A copy says how many games at the start. */}
                      {h.device
                        ? null
                        : h.entries === 1
                          ? t('jobs.file')
                          : t('jobs.files', { n: n.format(h.entries) })}
                    </span>
                    {h.undone ? (
                      <Badge variant="neutral">{t('jobs.undoneBadge')}</Badge>
                    ) : h.complete ? (
                      <Badge variant="success">{t('jobs.complete')}</Badge>
                    ) : h.kind !== 'fill' && h.kind !== 'structure' ? (
                      <Badge variant="warning">
                        {t('organize.interrupted')}
                      </Badge>
                    ) : (
                      <Badge variant="warning">{t('jobs.incomplete')}</Badge>
                    )}
                    <span className="flex flex-wrap justify-end gap-1">
                      {h.kind === 'structure' &&
                        !h.undone &&
                        h.undoable &&
                        !structureUndone[h.job] && (
                          <Button
                            variant="outline"
                            size="sm"
                            disabled={running || organizeBusy}
                            onClick={() => void undoStructure(h)}
                          >
                            <Undo2 aria-hidden />
                            {t('onboard.done.undo')}
                          </Button>
                        )}
                      {structureUndone[h.job] && (
                        <span className="text-caption text-cr-text-secondary">
                          {t('onboard.done.undone', {
                            n: n.format(structureUndone[h.job]!.removed),
                          })}
                        </span>
                      )}
                      {h.kind !== 'fill' &&
                        h.kind !== 'structure' &&
                        // An Extras change is undone or kept, never resumed.
                        h.kind !== 'extras' &&
                        h.kind !== 'covers' &&
                        h.kind !== 'device' &&
                        h.kind !== 'bring' &&
                        !h.complete &&
                        !h.undone &&
                        h.undoable && (
                          <Button
                            variant="outline"
                            size="sm"
                            disabled={running}
                            onClick={() => resumeOrganize(h)}
                          >
                            {t('organize.resume')}
                          </Button>
                        )}
                      {h.kind !== 'fill' &&
                        h.kind !== 'structure' &&
                        h.kind !== 'device' &&
                        // The one of a device is undone below.
                        (h.kind !== 'bring' || h.device?.id === null) &&
                        !h.undone &&
                        h.undoable && (
                          <AlertDialog
                            open={organizeConfirm === h.job}
                            onOpenChange={(on) =>
                              setOrganizeConfirm(on ? h.job : null)
                            }
                          >
                            <AlertDialogTrigger asChild>
                              <Button
                                variant="outline"
                                size="sm"
                                disabled={running || organizeBusy}
                                aria-label={undoText(h, 'label')}
                              >
                                <Undo2 aria-hidden />
                                {t('organize.undo.action')}
                              </Button>
                            </AlertDialogTrigger>
                            <AlertDialogContent>
                              <AlertDialogHeader>
                                <AlertDialogTitle>
                                  {undoText(h, 'title')}
                                </AlertDialogTitle>
                                <AlertDialogDescription>
                                  {t(
                                    h.kind === 'bring'
                                      ? 'jobs.broughtUndo.confirm'
                                      : 'jobs.organizeUndo.confirm',
                                  )}
                                </AlertDialogDescription>
                              </AlertDialogHeader>
                              <AlertDialogFooter>
                                <AlertDialogCancel>
                                  {t('jobs.undoNo')}
                                </AlertDialogCancel>
                                <AlertDialogAction
                                  variant="destructive"
                                  disabled={running || organizeBusy}
                                  onClick={() =>
                                    void undoOrganize(h.job, false)
                                  }
                                >
                                  {h.entries > 0 && h.kind !== 'bring'
                                    ? t(
                                        h.kind === 'dedupe'
                                          ? 'dedupe.undo.action'
                                          : 'organize.undo.actionCount',
                                        { count: n.format(h.entries) },
                                      )
                                    : t('jobs.undoYes')}
                                </AlertDialogAction>
                              </AlertDialogFooter>
                            </AlertDialogContent>
                          </AlertDialog>
                        )}
                    </span>
                    {h.device && (
                      <CopyHistory
                        job={{ ...h, device: h.device }}
                        disabled={running || organizeBusy}
                        onLeave={close}
                        onClosed={() => void loadHistory()}
                      />
                    )}
                  </li>
                ))}
              </ul>
            )}
          </section>
          {error && (
            <Alert variant="danger">
              {error.code === 'location-moved' && job?.state === 'paused'
                ? // The drive came back at another path and the backend
                  // could not confirm it is the same drive with the same
                  // files, so the job was not moved there (A.2 §29).
                  t('jobs.resumeMoved', { volume: error.detail ?? '' })
                : t(errorKey(error.code), { detail: error.detail ?? '' })}
            </Alert>
          )}
          {organizeUndo?.brought?.map((back, at) => (
            <BroughtOut key={at} back={back} />
          ))}
          {organizeUndo?.done && (
            <Alert variant="success">
              <p className="m-0 tabular-nums">
                {t('organize.undone', organizeUndo.done)}
              </p>
            </Alert>
          )}
          {organizeUndo && organizeUndo.lost.length > 0 && (
            // The rest of the job is undone; these could not come back.
            <Alert variant="warning">
              <ul className="m-0 grid list-none gap-0.5 p-0">
                {organizeUndo.lost.map((path) => (
                  <li
                    key={path}
                    className="font-mono text-caption [overflow-wrap:anywhere]"
                  >
                    {t('dedupe.undo.notInTrash', { path })}
                  </li>
                ))}
              </ul>
            </Alert>
          )}
          {organizeUndo?.error?.code === 'later-jobs' && (
            <Alert
              variant="warning"
              role="alert"
              action={
                <Button
                  variant="outline"
                  size="sm"
                  disabled={running || organizeBusy}
                  onClick={() => void undoOrganize(organizeUndo.job, true)}
                >
                  {t('organize.undo.all')}
                </Button>
              }
            >
              <p className="m-0">
                {t('organize.undo.laterJobs', {
                  jobs: laterJobs(organizeUndo.error.detail),
                })}
              </p>
            </Alert>
          )}
          {organizeUndo?.error && organizeUndo.error.code !== 'later-jobs' && (
            <Alert variant="danger">
              {t(errorKey(organizeUndo.error.code), {
                detail: organizeUndo.error.detail ?? '',
              })}
            </Alert>
          )}
        </DialogBody>
        <DialogFooter>
          {job && unsearched ? (
            <OutcomeActions
              job={job}
              outcome="none"
              generation={view.generation}
              onClose={close}
              onRepeat={() => void searchAgain()}
            />
          ) : job?.state === 'done' && job.result ? (
            <ResultActions
              job={job}
              generation={view.generation}
              onClose={close}
              onReview={() => useViewStore.getState().setOverlay('review')}
              onSearch={(sources) => void searchPending(sources)}
              onWrite={() => void useJobStore.getState().run()}
            />
          ) : (
            <Button variant="outline" onClick={close}>
              {t('jobs.close')}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

const sectionTitle = 'm-0 text-ui font-semibold text-cr-text outline-none';
