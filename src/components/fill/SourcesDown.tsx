import { Alert } from '@/components/ui/alert';
import { useT } from '@/i18n/useT';
import type { SourceTrouble } from '@/ipc/types';

import { spokenSource } from './fillSources';

const COPY: Partial<Record<SourceTrouble['kind'], string>> = {
  'not-responding': 'fill.sourceDown',
  'not-in-build': 'fill.sourceNotInBuild',
  limited: 'fill.sourceLimited',
  offline: 'fill.sourceDown',
  closed: 'fill.sourceClosed',
  'app-rejected': 'fill.sourceAppRejected',
};

/** The server of the name catalogues: it gives names, not images. */
const CATALOGUES = 'libretro-database';

/** Says that a fill went by file names, its catalogues being out of reach. */
export function CataloguesDown({
  troubles,
}: {
  troubles: readonly SourceTrouble[] | undefined;
}) {
  const t = useT();
  if (!troubles?.some((x) => x.source === CATALOGUES)) return null;
  return <Alert variant="info">{t('fill.cataloguesDown')}</Alert>;
}

/** Says which art sources could not be used during a fill and are nobody's
 * key: without it, a game they do have would read as one without art. */
export function SourcesDown({
  troubles,
}: {
  troubles: readonly SourceTrouble[] | undefined;
}) {
  const t = useT();
  const said = new Map<string, string>();
  for (const x of troubles ?? []) {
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
      <CataloguesDown troubles={troubles} />
    </>
  );
}
