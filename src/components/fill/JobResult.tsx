import { Fragment, useContext, useEffect, useMemo, useState } from 'react';

import { IntegrationLink } from '@/components/settings/IntegrationLink';
import { Alert } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT } from '@/i18n/useT';
import { getBackend } from '@/ipc/backend';
import type { AskedId, ItemErrorKind, JobView } from '@/ipc/types';
import {
  CATALOGUES,
  keySources,
  leftToSettle,
  pendingWork,
  resultLines,
  asksToWait,
  troubleOf,
  type ResultLine,
} from '@/lib/fillOutcome';
import { integrationForSource } from '@/lib/integrations';
import { counted } from '@/lib/storage';
import { useJobStore } from '@/stores/jobStore';

import {
  spokenSource,
  useCanRepeat,
  useClock,
  useSourcesChanged,
} from './fillSources';

/** The sources that can run now, once the user changed any of them. */
function useReadySources(job: JobView): readonly string[] {
  const changed = useSourcesChanged(job);
  const [ready, setReady] = useState<readonly string[]>([]);
  useEffect(() => {
    if (!changed) return;
    let alive = true;
    void getBackend()
      .then((b) => b.sourcesInfo())
      .then(
        (all) => alive && setReady(all.filter((s) => s.ready).map((s) => s.id)),
        () => undefined,
      );
    return () => {
      alive = false;
    };
  }, [changed]);
  return changed ? ready : NONE;
}
const NONE: readonly string[] = [];

/** Only a name was missing: every source answered. */
const isUnnamed = (l: ResultLine) =>
  l.kind === 'not_searched_in' && l.sources.every((id) => id === CATALOGUES);

/** What a finished fill did with every image it was asked for (spec
 * 2026-12-26 §1.4): the games first, then the counts and why. */
export function JobResult({
  job,
  generation,
  firstError,
}: {
  job: JobView;
  /** The open library's (see {@link ResultActions}). */
  generation: number;
  /** Why the first image that failed did. */
  firstError: ItemErrorKind | null;
}) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const clock = useClock();
  const ready = useReadySources(job);
  const stillDown = useJobStore((s) => s.stillDown);
  const n = useMemo(() => new Intl.NumberFormat(locale), [locale]);
  const list = (type: 'conjunction' | 'disjunction', of: readonly string[]) =>
    new Intl.ListFormat(locale, { type }).format(of);
  const names = (ids: readonly AskedId[]) =>
    list(
      'conjunction',
      ids.map((id) => spokenSource(t, id)),
    );
  const one = (key: string, ids: readonly AskedId[]) =>
    t(`jobs.why.${key}${ids.length > 1 ? 'Many' : ''}`, {
      source: names(ids),
    });

  function stuckWhy(ids: readonly AskedId[]): string {
    const [id] = ids;
    if (id === undefined || ids.length > 1) return one('stuck', ids);
    switch (troubleOf(job, id)) {
      case 'auth':
        return one('stuckRejected', ids);
      case 'not-in-build':
      case 'app-rejected':
        return one('stuckBuild', ids);
      default:
        return one(
          integrationForSource(id)?.kind === 'account'
            ? 'stuckAccount'
            : 'stuck',
          ids,
        );
    }
  }
  /** One reason for several sources: the one they share, or the plainest. */
  function reason<T>(ids: readonly AskedId[], quota: T, wait: T, down: T): T {
    const all = ids.map((id) => troubleOf(job, id));
    if (all.every((k) => k === 'exhausted')) return quota;
    return all.every(asksToWait) ? wait : down;
  }

  function label(l: ResultLine): string {
    if (isUnnamed(l)) return t('jobs.totals.not_named');
    return l.kind === 'not_searched_in'
      ? t('jobs.totals.not_searched_in', { source: names(l.sources) })
      : t(`jobs.totals.${l.kind}`);
  }
  function why(l: ResultLine): string {
    switch (l.kind) {
      case 'filled': {
        const from = job.result?.from ?? [];
        return from.length > 0
          ? t('jobs.why.from', { sources: names(from) })
          : '';
      }
      case 'not_searched':
        return list('disjunction', [
          ...(l.down.length > 0
            ? [one(reason(l.down, 'limited', 'waiting', 'down'), l.down)]
            : []),
          ...(l.stuck.length > 0 ? [stuckWhy(l.stuck)] : []),
        ]);
      case 'not_searched_in':
        if (isUnnamed(l)) return t('jobs.why.not_named');
        return one(
          reason(l.sources, 'itsQuota', 'itsWait', 'itsServer'),
          l.sources,
        );
      case 'failed':
        return firstError ? t(`jobs.error.${firstError}`) : '';
      default:
        return t(`jobs.why.${l.kind}`);
    }
  }

  /** Why the check of a repeat started nothing, source by source. */
  function stillWhy(ids: readonly AskedId[], limited: readonly AskedId[]) {
    const say = (key: string, of: readonly AskedId[]) =>
      of.length > 0
        ? [
            t(`jobs.still.${key}${of.length > 1 ? 'Many' : ''}`, {
              source: names(of),
            }),
          ]
        : [];
    return list('conjunction', [
      ...say(
        'down',
        ids.filter((id) => !limited.includes(id)),
      ),
      ...say('limited', limited),
    ]);
  }

  const covers = job.result?.covers;
  const stale =
    job.state === 'done' &&
    job.generation !== generation &&
    (leftToSettle(job) > 0 || pendingWork(job, ready).n > 0);
  const left = covers ? covers.games - covers.filled : 0;
  return (
    <div className="grid gap-2.5">
      {covers && (
        <p className="m-0 text-cr-text">
          {left === 0
            ? counted(t, 'jobs.coversAll', covers.games, locale)
            : t(left === 1 ? 'jobs.coversLeftOne' : 'jobs.coversLeft', {
                a: n.format(covers.filled),
                b: n.format(covers.games),
                c: n.format(left),
              })}
        </p>
      )}
      <dl className="jobs-totals" aria-label={t('jobs.result')}>
        {resultLines(job).map((l) => {
          const text = why(l);
          return (
            <Fragment key={label(l)}>
              <dt>{label(l)}</dt>
              <dd>{n.format(l.n)}</dd>
              {text && <dd className="jobs-totals-why">{text}</dd>}
            </Fragment>
          );
        })}
      </dl>
      {job.state === 'done' &&
        keySources(job)
          .filter((id) => !ready.includes(id))
          .map((id) => (
            <p
              key={id}
              className="m-0 flex flex-wrap items-center gap-x-2 text-cr-text-secondary"
            >
              <span id={`jobs-more-${id}`}>
                {t('jobs.couldHaveMore', { source: spokenSource(t, id) })}
              </span>
              <IntegrationLink
                id={integrationForSource(id)?.id ?? id}
                describedBy={`jobs-more-${id}`}
              />
            </p>
          ))}
      {stale && (
        <p className="m-0 text-cr-text-secondary">{t('jobs.otherReading')}</p>
      )}
      <div role="status">
        {stillDown?.job === job.id && (
          <Alert variant="warning" role="none">
            {t('jobs.nothingStarted', {
              time: clock(stillDown.at),
              why: stillWhy(stillDown.sources, stillDown.limited),
            })}
          </Alert>
        )}
      </div>
    </div>
  );
}

/** What can be done with a finished fill; the last one is what works now. */
export function ResultActions({
  job,
  generation,
  onClose,
  onReview,
  onSearch,
  onWrite,
}: {
  job: JobView;
  /** The open library's: what a job of another reading left cannot be
   * reviewed, written or searched from here. */
  generation: number;
  onClose(): void;
  onReview(): void;
  onSearch(sources: readonly AskedId[]): void;
  onWrite(): void;
}) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const busy = useJobStore((s) => s.pending);
  const repeatable = useCanRepeat(job, generation);
  const wait = pendingWork(job, useReadySources(job));
  const here = job.generation === generation;
  const ready = here ? job.ready : 0;
  const review = here ? leftToSettle(job) - ready : 0;
  const n = (x: number) => new Intl.NumberFormat(locale).format(x);
  // A search starts another job, and what this one has ready or to review
  // would go with it: that is settled first.
  const search = repeatable && wait.n > 0 && leftToSettle(job) === 0;
  const main =
    ready > 0
      ? 'write'
      : review > 0
        ? 'review'
        : search && wait.keySaved
          ? 'search'
          : 'close';
  const variant = (id: string) => (id === main ? 'primary' : 'outline');
  const close = (
    <Button variant={main === 'close' ? 'primary' : 'ghost'} onClick={onClose}>
      {t('jobs.close')}
    </Button>
  );
  return (
    <>
      {main !== 'close' && close}
      {search && (
        <Button
          variant={variant('search')}
          // Not `disabled`: the check answers here, and the focus must stay.
          aria-disabled={busy}
          className="aria-disabled:opacity-60"
          onClick={() => !busy && onSearch(wait.sources)}
        >
          {counted(t, 'jobs.searchPending', wait.n, locale)}
        </Button>
      )}
      {review > 0 && (
        <Button variant={variant('review')} disabled={busy} onClick={onReview}>
          {t('review.open', { n: n(review) })}
        </Button>
      )}
      {ready > 0 && (
        <Button variant="primary" disabled={busy} onClick={onWrite}>
          {t('jobs.write', { n: n(ready) })}
        </Button>
      )}
      {main === 'close' && close}
    </>
  );
}
