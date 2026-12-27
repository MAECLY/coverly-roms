import { useContext, useMemo, type Ref } from 'react';

import { sourceName } from '@/components/library/sourceName';
import { Button } from '@/components/ui/button';
import { LocaleContext } from '@/i18n/core';
import { useT, type TFunction } from '@/i18n/useT';
import type { JobView, SearchOutcome, SearchSource } from '@/ipc/types';
import { fixableBy } from '@/lib/fillOutcome';
import {
  integration,
  integrationDomId,
  integrationForSource,
  integrationName,
} from '@/lib/integrations';
import { counted } from '@/lib/storage';
import { stampOf, useCredentialsStore } from '@/stores/credentialsStore';
import { useJobStore } from '@/stores/jobStore';
import { useNavStore } from '@/stores/navStore';
import { useSettingsStore } from '@/stores/settingsStore';

import { SourceList, SourceRow, type SourceTone } from './SourceRow';

/** A source as a sentence names it: «libretro», not its catalogue name. */
export function spokenSource(t: TFunction, id: string): string {
  return id === 'libretro' ? id : sourceName(t, id);
}

/** Whether the sources or a credential changed since `job` searched. */
export function useSourcesChanged(job: JobView | null): boolean {
  const last = useJobStore((s) => s.last);
  const settings = useSettingsStore((s) => s.settings);
  const changes = useCredentialsStore((s) => s.changes);
  return (
    job !== null &&
    last?.job === job.id &&
    last.stamp !== stampOf(settings, changes)
  );
}

/** Whether the fill of `job` can be asked again as it was. */
export function useCanRepeat(job: JobView | null, generation: number): boolean {
  const last = useJobStore((s) => s.last);
  return job !== null && last?.job === job.id && last.generation === generation;
}

export function useClock(): (unix: number) => string {
  const locale = useContext(LocaleContext);
  return useMemo(() => {
    const f = new Intl.DateTimeFormat(locale, { timeStyle: 'short' });
    return (unix) => f.format(new Date(unix * 1000));
  }, [locale]);
}

interface Said {
  tone: SourceTone;
  state: string;
  cause: string;
}

function describe(s: SearchSource): Said {
  const plain = (tone: SourceTone, key: string, cause = key) => ({
    tone,
    state: `fill.outcome.state.${key}`,
    cause: `fill.outcome.cause.${cause}`,
  });
  switch (s.trouble) {
    case 'missing-key':
      if (integrationForSource(s.source)?.kind === 'account')
        return plain('key', 'missing-account');
      return plain(
        'key',
        'missing-key',
        s.source === 'steamgriddb' ? 'sgdbKey' : 'missing-key',
      );
    case 'auth':
      return plain('key', 'auth');
    case 'exhausted':
      return plain('warn', 'exhausted');
    case 'not-in-build':
      return plain('off', 'not-in-build');
    case 'not-responding':
      if (s.answered !== 'nothing') return plain('warn', 'some');
      return plain(
        'warn',
        'not-responding',
        s.source === 'libretro' ? 'libretroDown' : 'down',
      );
    default:
      return s.answered === 'all'
        ? plain('ok', 'answered')
        : s.answered === 'some'
          ? plain('warn', 'some')
          : plain('warn', 'error');
  }
}

/**
 * Why a fill has nothing to write (spec 2026-12-26 §1.3): what happened,
 * each source with its state and when it was asked, and the images counted.
 * The buttons are {@link OutcomeActions}, in the dialog's footer.
 */
export function FillOutcome({
  job,
  outcome,
  generation,
  title,
  where = 'wizard',
  titleRef,
}: {
  job: JobView;
  outcome: SearchOutcome;
  /** The open library's: a fill of another view cannot be repeated. */
  generation: number;
  /** In place of the outcome's own title. */
  title?: string;
  where?: 'wizard' | 'jobs';
  titleRef?: Ref<HTMLHeadingElement>;
}) {
  const t = useT();
  const locale = useContext(LocaleContext);
  const clock = useClock();
  const askedAgain = useJobStore((s) => s.askedAgain);
  const repeatable = useCanRepeat(job, generation);
  const changed = useSourcesChanged(job) && outcome !== 'nothing';
  const search = job.plan?.search;
  const sources = search?.sources ?? [];
  const missing = outcome === 'none' || outcome === 'partial';
  // A repeat that failed again must not read like the first time.
  const still = missing
    ? sources.find(
        (s) => s.trouble === 'not-responding' && askedAgain.includes(s.source),
      )
    : undefined;
  let text: string;
  if (still?.asked_at !== undefined) {
    text = t('fill.outcome.askedAgain', {
      time: clock(still.asked_at),
      source: spokenSource(t, still.source),
    });
  } else if (outcome === 'full') {
    const names = [
      ...sources.map((s) => s.source),
      ...(search?.catalogues ?? []),
    ].map((id) => spokenSource(t, id));
    text = names.length
      ? t('fill.outcome.text.full', {
          sources: new Intl.ListFormat(locale, { type: 'conjunction' }).format(
            names,
          ),
        })
      : t('fill.outcome.text.fullPlain');
  } else if (outcome === 'none' && where === 'jobs') {
    text = t('fill.outcome.noneInJobs');
  } else {
    text = t(`fill.outcome.text.${outcome}`);
  }
  const counts = [
    ['notSearched', search?.not_searched ?? 0],
    ['notOffered', search?.not_offered ?? 0],
  ] as const;
  return (
    <div className="grid gap-4">
      <div className="grid gap-1.5">
        <h3
          ref={titleRef}
          tabIndex={-1}
          className="m-0 text-balance text-body font-semibold text-cr-text outline-none"
        >
          {title ?? t(`fill.outcome.title.${outcome}`)}
        </h3>
        <p className="m-0 max-w-prose text-pretty text-cr-text-secondary">
          {changed && repeatable ? (
            t('fill.changed')
          ) : (
            <>
              {text}
              {outcome !== 'nothing' && ` ${t('fill.outcome.nothingWritten')}`}
              {!repeatable &&
                (missing || changed) &&
                ` ${t('fill.outcome.startNew')}`}
            </>
          )}
        </p>
      </div>
      {/* With other sources or keys, this list would be out of date. */}
      {missing && !changed && (
        <>
          <SourceList label={t('fill.outcome.sources')}>
            {sources.map((s) => {
              const d = describe(s);
              const state = t(d.state);
              return (
                <SourceRow
                  key={s.source}
                  tone={d.tone}
                  name={spokenSource(t, s.source)}
                  state={
                    s.asked_at === undefined
                      ? state
                      : `${state} · ${t('fill.outcome.checkedAt', { time: clock(s.asked_at) })}`
                  }
                >
                  {t(d.cause)}
                </SourceRow>
              );
            })}
          </SourceList>
          {counts.some(([, n]) => n > 0) && (
            <details className="text-ui">
              <summary className="w-fit cursor-pointer rounded-sm text-cr-text-secondary hover:text-cr-text">
                {t('fill.outcome.details')}
              </summary>
              <div className="mt-1.5 grid gap-1 text-cr-text-secondary">
                {counts.map(
                  ([key, n]) =>
                    n > 0 && (
                      <p key={key} className="m-0">
                        {counted(t, `fill.outcome.${key}`, n, locale)}
                      </p>
                    ),
                )}
              </div>
            </details>
          )}
        </>
      )}
    </div>
  );
}

/** What can be done about it, the way out first and the best one last. */
export function OutcomeActions({
  job,
  outcome,
  generation,
  onClose,
  onRepeat,
}: {
  job: JobView;
  outcome: SearchOutcome;
  /** The open library's: a fill of another view cannot be repeated. */
  generation: number;
  onClose(): void;
  onRepeat(): void;
}) {
  const t = useT();
  const pending = useJobStore((s) => s.pending);
  const repeatable = useCanRepeat(job, generation);
  const changed = useSourcesChanged(job);
  const openSettings = useNavStore((s) => s.openSettings);
  const missing = outcome === 'none' || outcome === 'partial';
  // What cannot be repeated leaves nothing to do here but a new fill.
  if (
    outcome === 'nothing' ||
    (outcome === 'full' && !changed) ||
    (!repeatable && (missing || changed))
  ) {
    return (
      <Button variant="primary" onClick={onClose}>
        {t('fill.close')}
      </Button>
    );
  }
  const fix = missing ? fixableBy(job.plan?.search.sources ?? []) : null;
  const entry = fix && !changed ? integration(fix) : undefined;
  return (
    <>
      <Button variant="ghost" onClick={onClose}>
        {t('fill.close')}
      </Button>
      {(missing || changed) && (
        <Button
          variant={entry ? 'outline' : 'primary'}
          disabled={pending}
          onClick={onRepeat}
        >
          {t('fill.searchAgain')}
        </Button>
      )}
      {entry && (
        <Button
          variant="primary"
          data-settings-opener
          onClick={() =>
            openSettings('integrations', { focus: integrationDomId(entry.id) })
          }
        >
          {t('fill.setUp', { name: integrationName(entry, t) })}
        </Button>
      )}
      {!missing && !changed && (
        <Button
          variant="primary"
          data-settings-opener
          onClick={() => openSettings('sources')}
        >
          {t('fill.chooseSources')}
        </Button>
      )}
    </>
  );
}
