import { Alert } from '@/components/ui/alert';
import { useT } from '@/i18n/useT';
import type { JobView, SourceTrouble } from '@/ipc/types';
import { CATALOGUES, namesMissed } from '@/lib/fillOutcome';

import { spokenSource } from './fillSources';

const COPY: Partial<Record<SourceTrouble['kind'], string>> = {
  'not-responding': 'fill.sourceDown',
  'not-in-build': 'fill.sourceNotInBuild',
  limited: 'fill.sourceLimited',
  offline: 'fill.sourceDown',
  closed: 'fill.sourceClosed',
  'app-rejected': 'fill.sourceAppRejected',
};

type Plan = JobView['plan'] | undefined;

/** Says that a fill went on without the name catalogues. What is missing
 * because of it, when it is, has a line of its own ({@link namesMissed}). */
export function CataloguesDown({ plan }: { plan: Plan }) {
  const t = useT();
  if (!plan?.troubles?.some((x) => x.source === CATALOGUES)) return null;
  if (namesMissed(plan)) return null;
  return <Alert variant="info">{t('fill.cataloguesDown')}</Alert>;
}

/** Says which art sources could not be used during a fill and are nobody's
 * key: without it, a game they do have would read as one without art. */
export function SourcesDown({ plan }: { plan: Plan }) {
  const t = useT();
  const said = new Map<string, string>();
  for (const x of plan?.troubles ?? []) {
    const copy = COPY[x.kind];
    if (copy && x.source !== CATALOGUES) said.set(x.source, copy);
  }
  return (
    <>
      {[...said].map(([id, copy]) => (
        <Alert key={id} variant="warning">
          {t(copy, { source: spokenSource(t, id) })}
        </Alert>
      ))}
      {namesMissed(plan) && (
        <Alert variant="warning">{t('fill.cataloguesMissed')}</Alert>
      )}
      <CataloguesDown plan={plan} />
    </>
  );
}
