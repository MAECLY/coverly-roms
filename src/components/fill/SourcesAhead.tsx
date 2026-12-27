import { useId } from 'react';

import { IntegrationLink } from '@/components/settings/IntegrationLink';
import { useT } from '@/i18n/useT';
import type { Media, SourceId, SourceInfo } from '@/ipc/types';
import { asksToWait } from '@/lib/fillOutcome';
import {
  integration,
  integrationForSource,
  integrationName,
} from '@/lib/integrations';
import { useJobStore } from '@/stores/jobStore';
import { useSettingsStore } from '@/stores/settingsStore';

import { spokenSource, useClock, useSourcesChanged } from './fillSources';
import { SourceList, SourceRow } from './SourceRow';

/** Art that is looked up in a list, not by asking a server. */
const CATALOGUES: readonly SourceId[] = ['gametdb', 'titledb'];

/**
 * Before the search: each source that is on and what is known about it, so
 * a missing key is seen before waiting for it. Nobody is asked here.
 */
export function SourcesAhead({
  infos,
  media,
}: {
  /** `null` while they load. */
  infos: readonly SourceInfo[] | null;
  media: readonly Media[];
}) {
  const t = useT();
  const clock = useClock();
  const titleId = useId();
  const order = useSettingsStore((s) => s.settings?.sources.order);
  const job = useJobStore((s) => s.job);
  const changed = useSourcesChanged(job);
  if (!order) return null;
  const known = changed ? [] : (job?.plan?.search.sources ?? []);
  // Art inside the games is not a place to search.
  const on = order.filter((e) => e.enabled && e.id !== 'embedded');
  const backgrounds =
    (media.includes('background') || media.includes('icon')) &&
    !on.some((e) => e.id === 'screenscraper');

  function row(id: SourceId) {
    const name = spokenSource(t, id);
    const before = known.find((s) => s.source === id);
    const info = infos?.find((i) => i.id === id);
    const entry = integrationForSource(id);
    const configure = entry && (
      <IntegrationLink id={entry.id}>
        {t('fill.setUp', {
          name: integrationName(integration(entry.id) ?? entry, t),
        })}
      </IntegrationLink>
    );
    if (CATALOGUES.includes(id)) {
      return (
        <SourceRow
          key={id}
          tone="idle"
          name={name}
          state={t('fill.ahead.catalogue')}
        >
          {t('fill.ahead.catalogueHint')}
        </SourceRow>
      );
    }
    if (info && !info.built) {
      return (
        <SourceRow
          key={id}
          tone="off"
          name={name}
          state={t('fill.ahead.notBuilt')}
        >
          {t('fill.ahead.notBuiltHint')}
        </SourceRow>
      );
    }
    if (info && !info.ready) {
      return (
        <SourceRow
          key={id}
          tone="key"
          name={name}
          state={t(
            entry?.kind === 'account'
              ? 'fill.ahead.noAccount'
              : 'fill.ahead.noKey',
          )}
        >
          {t('fill.ahead.notSearched')}{' '}
          {id === 'steamgriddb' && backgrounds && (
            <>{t('fill.ahead.noKeyBackgrounds')} </>
          )}
          {configure}
        </SourceRow>
      );
    }
    if (before?.trouble === 'auth') {
      return (
        <SourceRow
          key={id}
          tone="key"
          name={name}
          state={t('fill.ahead.rejected')}
        >
          {t('fill.ahead.rejectedHint')} {configure}
        </SourceRow>
      );
    }
    if (before?.trouble === 'app-rejected') {
      return (
        <SourceRow
          key={id}
          tone="off"
          name={name}
          state={t('fill.outcome.state.app-rejected')}
        >
          {t('fill.outcome.cause.app-rejected')}
        </SourceRow>
      );
    }
    const waits = asksToWait(before?.trouble);
    const down =
      before?.trouble === 'not-responding' || before?.trouble === 'offline';
    if ((down || waits) && before?.asked_at !== undefined) {
      return (
        <SourceRow
          key={id}
          tone="warn"
          name={name}
          state={t(waits ? 'fill.ahead.waits' : 'fill.ahead.down', {
            time: clock(before.asked_at),
          })}
        >
          {t('fill.ahead.downHint')}
        </SourceRow>
      );
    }
    if (info && info.needs.length > 0) {
      return (
        <SourceRow key={id} tone="ok" name={name} state={t('fill.ahead.ready')}>
          {t('fill.ahead.readyHint')}
        </SourceRow>
      );
    }
    return (
      <SourceRow
        key={id}
        tone="idle"
        name={name}
        state={t('fill.ahead.unchecked')}
      >
        {t('fill.ahead.uncheckedHint')}
      </SourceRow>
    );
  }

  return (
    <section aria-labelledby={titleId} className="grid gap-2.5">
      <h3 id={titleId} className="m-0 text-ui font-semibold text-cr-text">
        {t('fill.ahead.title')}
      </h3>
      {on.length === 0 ? (
        <p className="m-0 text-ui text-cr-text-secondary">
          {t('fill.ahead.none')}
        </p>
      ) : (
        <SourceList labelledBy={titleId}>{on.map((e) => row(e.id))}</SourceList>
      )}
    </section>
  );
}
